//! Типизированные обёртки над командами `hf`.
//!
//! Все команды вызываются с `--json` (для списков/детальных запросов) или
//! с `--quiet` (для скачивания). Никакого shell=True.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::cli::models::{
    parse_repo_files_json, parse_repo_total_size, parse_search_json, ModelInfo, RepoFile, RepoType,
    SearchFilters,
};
use crate::cli::runner::{
    base_hf_cmd, capture, capture_cancellable, CapturedOutput, RunnerError, SpawnedProcess,
};

#[derive(Debug)]
pub enum HfError {
    Spawn(std::io::Error),
    Timeout(Duration),
    Cancelled,
    Exit(i32),
    /// Процесс не вернул ожидаемых данных.
    BadOutput(String),
    Parse(String),
    Spawned(String),
}

impl std::fmt::Display for HfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HfError::Spawn(e) => write!(f, "failed to start hf: {}", e),
            HfError::Timeout(d) => write!(f, "hf did not respond within {:?}", d),
            HfError::Cancelled => write!(f, "cancelled"),
            HfError::Exit(c) => write!(f, "hf exited with code {}", c),
            HfError::BadOutput(s) => write!(f, "unexpected hf error: {}", s),
            HfError::Parse(s) => write!(f, "failed to parse hf response: {}", s),
            HfError::Spawned(s) => write!(f, "{}", s),
        }
    }
}

impl std::error::Error for HfError {}

impl From<RunnerError> for HfError {
    fn from(e: RunnerError) -> Self {
        match e {
            RunnerError::Spawn(e) => HfError::Spawn(e),
            RunnerError::Timeout(d) => HfError::Timeout(d),
            RunnerError::Cancelled => HfError::Cancelled,
            RunnerError::Exit(c) => HfError::Exit(c),
            RunnerError::ExitUnknown => HfError::BadOutput("unknown exit code".into()),
        }
    }
}

/// Options for `hf download`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadOptions {
    /// model / dataset / space (empty = model).
    pub repo_type: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub revision: Option<String>,
    pub force_download: bool,
    pub dry_run: bool,
    pub max_workers: Option<u32>,
}

/// Options for `hf upload` / `hf upload-large-folder`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UploadOptions {
    pub repo_type: String,
    pub revision: Option<String>,
    pub private: bool,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub delete: Vec<String>,
    pub commit_message: Option<String>,
    pub commit_description: Option<String>,
    pub create_pr: bool,
    pub every: Option<String>,
    pub num_workers: Option<u32>,
    pub no_report: bool,
    pub no_bars: bool,
}

#[derive(Debug, Clone)]
pub struct HfClient {
    hf_bin: PathBuf,
    /// Каталог хранения моделей (корень). None = дефолт `~/models`.
    storage_dir: Option<PathBuf>,
    /// Токен доступа к Hugging Face Hub. Передаётся в subprocess как `HF_TOKEN`.
    hf_token: Option<String>,
}

impl HfClient {
    pub fn new(hf_bin: PathBuf) -> Self {
        Self {
            hf_bin,
            storage_dir: None,
            hf_token: None,
        }
    }

    pub fn with_storage_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.storage_dir = dir;
        self
    }

    pub fn with_hf_token(mut self, token: Option<String>) -> Self {
        self.hf_token = token.filter(|t| !t.trim().is_empty());
        self
    }

    fn cmd(&self) -> Command {
        let mut cmd = base_hf_cmd(&self.hf_bin);
        if let Some(token) = &self.hf_token {
            cmd.env("HF_TOKEN", token);
        }
        cmd
    }

    /// Абсолютный путь каталога хранения моделей (дефолт — `~/models`).
    pub fn storage_root(&self) -> PathBuf {
        self.storage_dir
            .clone()
            .unwrap_or_else(crate::storage::default_storage_dir)
    }

    /// Target directory at the storage root: `<root>/<model>.<author>`.
    pub fn target_dir(&self, repo_id: &str) -> PathBuf {
        crate::storage::target_dir(&self.storage_root(), repo_id)
    }

    /// Target directory inside a user subdirectory: `<root>/<subdir>/<model>.<author>`.
    pub fn target_dir_with_subdir(&self, repo_id: &str, subdir: &str) -> Result<PathBuf, String> {
        crate::storage::model_path(&self.storage_root(), repo_id, subdir)
    }

    /// Generic JSON command runner: appends `--json`, returns parsed JSON.
    pub fn run_json(&self, args: &[&str], timeout: Duration) -> Result<serde_json::Value, HfError> {
        let mut cmd = self.cmd();
        cmd.args(args).arg("--json");
        let out = capture(cmd, timeout)?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        serde_json::from_str(out.stdout.trim()).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// Generic text command runner.
    pub fn run_text(&self, args: &[&str], timeout: Duration) -> Result<String, HfError> {
        let mut cmd = self.cmd();
        cmd.args(args);
        let out = capture(cmd, timeout)?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        Ok(out.stdout)
    }

    /// Generic mutation command runner (non-zero exit is an error).
    pub fn run_checked(&self, args: &[&str], timeout: Duration) -> Result<CapturedOutput, HfError> {
        let mut cmd = self.cmd();
        cmd.args(args);
        let out = capture(cmd, timeout)?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        Ok(out)
    }

    /// `hf models ls <id> --recursive --json` entries.
    pub fn list_repo_files(&self, repo_id: &str, revision: Option<&str>) -> Result<Vec<RepoFile>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["models", "ls", repo_id, "--recursive", "--json"]);
        if let Some(rev) = revision {
            if !rev.trim().is_empty() {
                cmd.arg("--revision").arg(rev.trim());
            }
        }
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        parse_repo_files_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf models card <id> --text`.
    pub fn fetch_model_card(&self, repo_id: &str) -> Result<String, HfError> {
        self.fetch_repo_card(RepoType::Model, repo_id)
    }

    /// `hf --version`
    pub fn version(&self) -> Result<String, HfError> {
        let mut cmd = self.cmd();
        cmd.arg("--version");
        let out = capture(cmd, Duration::from_secs(10))?;
        let text = out.stdout.trim().to_string();
        if text.is_empty() {
            return Err(HfError::BadOutput("empty response to --version".into()));
        }
        Ok(text)
    }

    /// `hf auth whoami --json` — возвращает логин или None (не авторизован).
    pub fn whoami(&self) -> Result<Option<String>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["auth", "whoami", "--json"]);
        let out = capture(cmd, Duration::from_secs(15))?;
        if out.code != 0 {
            return Ok(None);
        }
        let v: serde_json::Value = serde_json::from_str(out.stdout.trim())
            .unwrap_or(serde_json::Value::Null);
        let name = v.get("username")
            .or_else(|| v.get("name"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        Ok(name)
    }

    fn apply_upload_common(&self, cmd: &mut Command, opts: &UploadOptions) {
        let repo_type = opts.repo_type.trim();
        if !repo_type.is_empty() {
            cmd.arg("--type").arg(repo_type);
        }
        if let Some(rev) = opts.revision.as_deref() {
            if !rev.trim().is_empty() {
                cmd.arg("--revision").arg(rev.trim());
            }
        }
        if opts.private {
            cmd.arg("--private");
        }
        for pat in &opts.include {
            let p = pat.trim();
            if !p.is_empty() {
                cmd.arg("--include").arg(p);
            }
        }
        for pat in &opts.exclude {
            let p = pat.trim();
            if !p.is_empty() {
                cmd.arg("--exclude").arg(p);
            }
        }
    }

    /// Run `hf upload` (single commit) and stream stderr.
    pub fn spawn_upload(
        &self,
        repo_id: &str,
        local_path: &std::path::Path,
        path_in_repo: Option<&str>,
        opts: &UploadOptions,
    ) -> Result<SpawnedProcess, HfError> {
        let mut cmd = self.cmd();
        cmd.arg("upload").arg(repo_id).arg(local_path);
        if let Some(p) = path_in_repo.map(str::trim).filter(|p| !p.is_empty()) {
            cmd.arg(p);
        }
        self.apply_upload_common(&mut cmd, opts);
        for pat in &opts.delete {
            let p = pat.trim();
            if !p.is_empty() {
                cmd.arg("--delete").arg(p);
            }
        }
        if let Some(m) = opts.commit_message.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            cmd.arg("--commit-message").arg(m);
        }
        if let Some(m) = opts
            .commit_description
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
        {
            cmd.arg("--commit-description").arg(m);
        }
        if opts.create_pr {
            cmd.arg("--create-pr");
        }
        if let Some(e) = opts.every.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
            cmd.arg("--every").arg(e);
        }
        cmd.env("TQDM_POSITION", "-1");
        cmd.env("HF_HUB_DISABLE_PROGRESS_BARS", "0");
        SpawnedProcess::new(cmd).map_err(HfError::from)
    }

    /// Run `hf upload-large-folder` (resumable) and stream stderr.
    pub fn spawn_upload_large_folder(
        &self,
        repo_id: &str,
        local_path: &std::path::Path,
        opts: &UploadOptions,
    ) -> Result<SpawnedProcess, HfError> {
        let mut cmd = self.cmd();
        cmd.arg("upload-large-folder").arg(repo_id).arg(local_path);
        self.apply_upload_common(&mut cmd, opts);
        if let Some(n) = opts.num_workers {
            if n > 0 {
                cmd.arg("--num-workers").arg(n.to_string());
            }
        }
        if opts.no_report {
            cmd.arg("--no-report");
        }
        if opts.no_bars {
            cmd.arg("--no-bars");
        }
        cmd.env("TQDM_POSITION", "-1");
        cmd.env("HF_HUB_DISABLE_PROGRESS_BARS", "0");
        SpawnedProcess::new(cmd).map_err(HfError::from)
    }

    /// `hf models ls --search <q> --limit N --json`
    pub fn search_models(&self, query: &str, limit: u32) -> Result<Vec<ModelInfo>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["models", "ls", "--search", query, "--limit"])
            .arg(limit.to_string())
            .arg("--json");
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::Exit(out.code));
        }
        parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf models ls --search` с отменой по требованию вызывающего.
    pub fn search_models_cancellable(
        &self,
        query: &str,
        limit: u32,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Vec<ModelInfo>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["models", "ls", "--search", query, "--limit"])
            .arg(limit.to_string())
            .arg("--json");
        let out = capture_cancellable(cmd, cancel, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::Exit(out.code));
        }
        parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// Search models with the full filter set used by the search page.
    pub fn search_models_filtered(
        &self,
        filters: &SearchFilters,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<Vec<ModelInfo>, HfError> {
        self.search_repos_filtered(RepoType::Model, filters, cancel)
    }

    /// Search models/datasets/spaces with list filters.
    pub fn search_repos_filtered(
        &self,
        repo_type: RepoType,
        filters: &SearchFilters,
        cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) -> Result<Vec<ModelInfo>, HfError> {
        let mut cmd = self.cmd();
        cmd.args([repo_type.plural(), "ls"]);
        let query = filters.query.trim();
        if !query.is_empty() {
            cmd.arg("--search").arg(query);
        }
        let author = filters.author.trim();
        if !author.is_empty() {
            cmd.arg("--author").arg(author);
        }
        for tag in &filters.tags {
            let tag = tag.trim();
            if !tag.is_empty() {
                cmd.arg("--filter").arg(tag);
            }
        }
        if repo_type == RepoType::Model {
            let np = filters.num_parameters.trim();
            if !np.is_empty() {
                cmd.arg("--num-parameters").arg(np);
            }
        }
        if let Some(sort) = filters.sort.as_deref() {
            if !sort.trim().is_empty() {
                cmd.arg("--sort").arg(sort.trim());
            }
        }
        let limit = filters.limit.max(1);
        cmd.arg("--limit").arg(limit.to_string());
        cmd.arg("--json");
        let out = match cancel {
            Some(c) => capture_cancellable(cmd, c, Duration::from_secs(30))?,
            None => capture(cmd, Duration::from_secs(30))?,
        };
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf spaces search <query>` (semantic search).
    pub fn spaces_search(
        &self,
        query: &str,
        filter: Option<&str>,
        sdk: Option<&str>,
        limit: u32,
    ) -> Result<Vec<ModelInfo>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["spaces", "search", query.trim(), "--json"]);
        if let Some(f) = filter.map(str::trim).filter(|f| !f.is_empty()) {
            cmd.arg("--filter").arg(f);
        }
        if let Some(s) = sdk.map(str::trim).filter(|s| !s.is_empty()) {
            cmd.arg("--sdk").arg(s);
        }
        cmd.arg("--limit").arg(limit.max(1).to_string());
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf <type> info <repo_id> --json`
    pub fn repo_info(&self, repo_type: RepoType, repo_id: &str) -> Result<ModelInfo, HfError> {
        let mut cmd = self.cmd();
        cmd.args([repo_type.plural(), "info", repo_id, "--json"]);
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        let mut items = parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))?;
        items
            .pop()
            .ok_or_else(|| HfError::BadOutput(format!("empty response from {} info", repo_type.plural())))
    }

    /// `hf models info <repo_id> --json`
    pub fn model_info(&self, repo_id: &str) -> Result<ModelInfo, HfError> {
        self.repo_info(RepoType::Model, repo_id)
    }

    /// `hf <type> ls <repo_id> --recursive --json`.
    pub fn list_repo_files_for(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        revision: Option<&str>,
    ) -> Result<Vec<RepoFile>, HfError> {
        let mut cmd = self.cmd();
        cmd.args([repo_type.plural(), "ls", repo_id, "--recursive", "--json"]);
        if let Some(rev) = revision {
            if !rev.trim().is_empty() {
                cmd.arg("--revision").arg(rev.trim());
            }
        }
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        parse_repo_files_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf <type> card <repo_id> --text`.
    pub fn fetch_repo_card(&self, repo_type: RepoType, repo_id: &str) -> Result<String, HfError> {
        let mut cmd = self.cmd();
        cmd.args([repo_type.plural(), "card", repo_id, "--text"]);
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code == 0 && !out.stdout.trim().is_empty() {
            return Ok(out.stdout);
        }
        Err(HfError::BadOutput(stderr_excerpt(&out)))
    }

    /// `hf datasets leaderboard <id> --limit N --json`.
    pub fn datasets_leaderboard(&self, dataset_id: &str, limit: u32) -> Result<serde_json::Value, HfError> {
        let lim = limit.max(1).to_string();
        self.run_json(
            &["datasets", "leaderboard", dataset_id, "--limit", &lim],
            Duration::from_secs(30),
        )
    }

    /// `hf datasets parquet <id> [--subset/--split] --json`.
    pub fn datasets_parquet(
        &self,
        dataset_id: &str,
        subset: Option<&str>,
        split: Option<&str>,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec![
            "datasets".into(),
            "parquet".into(),
            dataset_id.to_string(),
        ];
        if let Some(s) = subset.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--subset".into());
            args.push(s.to_string());
        }
        if let Some(s) = split.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--split".into());
            args.push(s.to_string());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_json(&refs, Duration::from_secs(30))
    }

    /// `hf datasets sql "<query>"` (text table output).
    pub fn datasets_sql(&self, sql: &str) -> Result<String, HfError> {
        self.run_text(&["datasets", "sql", sql.trim()], Duration::from_secs(120))
    }

    /// `hf spaces logs <id> [--build] [-n N]`.
    pub fn space_logs(
        &self,
        space_id: &str,
        build: bool,
        tail: Option<u32>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "logs".into(), space_id.to_string()];
        if build {
            args.push("--build".into());
        }
        if let Some(n) = tail {
            args.push("-n".into());
            args.push(n.to_string());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(60))
    }

    pub fn spaces_hardware(&self) -> Result<String, HfError> {
        self.run_text(&["spaces", "hardware"], Duration::from_secs(30))
    }

    pub fn space_pause(&self, space_id: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "pause", space_id], Duration::from_secs(60))
    }

    pub fn space_restart(&self, space_id: &str, factory_reboot: bool) -> Result<String, HfError> {
        let mut args = vec!["spaces", "restart", space_id];
        if factory_reboot {
            args.push("--factory-reboot");
        }
        self.run_text(&args, Duration::from_secs(60))
    }

    pub fn space_dev_mode(&self, space_id: &str, stop: bool) -> Result<String, HfError> {
        let mut args = vec!["spaces", "dev-mode", space_id];
        if stop {
            args.push("--stop");
        }
        self.run_text(&args, Duration::from_secs(60))
    }

    pub fn space_settings(
        &self,
        space_id: &str,
        sleep_time: Option<u32>,
        hardware: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "settings".into(), space_id.to_string()];
        if let Some(s) = sleep_time {
            args.push("--sleep-time".into());
            args.push(s.to_string());
        }
        if let Some(h) = hardware.map(str::trim).filter(|h| !h.is_empty()) {
            args.push("--hardware".into());
            args.push(h.to_string());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(60))
    }

    pub fn space_hot_reload(
        &self,
        space_id: &str,
        filename: Option<&str>,
        local_file: &std::path::Path,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "hot-reload".into(), space_id.to_string()];
        if let Some(f) = filename.map(str::trim).filter(|f| !f.is_empty()) {
            args.push(f.to_string());
        }
        args.push("--local-file".into());
        args.push(local_file.to_string_lossy().to_string());
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(120))
    }

    pub fn space_secrets_list(&self, space_id: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "secrets", "list", space_id], Duration::from_secs(30))
    }
    pub fn space_secrets_add(&self, space_id: &str, pairs: &[String]) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "secrets".into(), "add".into(), space_id.to_string()];
        for p in pairs {
            let p = p.trim();
            if !p.is_empty() {
                args.push("-s".into());
                args.push(p.to_string());
            }
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(30))
    }
    pub fn space_secrets_delete(&self, space_id: &str, key: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "secrets", "delete", space_id, key.trim(), "-y"], Duration::from_secs(30))
    }
    pub fn space_variables_list(&self, space_id: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "variables", "list", space_id], Duration::from_secs(30))
    }
    pub fn space_variables_add(&self, space_id: &str, pairs: &[String]) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "variables".into(), "add".into(), space_id.to_string()];
        for p in pairs {
            let p = p.trim();
            if !p.is_empty() {
                args.push("-e".into());
                args.push(p.to_string());
            }
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(30))
    }
    pub fn space_variables_delete(&self, space_id: &str, key: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "variables", "delete", space_id, key.trim(), "-y"], Duration::from_secs(30))
    }
    pub fn space_volumes_list(&self, space_id: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "volumes", "list", space_id], Duration::from_secs(30))
    }
    pub fn space_volumes_set(&self, space_id: &str, specs: &[String]) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["spaces".into(), "volumes".into(), "set".into(), space_id.to_string()];
        for s in specs {
            let s = s.trim();
            if !s.is_empty() {
                args.push("-v".into());
                args.push(s.to_string());
            }
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, Duration::from_secs(30))
    }
    pub fn space_volumes_delete(&self, space_id: &str) -> Result<String, HfError> {
        self.run_text(&["spaces", "volumes", "delete", space_id, "-y"], Duration::from_secs(30))
    }

    /// `hf models ls <repo_id> --recursive --json` — суммарный размер всех
    /// файлов модели (байты) для расчёта прогресса недокачанной загрузки.
    fn args_text(&self, args: &[String], timeout: Duration) -> Result<String, HfError> {
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_text(&refs, timeout)
    }

    fn args_json(&self, args: &[String], timeout: Duration) -> Result<serde_json::Value, HfError> {
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        self.run_json(&refs, timeout)
    }

    fn discussion_args(&self, sub: &str, repo_type: RepoType, repo_id: &str) -> Vec<String> {
        vec![
            "discussions".into(),
            sub.into(),
            repo_id.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ]
    }

    pub fn discussions_list(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        author: Option<&str>,
        limit: u32,
    ) -> Result<serde_json::Value, HfError> {
        let mut args = self.discussion_args("ls", repo_type, repo_id);
        if let Some(a) = author.map(str::trim).filter(|a| !a.is_empty()) {
            args.push("--author".into());
            args.push(a.into());
        }
        args.push("--limit".into());
        args.push(limit.max(1).to_string());
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn discussion_info(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
    ) -> Result<serde_json::Value, HfError> {
        let mut args = vec![
            "discussions".into(),
            "info".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        // type flag must come before positional args for click? Click accepts options anywhere.
        args.swap(3, 4);
        args.swap(4, 5);
        // Rebuild cleanly: repo_id num --type type
        let args = vec![
            "discussions".into(),
            "info".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn discussion_diff(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
    ) -> Result<String, HfError> {
        let args = vec![
            "discussions".into(),
            "diff".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn discussion_create(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        title: &str,
        body: &str,
        pull_request: bool,
    ) -> Result<String, HfError> {
        let mut args = self.discussion_args("create", repo_type, repo_id);
        if !title.trim().is_empty() {
            args.push("--title".into());
            args.push(title.trim().into());
        }
        if !body.trim().is_empty() {
            args.push("--body".into());
            args.push(body.into());
        }
        if pull_request {
            args.push("--pr".into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn discussion_comment(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
        body: &str,
    ) -> Result<String, HfError> {
        let args = vec![
            "discussions".into(),
            "comment".into(),
            repo_id.to_string(),
            num.to_string(),
            "--body".into(),
            body.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn discussion_close(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
        comment: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args = vec![
            "discussions".into(),
            "close".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        if let Some(c) = comment.map(str::trim).filter(|c| !c.is_empty()) {
            args.push("--comment".into());
            args.push(c.into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn discussion_reopen(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
        comment: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args = vec![
            "discussions".into(),
            "reopen".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        if let Some(c) = comment.map(str::trim).filter(|c| !c.is_empty()) {
            args.push("--comment".into());
            args.push(c.into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn discussion_rename(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
        new_title: &str,
    ) -> Result<String, HfError> {
        let args = vec![
            "discussions".into(),
            "rename".into(),
            repo_id.to_string(),
            num.to_string(),
            new_title.trim().to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn discussion_merge(
        &self,
        repo_type: RepoType,
        repo_id: &str,
        num: u32,
        comment: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args = vec![
            "discussions".into(),
            "merge".into(),
            repo_id.to_string(),
            num.to_string(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        if let Some(c) = comment.map(str::trim).filter(|c| !c.is_empty()) {
            args.push("--comment".into());
            args.push(c.into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn collections_list(
        &self,
        owner: Option<&str>,
        item: Option<&str>,
        sort: Option<&str>,
        limit: u32,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["collections".into(), "list".into()];
        if let Some(o) = owner.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--owner".into());
            args.push(o.into());
        }
        if let Some(i) = item.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--item".into());
            args.push(i.into());
        }
        if let Some(s) = sort.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--sort".into());
            args.push(s.into());
        }
        args.push("--limit".into());
        args.push(limit.max(1).to_string());
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn collection_info(&self, slug: &str) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["collections".into(), "info".into(), slug.to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn collection_create(
        &self,
        title: &str,
        namespace: Option<&str>,
        description: Option<&str>,
        private: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["collections".into(), "create".into(), title.to_string()];
        if let Some(ns) = namespace.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--namespace".into());
            args.push(ns.into());
        }
        if let Some(d) = description.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--description".into());
            args.push(d.into());
        }
        if private {
            args.push("--private".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn collection_update(
        &self,
        slug: &str,
        title: Option<&str>,
        description: Option<&str>,
        private: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> =
            vec!["collections".into(), "update".into(), slug.to_string()];
        if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--title".into());
            args.push(t.into());
        }
        if let Some(d) = description.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--description".into());
            args.push(d.into());
        }
        if private {
            args.push("--private".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn collection_delete(&self, slug: &str) -> Result<String, HfError> {
        self.args_text(
            &["collections".into(), "delete".into(), slug.to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn collection_add_item(
        &self,
        slug: &str,
        item_id: &str,
        item_type: &str,
        note: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "collections".into(),
            "add-item".into(),
            slug.to_string(),
            item_id.to_string(),
            item_type.to_string(),
        ];
        if let Some(n) = note.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--note".into());
            args.push(n.into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn collection_delete_item(&self, slug: &str, item_object_id: &str) -> Result<String, HfError> {
        self.args_text(
            &[
                "collections".into(),
                "delete-item".into(),
                slug.to_string(),
                item_object_id.to_string(),
            ],
            Duration::from_secs(30),
        )
    }

    pub fn collection_update_item(
        &self,
        slug: &str,
        item_object_id: &str,
        note: Option<&str>,
        position: Option<i64>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "collections".into(),
            "update-item".into(),
            slug.to_string(),
            item_object_id.to_string(),
        ];
        if let Some(n) = note.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--note".into());
            args.push(n.into());
        }
        if let Some(p) = position {
            args.push("--position".into());
            args.push(p.to_string());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn webhooks_list(&self) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["webhooks".into(), "list".into()],
            Duration::from_secs(30),
        )
    }

    pub fn webhook_info(&self, id: &str) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["webhooks".into(), "info".into(), id.to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn webhook_create(
        &self,
        url: Option<&str>,
        watch: Option<&str>,
        domain: Option<&str>,
        secret: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["webhooks".into(), "create".into()];
        if let Some(u) = url.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--url".into());
            args.push(u.into());
        }
        if let Some(w) = watch.map(str::trim).filter(|s| !s.is_empty()) {
            for item in w.split(',') {
                if !item.trim().is_empty() {
                    args.push("--watch".into());
                    args.push(item.trim().into());
                }
            }
        }
        if let Some(d) = domain.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--domain".into());
            args.push(d.into());
        }
        if let Some(s) = secret.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--secret".into());
            args.push(s.into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn webhook_update(
        &self,
        id: &str,
        url: Option<&str>,
        watch: Option<&str>,
        domain: Option<&str>,
        secret: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["webhooks".into(), "update".into(), id.to_string()];
        if let Some(u) = url.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--url".into());
            args.push(u.into());
        }
        if let Some(w) = watch.map(str::trim).filter(|s| !s.is_empty()) {
            for item in w.split(',') {
                if !item.trim().is_empty() {
                    args.push("--watch".into());
                    args.push(item.trim().into());
                }
            }
        }
        if let Some(d) = domain.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--domain".into());
            args.push(d.into());
        }
        if let Some(s) = secret.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--secret".into());
            args.push(s.into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn webhook_delete(&self, id: &str) -> Result<String, HfError> {
        self.args_text(
            &["webhooks".into(), "delete".into(), id.to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn webhook_set_enabled(&self, id: &str, enable: bool) -> Result<String, HfError> {
        let sub = if enable { "enable" } else { "disable" };
        self.args_text(
            &["webhooks".into(), sub.into(), id.to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn papers_list(
        &self,
        date: Option<&str>,
        week: Option<&str>,
        month: Option<&str>,
        submitter: Option<&str>,
        sort: Option<&str>,
        limit: u32,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["papers".into(), "list".into()];
        for (flag, val) in [
            ("--date", date),
            ("--week", week),
            ("--month", month),
            ("--submitter", submitter),
            ("--sort", sort),
        ] {
            if let Some(v) = val.map(str::trim).filter(|s| !s.is_empty()) {
                args.push(flag.into());
                args.push(v.into());
            }
        }
        args.push("--limit".into());
        args.push(limit.max(1).to_string());
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn papers_search(&self, query: &str, limit: u32) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &[
                "papers".into(),
                "search".into(),
                query.trim().to_string(),
                "--limit".into(),
                limit.max(1).to_string(),
            ],
            Duration::from_secs(30),
        )
    }

    pub fn paper_info(&self, paper_id: &str) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["papers".into(), "info".into(), paper_id.trim().to_string()],
            Duration::from_secs(30),
        )
    }

    pub fn paper_read(&self, paper_id: &str) -> Result<String, HfError> {
        self.args_text(
            &["papers".into(), "read".into(), paper_id.trim().to_string()],
            Duration::from_secs(60),
        )
    }

    fn capture_json_args(&self, args: &[String], timeout: Duration) -> Result<serde_json::Value, HfError> {
        let mut cmd = self.cmd();
        cmd.args(args);
        let out = capture(cmd, timeout)?;
        if out.code != 0 {
            return Err(HfError::BadOutput(stderr_excerpt(&out)));
        }
        serde_json::from_str(out.stdout.trim()).map_err(|e| HfError::Parse(e.to_string()))
    }

    fn ns_flag(args: &mut Vec<String>, namespace: Option<&str>) {
        if let Some(ns) = namespace.map(str::trim).filter(|n| !n.is_empty()) {
            args.push("--namespace".into());
            args.push(ns.into());
        }
    }

    fn make_command_args(image: &str, command: &str) -> Vec<String> {
        let mut v = vec![image.trim().to_string()];
        for part in command.split_whitespace() {
            if !part.is_empty() {
                v.push(part.to_string());
            }
        }
        v
    }

    pub fn jobs_ps(&self, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "ps".into(), "--format".into(), "json".into()];
        Self::ns_flag(&mut args, namespace);
        self.capture_json_args(&args, Duration::from_secs(30))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn jobs_run(
        &self,
        image: &str,
        command: &str,
        env_file: Option<&str>,
        secrets_file: Option<&str>,
        flavor: Option<&str>,
        timeout: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "run".into()];
        let img = image.trim();
        if !img.is_empty() {
            args.push(img.into());
        }
        args.extend(Self::make_command_args(img, command).into_iter().skip(1));
        if let Some(f) = env_file.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--env-file".into());
            args.push(f.into());
        }
        if let Some(f) = secrets_file.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--secrets-file".into());
            args.push(f.into());
        }
        if let Some(f) = flavor.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--flavor".into());
            args.push(f.into());
        }
        if let Some(t) = timeout.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--timeout".into());
            args.push(t.into());
        }
        Self::ns_flag(&mut args, namespace);
        self.args_text(&args, Duration::from_secs(90))
    }

    pub fn jobs_inspect(&self, job_ids: &str, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "inspect".into()];
        for id in job_ids.split(',') {
            if !id.trim().is_empty() {
                args.push(id.trim().into());
            }
        }
        Self::ns_flag(&mut args, namespace);
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn jobs_logs(
        &self,
        job_id: &str,
        namespace: Option<&str>,
        tail: Option<u32>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "logs".into(), job_id.trim().into()];
        if let Some(n) = tail {
            args.push("-n".into());
            args.push(n.to_string());
        }
        Self::ns_flag(&mut args, namespace);
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn jobs_cancel(&self, job_id: &str, namespace: Option<&str>) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "cancel".into(), job_id.trim().into()];
        Self::ns_flag(&mut args, namespace);
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn jobs_stats(&self, job_ids: &str, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "stats".into()];
        for id in job_ids.split(',') {
            if !id.trim().is_empty() {
                args.push(id.trim().into());
            }
        }
        Self::ns_flag(&mut args, namespace);
        self.args_json(&args, Duration::from_secs(60))
    }

    pub fn jobs_hardware(&self) -> Result<String, HfError> {
        self.args_text(&["jobs".into(), "hardware".into()], Duration::from_secs(30))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn jobs_uv_run(
        &self,
        script: &str,
        script_args: &str,
        image: Option<&str>,
        flavor: Option<&str>,
        env_file: Option<&str>,
        secrets_file: Option<&str>,
        timeout: Option<&str>,
        detach: bool,
        namespace: Option<&str>,
        with_packages: Option<&str>,
        python: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "uv".into(), "run".into(), script.trim().into()];
        for a in script_args.split_whitespace() {
            if !a.is_empty() {
                args.push(a.to_string());
            }
        }
        Self::add_endpoint_opt(&mut args, "--image", image);
        Self::add_endpoint_opt(&mut args, "--flavor", flavor);
        Self::add_endpoint_opt(&mut args, "--env-file", env_file);
        Self::add_endpoint_opt(&mut args, "--secrets-file", secrets_file);
        Self::add_endpoint_opt(&mut args, "--timeout", timeout);
        if detach {
            args.push("--detach".into());
        }
        Self::ns_flag(&mut args, namespace);
        Self::add_endpoint_opt(&mut args, "--with", with_packages);
        Self::add_endpoint_opt(&mut args, "--python", python);
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn jobs_scheduled_ps(&self, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec![
            "jobs".into(),
            "scheduled".into(),
            "ps".into(),
            "--format".into(),
            "json".into(),
        ];
        Self::ns_flag(&mut args, namespace);
        self.capture_json_args(&args, Duration::from_secs(30))
    }

    pub fn jobs_scheduled_inspect(
        &self,
        ids: &str,
        namespace: Option<&str>,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "scheduled".into(), "inspect".into()];
        for id in ids.split(',') {
            if !id.trim().is_empty() {
                args.push(id.trim().into());
            }
        }
        Self::ns_flag(&mut args, namespace);
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn jobs_scheduled_run(
        &self,
        schedule: &str,
        image: &str,
        command: &str,
        flavor: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["jobs".into(), "scheduled".into(), "run".into(), schedule.trim().into()];
        let img = image.trim();
        if !img.is_empty() {
            args.push(img.into());
        }
        args.extend(Self::make_command_args(img, command).into_iter().skip(1));
        if let Some(f) = flavor.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--flavor".into());
            args.push(f.into());
        }
        Self::ns_flag(&mut args, namespace);
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn jobs_scheduled_action(
        &self,
        action: &str,
        scheduled_id: &str,
        namespace: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "jobs".into(),
            "scheduled".into(),
            action.into(),
            scheduled_id.trim().into(),
        ];
        Self::ns_flag(&mut args, namespace);
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn endpoints_list(&self, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["endpoints".into(), "list".into()];
        Self::ns_flag(&mut args, namespace);
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn endpoint_describe(&self, name: &str, namespace: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["endpoints".into(), "describe".into(), name.trim().into()];
        Self::ns_flag(&mut args, namespace);
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn endpoints_catalog_list(&self) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["endpoints".into(), "catalog".into(), "list".into()],
            Duration::from_secs(30),
        )
    }

    fn add_endpoint_opt(args: &mut Vec<String>, flag: &str, val: Option<&str>) {
        if let Some(v) = val.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(flag.into());
            args.push(v.into());
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn endpoint_deploy(
        &self,
        name: &str,
        namespace: Option<&str>,
        repo: Option<&str>,
        framework: Option<&str>,
        accelerator: Option<&str>,
        instance_size: Option<&str>,
        instance_type: Option<&str>,
        region: Option<&str>,
        vendor: Option<&str>,
        task: Option<&str>,
        min_replica: Option<u32>,
        max_replica: Option<u32>,
        scale_to_zero_timeout: Option<u32>,
        scaling_metric: Option<&str>,
        scaling_threshold: Option<f64>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["endpoints".into(), "deploy".into(), name.trim().into()];
        Self::add_endpoint_opt(&mut args, "--namespace", namespace);
        Self::add_endpoint_opt(&mut args, "--repo", repo);
        Self::add_endpoint_opt(&mut args, "--framework", framework);
        Self::add_endpoint_opt(&mut args, "--accelerator", accelerator);
        Self::add_endpoint_opt(&mut args, "--instance-size", instance_size);
        Self::add_endpoint_opt(&mut args, "--instance-type", instance_type);
        Self::add_endpoint_opt(&mut args, "--region", region);
        Self::add_endpoint_opt(&mut args, "--vendor", vendor);
        Self::add_endpoint_opt(&mut args, "--task", task);
        for (flag, v) in [
            ("--min-replica", min_replica.map(|x| x.to_string())),
            ("--max-replica", max_replica.map(|x| x.to_string())),
            ("--scale-to-zero-timeout", scale_to_zero_timeout.map(|x| x.to_string())),
            ("--scaling-threshold", scaling_threshold.map(|x| x.to_string())),
        ] {
            if let Some(v) = v {
                args.push(flag.into());
                args.push(v);
            }
        }
        Self::add_endpoint_opt(&mut args, "--scaling-metric", scaling_metric);
        self.args_text(&args, Duration::from_secs(60))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn endpoint_update(
        &self,
        name: &str,
        namespace: Option<&str>,
        repo: Option<&str>,
        framework: Option<&str>,
        accelerator: Option<&str>,
        instance_size: Option<&str>,
        instance_type: Option<&str>,
        region: Option<&str>,
        vendor: Option<&str>,
        task: Option<&str>,
        min_replica: Option<u32>,
        max_replica: Option<u32>,
        scale_to_zero_timeout: Option<u32>,
        scaling_metric: Option<&str>,
        scaling_threshold: Option<f64>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["endpoints".into(), "update".into(), name.trim().into()];
        Self::add_endpoint_opt(&mut args, "--namespace", namespace);
        Self::add_endpoint_opt(&mut args, "--repo", repo);
        Self::add_endpoint_opt(&mut args, "--framework", framework);
        Self::add_endpoint_opt(&mut args, "--accelerator", accelerator);
        Self::add_endpoint_opt(&mut args, "--instance-size", instance_size);
        Self::add_endpoint_opt(&mut args, "--instance-type", instance_type);
        Self::add_endpoint_opt(&mut args, "--region", region);
        Self::add_endpoint_opt(&mut args, "--vendor", vendor);
        Self::add_endpoint_opt(&mut args, "--task", task);
        for (flag, v) in [
            ("--min-replica", min_replica.map(|x| x.to_string())),
            ("--max-replica", max_replica.map(|x| x.to_string())),
            ("--scale-to-zero-timeout", scale_to_zero_timeout.map(|x| x.to_string())),
            ("--scaling-threshold", scaling_threshold.map(|x| x.to_string())),
        ] {
            if let Some(v) = v {
                args.push(flag.into());
                args.push(v);
            }
        }
        Self::add_endpoint_opt(&mut args, "--scaling-metric", scaling_metric);
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn endpoint_catalog_deploy(
        &self,
        repo: Option<&str>,
        name: Option<&str>,
        accelerator: Option<&str>,
        namespace: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["endpoints".into(), "catalog".into(), "deploy".into()];
        Self::add_endpoint_opt(&mut args, "--repo", repo);
        Self::add_endpoint_opt(&mut args, "--name", name);
        Self::add_endpoint_opt(&mut args, "--accelerator", accelerator);
        Self::add_endpoint_opt(&mut args, "--namespace", namespace);
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn endpoint_action(
        &self,
        action: &str,
        name: &str,
        namespace: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "endpoints".into(),
            action.into(),
            name.trim().into(),
        ];
        Self::ns_flag(&mut args, namespace);
        if action == "delete" {
            args.push("--yes".into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn buckets_list(&self, argument: Option<&str>, search: Option<&str>) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["buckets".into(), "ls".into()];
        if let Some(a) = argument.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(a.into());
        }
        if let Some(s) = search.map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--search".into());
            args.push(s.into());
        }
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn bucket_info(&self, id: &str) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &["buckets".into(), "info".into(), id.trim().into()],
            Duration::from_secs(30),
        )
    }

    pub fn bucket_create(&self, id: &str, private: bool, region: Option<&str>) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["buckets".into(), "create".into(), id.trim().into()];
        if private {
            args.push("--private".into());
        }
        Self::add_endpoint_opt(&mut args, "--region", region);
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn bucket_delete(&self, id: &str) -> Result<String, HfError> {
        self.args_text(
            &["buckets".into(), "delete".into(), id.trim().into()],
            Duration::from_secs(30),
        )
    }

    pub fn bucket_move(&self, from: &str, to: &str) -> Result<String, HfError> {
        self.args_text(
            &["buckets".into(), "move".into(), from.trim().into(), to.trim().into()],
            Duration::from_secs(30),
        )
    }

    pub fn bucket_cp(&self, src: &str, dst: &str) -> Result<String, HfError> {
        self.args_text(
            &["buckets".into(), "cp".into(), src.trim().into(), dst.trim().into()],
            Duration::from_secs(120),
        )
    }

    pub fn bucket_rm(
        &self,
        path: &str,
        dry_run: bool,
        include: &[String],
        exclude: &[String],
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["buckets".into(), "rm".into(), path.trim().into()];
        if dry_run {
            args.push("--dry-run".into());
        }
        for p in include {
            if !p.trim().is_empty() {
                args.push("--include".into());
                args.push(p.trim().into());
            }
        }
        for p in exclude {
            if !p.trim().is_empty() {
                args.push("--exclude".into());
                args.push(p.trim().into());
            }
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bucket_sync(
        &self,
        source: &str,
        dest: &str,
        delete: bool,
        ignore_times: bool,
        ignore_sizes: bool,
        dry_run: bool,
        filter_from: Option<&str>,
        include: &[String],
        exclude: &[String],
        plan: Option<&str>,
        apply: Option<&str>,
        existing: bool,
        ignore_existing: bool,
        verbose: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["buckets".into(), "sync".into(), source.trim().into(), dest.trim().into()];
        if delete {
            args.push("--delete".into());
        }
        if ignore_times {
            args.push("--ignore-times".into());
        }
        if ignore_sizes {
            args.push("--ignore-sizes".into());
        }
        if dry_run {
            args.push("--dry-run".into());
        }
        Self::add_endpoint_opt(&mut args, "--filter-from", filter_from);
        for p in include {
            if !p.trim().is_empty() {
                args.push("--include".into());
                args.push(p.trim().into());
            }
        }
        for p in exclude {
            if !p.trim().is_empty() {
                args.push("--exclude".into());
                args.push(p.trim().into());
            }
        }
        Self::add_endpoint_opt(&mut args, "--plan", plan);
        Self::add_endpoint_opt(&mut args, "--apply", apply);
        if existing {
            args.push("--existing".into());
        }
        if ignore_existing {
            args.push("--ignore-existing".into());
        }
        if verbose {
            args.push("--verbose".into());
        }
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn env_info(&self) -> Result<String, HfError> {
        self.args_text(&["env".into()], Duration::from_secs(30))
    }

    pub fn update_cli(&self) -> Result<String, HfError> {
        self.args_text(&["update".into()], Duration::from_secs(180))
    }

    pub fn skills_list(&self) -> Result<String, HfError> {
        self.args_text(&["skills".into(), "list".into()], Duration::from_secs(30))
    }

    pub fn skills_preview(&self) -> Result<String, HfError> {
        self.args_text(&["skills".into(), "preview".into()], Duration::from_secs(30))
    }

    pub fn skills_add(
        &self,
        name: Option<&str>,
        claude: bool,
        global: bool,
        dest: Option<&str>,
        force: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["skills".into(), "add".into()];
        if let Some(n) = name.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(n.into());
        }
        if claude {
            args.push("--claude".into());
        }
        if global {
            args.push("--global".into());
        }
        Self::add_endpoint_opt(&mut args, "--dest", dest);
        if force {
            args.push("--force".into());
        }
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn skills_update(
        &self,
        name: Option<&str>,
        claude: bool,
        global: bool,
        dest: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["skills".into(), "update".into()];
        if let Some(n) = name.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(n.into());
        }
        if claude {
            args.push("--claude".into());
        }
        if global {
            args.push("--global".into());
        }
        Self::add_endpoint_opt(&mut args, "--dest", dest);
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn extensions_list(&self) -> Result<String, HfError> {
        self.args_text(&["extensions".into(), "list".into()], Duration::from_secs(30))
    }

    pub fn extensions_search(&self, query: Option<&str>) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["extensions".into(), "search".into()];
        if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            args.push(q.into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn extensions_install(&self, repo_id: &str, force: bool) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["extensions".into(), "install".into(), repo_id.trim().into()];
        if force {
            args.push("--force".into());
        }
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn extensions_remove(&self, name: &str) -> Result<String, HfError> {
        self.args_text(
            &["extensions".into(), "remove".into(), name.trim().into()],
            Duration::from_secs(30),
        )
    }

    pub fn cache_ls(
        &self,
        cache_dir: Option<&str>,
        filter: Option<&str>,
        sort: Option<&str>,
        limit: Option<u32>,
        revisions: bool,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec!["cache".into(), "ls".into()];
        Self::add_endpoint_opt(&mut args, "--cache-dir", cache_dir);
        Self::add_endpoint_opt(&mut args, "--filter", filter);
        Self::add_endpoint_opt(&mut args, "--sort", sort);
        if let Some(n) = limit {
            args.push("--limit".into());
            args.push(n.to_string());
        }
        if revisions {
            args.push("--revisions".into());
        }
        self.args_json(&args, Duration::from_secs(30))
    }

    pub fn cache_prune(&self, cache_dir: Option<&str>, dry_run: bool) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["cache".into(), "prune".into()];
        Self::add_endpoint_opt(&mut args, "--cache-dir", cache_dir);
        if dry_run {
            args.push("--dry-run".into());
        } else {
            args.push("-y".into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn cache_rm(
        &self,
        targets: &[String],
        cache_dir: Option<&str>,
        dry_run: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["cache".into(), "rm".into()];
        for t in targets {
            if !t.trim().is_empty() {
                args.push(t.trim().into());
            }
        }
        Self::add_endpoint_opt(&mut args, "--cache-dir", cache_dir);
        if dry_run {
            args.push("--dry-run".into());
        } else {
            args.push("-y".into());
        }
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn cache_verify(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        revision: Option<&str>,
        cache_dir: Option<&str>,
        local_dir: Option<&str>,
        fail_missing: bool,
        fail_extra: bool,
    ) -> Result<serde_json::Value, HfError> {
        let mut args: Vec<String> = vec![
            "cache".into(),
            "verify".into(),
            repo_id.trim().into(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        Self::add_endpoint_opt(&mut args, "--revision", revision);
        Self::add_endpoint_opt(&mut args, "--cache-dir", cache_dir);
        Self::add_endpoint_opt(&mut args, "--local-dir", local_dir);
        if fail_missing {
            args.push("--fail-on-missing-files".into());
        }
        if fail_extra {
            args.push("--fail-on-extra-files".into());
        }
        self.args_json(&args, Duration::from_secs(120))
    }

    pub fn auth_list(&self) -> Result<serde_json::Value, HfError> {
        self.args_json(&["auth".into(), "list".into()], Duration::from_secs(30))
    }

    pub fn auth_whoami(&self) -> Result<serde_json::Value, HfError> {
        self.args_json(&["auth".into(), "whoami".into()], Duration::from_secs(30))
    }

    pub fn auth_token(&self) -> Result<String, HfError> {
        self.args_text(&["auth".into(), "token".into()], Duration::from_secs(30))
    }

    pub fn auth_login(
        &self,
        token: &str,
        add_to_git_credential: bool,
        force: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["auth".into(), "login".into()];
        if !token.trim().is_empty() {
            args.push("--token".into());
            args.push(token.trim().into());
        }
        if add_to_git_credential {
            args.push("--add-to-git-credential".into());
        }
        if force {
            args.push("--force".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn auth_logout(&self, token_name: Option<&str>) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["auth".into(), "logout".into()];
        Self::add_endpoint_opt(&mut args, "--token-name", token_name);
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn auth_switch(
        &self,
        token_name: &str,
        add_to_git_credential: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["auth".into(), "switch".into()];
        if !token_name.trim().is_empty() {
            args.push("--token-name".into());
            args.push(token_name.trim().into());
        }
        if add_to_git_credential {
            args.push("--add-to-git-credential".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn repos_create(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        space_sdk: Option<&str>,
        private: bool,
        public: bool,
        protected: bool,
        exist_ok: bool,
        region: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "repos".into(),
            "create".into(),
            repo_id.trim().into(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        Self::add_endpoint_opt(&mut args, "--space-sdk", space_sdk);
        if private {
            args.push("--private".into());
        }
        if public {
            args.push("--public".into());
        }
        if protected {
            args.push("--protected".into());
        }
        if exist_ok {
            args.push("--exist-ok".into());
        }
        Self::add_endpoint_opt(&mut args, "--region", region);
        self.args_text(&args, Duration::from_secs(60))
    }

    pub fn repos_delete(&self, repo_id: &str, repo_type: RepoType) -> Result<String, HfError> {
        self.args_text(
            &[
                "repos".into(),
                "delete".into(),
                repo_id.trim().into(),
                "--type".into(),
                repo_type.as_str().into(),
                "-y".into(),
            ],
            Duration::from_secs(60),
        )
    }

    pub fn repos_duplicate(
        &self,
        from_id: &str,
        to_id: Option<&str>,
        repo_type: RepoType,
        private: bool,
        public: bool,
        protected: bool,
        exist_ok: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["repos".into(), "duplicate".into(), from_id.trim().into()];
        if let Some(to) = to_id.map(str::trim).filter(|t| !t.is_empty()) {
            args.push(to.into());
        }
        args.push("--type".into());
        args.push(repo_type.as_str().into());
        if private {
            args.push("--private".into());
        }
        if public {
            args.push("--public".into());
        }
        if protected {
            args.push("--protected".into());
        }
        if exist_ok {
            args.push("--exist-ok".into());
        }
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn repos_move(
        &self,
        from_id: &str,
        to_id: &str,
        repo_type: RepoType,
    ) -> Result<String, HfError> {
        self.args_text(
            &[
                "repos".into(),
                "move".into(),
                from_id.trim().into(),
                to_id.trim().into(),
                "--type".into(),
                repo_type.as_str().into(),
            ],
            Duration::from_secs(60),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn repos_delete_files(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        patterns: &[String],
        revision: Option<&str>,
        commit_message: Option<&str>,
        commit_description: Option<&str>,
        create_pr: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "repos".into(),
            "delete-files".into(),
            repo_id.trim().into(),
        ];
        for p in patterns {
            if !p.trim().is_empty() {
                args.push(p.trim().into());
            }
        }
        args.push("--type".into());
        args.push(repo_type.as_str().into());
        Self::add_endpoint_opt(&mut args, "--revision", revision);
        Self::add_endpoint_opt(&mut args, "--commit-message", commit_message);
        Self::add_endpoint_opt(&mut args, "--commit-description", commit_description);
        if create_pr {
            args.push("--create-pr".into());
        }
        self.args_text(&args, Duration::from_secs(90))
    }

    pub fn repos_settings(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        gated: Option<&str>,
        private: bool,
        public: bool,
        protected: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "repos".into(),
            "settings".into(),
            repo_id.trim().into(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        Self::add_endpoint_opt(&mut args, "--gated", gated);
        if private {
            args.push("--private".into());
        }
        if public {
            args.push("--public".into());
        }
        if protected {
            args.push("--protected".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn repo_branch_create(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        branch: &str,
        revision: Option<&str>,
        exist_ok: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "repos".into(),
            "branch".into(),
            "create".into(),
            repo_id.trim().into(),
            branch.trim().into(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        Self::add_endpoint_opt(&mut args, "--revision", revision);
        if exist_ok {
            args.push("--exist-ok".into());
        }
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn repo_branch_delete(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        branch: &str,
    ) -> Result<String, HfError> {
        self.args_text(
            &[
                "repos".into(),
                "branch".into(),
                "delete".into(),
                repo_id.trim().into(),
                branch.trim().into(),
                "--type".into(),
                repo_type.as_str().into(),
            ],
            Duration::from_secs(30),
        )
    }

    pub fn repo_tag_create(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        tag: &str,
        revision: Option<&str>,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec![
            "repos".into(),
            "tag".into(),
            "create".into(),
            repo_id.trim().into(),
            tag.trim().into(),
            "--type".into(),
            repo_type.as_str().into(),
        ];
        Self::add_endpoint_opt(&mut args, "--revision", revision);
        self.args_text(&args, Duration::from_secs(30))
    }

    pub fn repo_tag_delete(
        &self,
        repo_id: &str,
        repo_type: RepoType,
        tag: &str,
    ) -> Result<String, HfError> {
        self.args_text(
            &[
                "repos".into(),
                "tag".into(),
                "delete".into(),
                repo_id.trim().into(),
                tag.trim().into(),
                "--type".into(),
                repo_type.as_str().into(),
            ],
            Duration::from_secs(30),
        )
    }

    pub fn repo_tag_list(
        &self,
        repo_id: &str,
        repo_type: RepoType,
    ) -> Result<serde_json::Value, HfError> {
        self.args_json(
            &[
                "repos".into(),
                "tag".into(),
                "ls".into(),
                repo_id.trim().into(),
                "--type".into(),
                repo_type.as_str().into(),
            ],
            Duration::from_secs(30),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hf_sync(
        &self,
        source: &str,
        dest: &str,
        delete: bool,
        ignore_times: bool,
        ignore_sizes: bool,
        dry_run: bool,
        filter_from: Option<&str>,
        include: &[String],
        exclude: &[String],
        plan: Option<&str>,
        apply: Option<&str>,
        existing: bool,
        ignore_existing: bool,
        verbose: bool,
    ) -> Result<String, HfError> {
        let mut args: Vec<String> = vec!["sync".into(), source.trim().into(), dest.trim().into()];
        if delete {
            args.push("--delete".into());
        }
        if ignore_times {
            args.push("--ignore-times".into());
        }
        if ignore_sizes {
            args.push("--ignore-sizes".into());
        }
        if dry_run {
            args.push("--dry-run".into());
        }
        Self::add_endpoint_opt(&mut args, "--filter-from", filter_from);
        for p in include {
            if !p.trim().is_empty() {
                args.push("--include".into());
                args.push(p.trim().into());
            }
        }
        for p in exclude {
            if !p.trim().is_empty() {
                args.push("--exclude".into());
                args.push(p.trim().into());
            }
        }
        Self::add_endpoint_opt(&mut args, "--plan", plan);
        Self::add_endpoint_opt(&mut args, "--apply", apply);
        if existing {
            args.push("--existing".into());
        }
        if ignore_existing {
            args.push("--ignore-existing".into());
        }
        if verbose {
            args.push("--verbose".into());
        }
        self.args_text(&args, Duration::from_secs(120))
    }

    pub fn repo_total_size(&self, repo_id: &str) -> Result<u64, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["models", "ls", repo_id, "--recursive", "--json"]);
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::Exit(out.code));
        }
        parse_repo_total_size(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// Fetch model README (kept for existing call sites).
    pub fn fetch_readme(&self, repo_id: &str) -> Result<String, HfError> {
        self.fetch_readme_for(RepoType::Model, repo_id)
    }

    /// Fetch README/card for any repo type via `<type> card --text`, falling back
    /// to downloading README.md into a temp dir.
    pub fn fetch_readme_for(&self, repo_type: RepoType, repo_id: &str) -> Result<String, HfError> {
        if let Ok(text) = self.fetch_repo_card(repo_type, repo_id) {
            return Ok(text);
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!("hf-gui-readme-{}-{nanos}", std::process::id()));
        if let Err(e) = std::fs::create_dir_all(&tmp) {
            return Err(HfError::BadOutput(format!(
                "failed to create temporary directory: {e}"
            )));
        }
        let mut cmd = self.cmd();
        cmd.arg("download").arg(repo_id).arg("README.md");
        if repo_type != RepoType::Model {
            cmd.arg("--type").arg(repo_type.as_str());
        }
        cmd.arg("--local-dir").arg(&tmp).arg("--quiet");
        let out = capture(cmd, Duration::from_secs(60));
        let result = match out {
            Ok(o) if o.code == 0 => match std::fs::read_to_string(tmp.join("README.md")) {
                Ok(text) => Ok(text),
                Err(e) => Err(HfError::BadOutput(format!("README.md was not downloaded: {e}"))),
            },
            Ok(o) => {
                let msg = o
                    .stderr
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                Err(HfError::BadOutput(if msg.is_empty() {
                    format!("hf exited with code {}", o.code)
                } else {
                    msg
                }))
            }
            Err(e) => Err(HfError::from(e)),
        };
        let _ = std::fs::remove_dir_all(&tmp);
        result
    }

    /// Run `hf download <id> --local-dir <root>/<model>.<author>` and stream
    /// stderr progress lines.
    ///
    /// No `--quiet`: in hf 1.16 it disables the progress bar. tqdm also turns
    /// itself off when stderr is not a TTY, so set `TQDM_POSITION=-1` and
    /// `HF_HUB_DISABLE_PROGRESS_BARS=0`.
    pub fn spawn_download(&self, repo_id: &str) -> Result<SpawnedProcess, HfError> {
        let target = self.target_dir(repo_id);
        self.spawn_download_to(repo_id, &target)
    }

    /// Run `hf download` into an explicit target directory.
    pub fn spawn_download_to(
        &self,
        repo_id: &str,
        target: &std::path::Path,
    ) -> Result<SpawnedProcess, HfError> {
        self.spawn_download_with_options(repo_id, target, &DownloadOptions::default())
    }

    /// Run `hf download` with file filters/revision/flags.
    pub fn spawn_download_with_options(
        &self,
        repo_id: &str,
        target: &std::path::Path,
        opts: &DownloadOptions,
    ) -> Result<SpawnedProcess, HfError> {
        let mut cmd = self.cmd();
        cmd.arg("download").arg(repo_id);
        let repo_type = opts.repo_type.trim();
        if !repo_type.is_empty() && repo_type != "model" {
            cmd.arg("--type").arg(repo_type);
        }
        cmd.arg("--local-dir").arg(target);
        if let Some(rev) = opts.revision.as_deref() {
            if !rev.trim().is_empty() {
                cmd.arg("--revision").arg(rev.trim());
            }
        }
        for pat in &opts.include {
            let p = pat.trim();
            if !p.is_empty() {
                cmd.arg("--include").arg(p);
            }
        }
        for pat in &opts.exclude {
            let p = pat.trim();
            if !p.is_empty() {
                cmd.arg("--exclude").arg(p);
            }
        }
        if opts.force_download {
            cmd.arg("--force-download");
        }
        if opts.dry_run {
            cmd.arg("--dry-run");
        }
        if let Some(n) = opts.max_workers {
            if n > 0 {
                cmd.arg("--max-workers").arg(n.to_string());
            }
        }
        cmd.env("TQDM_POSITION", "-1");
        cmd.env("HF_HUB_DISABLE_PROGRESS_BARS", "0");
        // The Xet backend restarts a file after an interruption; the HTTP
        // path resumes .incomplete via Range, which pause/resume relies on.
        cmd.env("HF_HUB_DISABLE_XET", "1");
        SpawnedProcess::new(cmd).map_err(HfError::from)
    }
}

fn stderr_excerpt(out: &CapturedOutput) -> String {
    let msg = out
        .stderr
        .lines()
        .rev()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if msg.is_empty() {
        format!("hf exited with code {}", out.code)
    } else {
        msg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Скрипт-двойник `hf`: подменяет `sh -c` через bash в тестовом окружении.
    /// (В тестах используется bash как подставной "hf".)
    fn bash_binary() -> PathBuf {
        let candidates = [
            "/run/current-system/sw/bin/bash",
            "/nix/store/9g53s4a9kv7k5xbfjhyaxjymgw62di6r-bash-interactive-5.3p9/bin/bash",
        ];
        for c in candidates {
            if Path::new(c).exists() {
                return PathBuf::from(c);
            }
        }
        PathBuf::from("bash")
    }

    #[test]
    fn search_models_parses_fixture_json() {
        // Через bash fake-hf: `--version` и `models ls --json` скрипт print fixture.
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(
            &hf,
            "#!/run/current-system/sw/bin/bash\n\
             if [ \"$1\" = \"--version\" ]; then echo \"hf 1.0.0\"; exit 0; fi\n\
             if [ \"$1\" = \"models\" ] && [ \"$2\" = \"ls\" ]; then echo '[{\"id\":\"openai/gpt2\",\"downloads\":42}]'; exit 0; fi\n\
             echo '[]'; exit 0\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }

        let client = HfClient::new(hf);
        let items = client.search_models("gpt", 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "openai/gpt2");
        assert_eq!(items[0].downloads, Some(42));
    }

    #[test]
    fn version_parses_output() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\necho 'hf 2.0.0'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }

        let client = HfClient::new(hf);
        let v = client.version().unwrap();
        assert_eq!(v, "hf 2.0.0");
    }

    #[test]
    fn whoami_returns_username_or_none() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\necho '{\"username\":\"andy\"}'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }

        let client = HfClient::new(hf);
        let name = client.whoami().unwrap();
        assert_eq!(name.as_deref(), Some("andy"));
    }

    #[test]
    fn storage_root_defaults_to_home_models() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\n").unwrap();
        let client = HfClient::new(hf);
        let root = client.storage_root();
        assert!(root.to_string_lossy().ends_with("models"), "{root:?}");
    }

    #[test]
    fn storage_root_uses_configured_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\n").unwrap();
        let client = HfClient::new(hf).with_storage_dir(Some(tmp.path().to_path_buf()));
        assert_eq!(client.storage_root(), tmp.path());
    }

    #[test]
    fn target_dir_uses_model_dot_author_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\n").unwrap();
        let client = HfClient::new(hf).with_storage_dir(Some(tmp.path().join("models")));
        let target = client.target_dir("systran/faster-whisper-base");
        assert_eq!(
            target,
            tmp.path().join("models").join("faster-whisper-base.systran")
        );
        // model/ prefix is stripped
        let target2 = client.target_dir("model/systran/faster-whisper-base");
        assert_eq!(target2, target);
        // explicit subdirectory
        let nested = client
            .target_dir_with_subdir("systran/faster-whisper-base", "LLM/Qwen")
            .unwrap();
        assert_eq!(
            nested,
            tmp.path().join("models").join("LLM").join("Qwen").join("faster-whisper-base.systran")
        );
    }

    #[test]
    fn spawn_download_passes_local_dir_target() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" > \"{}\"\necho \"ENV:$TQDM_POSITION:$HF_HUB_DISABLE_PROGRESS_BARS:$HF_HUB_DISABLE_XET\" >> \"{}\"\n",
            log.display(),
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let storage = tmp.path().join("storage");
        let client = HfClient::new(hf).with_storage_dir(Some(storage.clone()));
        let mut child = client.spawn_download("org/name").unwrap();
        let mut tries = 0;
        while child.try_wait().is_none() && tries < 200 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            tries += 1;
        }
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("--local-dir"), "{recorded}");
        assert!(recorded.contains("download"), "{recorded}");
        assert!(recorded.contains("org/name"), "{recorded}");
        assert!(
            recorded.contains(&storage.join("name.org").to_string_lossy().to_string()),
            "{recorded}"
        );
        assert!(!recorded.contains("--quiet"), "quiet suppresses progress: {recorded}");
        assert!(recorded.contains("ENV:-1:0:1"), "progress env: {recorded}");
    }

    #[test]
    fn fetch_readme_downloads_into_local_dir_and_reads_text() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let script = "#!/run/current-system/sw/bin/bash\ndir=\"\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = \"--local-dir\" ]; then shift; dir=\"$1\"; fi\n  shift\ndone\nmkdir -p \"$dir\"\nprintf '# Hello\\n\\nworld\\n' > \"$dir/README.md\"\n";
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let text = client.fetch_readme("org/model").unwrap();
        assert_eq!(text, "# Hello\n\nworld\n");
    }

    #[test]
    fn repo_total_size_passes_recursive_json_and_sums_sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(
            &hf,
            "#!/run/current-system/sw/bin/bash\necho '[{\"path\":\"a\",\"size\":100},{\"path\":\"d\"},{\"path\":\"b\",\"size\":23}]'\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        assert_eq!(client.repo_total_size("org/name").unwrap(), 123);
    }

    #[test]
    fn search_models_surfaces_exit_code_error() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\nexit 7\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }

        let client = HfClient::new(hf);
        let err = client.search_models("x", 5).unwrap_err();
        assert!(matches!(err, HfError::Exit(7)));
    }

    #[test]
    fn search_filters_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" > \"{}\"\necho '[]'\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let filters = SearchFilters {
            query: "llama".into(),
            author: "meta".into(),
            tags: vec!["text-generation".into(), "en".into()],
            num_parameters: "min:6B,max:12B".into(),
            sort: Some("downloads".into()),
            limit: 15,
        };
        client.search_models_filtered(&filters, None).unwrap();
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("--search llama"), "{recorded}");
        assert!(recorded.contains("--author meta"), "{recorded}");
        assert!(recorded.contains("--filter text-generation"), "{recorded}");
        assert!(recorded.contains("--filter en"), "{recorded}");
        assert!(recorded.contains("--num-parameters min:6B,max:12B"), "{recorded}");
        assert!(recorded.contains("--sort downloads"), "{recorded}");
        assert!(recorded.contains("--limit 15"), "{recorded}");
        assert!(recorded.contains("--json"), "{recorded}");
    }

    #[test]
    fn list_repo_files_parses_json_and_revision() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" > \"{}\"\necho '[{{\"path\":\"a.bin\",\"size\":10}}]'\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let files = client.list_repo_files("org/m", Some("rev1")).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "a.bin");
        assert_eq!(files[0].size, Some(10));
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("--recursive"), "{recorded}");
        assert!(recorded.contains("--revision rev1"), "{recorded}");
    }

    #[test]
    fn download_options_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" > \"{}\"\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let target = tmp.path().join("target");
        let opts = DownloadOptions {
            repo_type: "dataset".into(),
            include: vec!["*.json".into(), "README.md".into()],
            exclude: vec!["*.bin".into()],
            revision: Some("main".into()),
            force_download: true,
            dry_run: true,
            max_workers: Some(4),
        };
        let mut child = client.spawn_download_with_options("org/m", &target, &opts).unwrap();
        let mut tries = 0;
        while child.try_wait().is_none() && tries < 200 {
            std::thread::sleep(Duration::from_millis(10));
            tries += 1;
        }
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("--revision main"), "{recorded}");
        assert!(recorded.contains("--include *.json"), "{recorded}");
        assert!(recorded.contains("--include README.md"), "{recorded}");
        assert!(recorded.contains("--exclude *.bin"), "{recorded}");
        assert!(recorded.contains("--force-download"), "{recorded}");
        assert!(recorded.contains("--dry-run"), "{recorded}");
        assert!(recorded.contains("--max-workers 4"), "{recorded}");
    }

    #[test]
    fn upload_commands_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" >> \"{}\"\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let local = tmp.path().join("file.bin");
        std::fs::write(&local, b"x").unwrap();
        let opts = UploadOptions {
            repo_type: "dataset".into(),
            revision: Some("dev".into()),
            private: true,
            include: vec!["*.json".into()],
            exclude: vec!["*.bin".into()],
            delete: vec!["old/*".into()],
            commit_message: Some("msg".into()),
            commit_description: Some("desc".into()),
            create_pr: true,
            ..UploadOptions::default()
        };
        let mut child = client.spawn_upload("org/ds", &local, Some("sub/dir"), &opts).unwrap();
        let mut tries = 0;
        while child.try_wait().is_none() && tries < 200 {
            std::thread::sleep(Duration::from_millis(10));
            tries += 1;
        }
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("upload org/ds"), "{recorded}");
        assert!(recorded.contains("sub/dir"), "{recorded}");
        assert!(recorded.contains("--type dataset"), "{recorded}");
        assert!(recorded.contains("--revision dev"), "{recorded}");
        assert!(recorded.contains("--private"), "{recorded}");
        assert!(recorded.contains("--include *.json"), "{recorded}");
        assert!(recorded.contains("--exclude *.bin"), "{recorded}");
        assert!(recorded.contains("--delete old/*"), "{recorded}");
        assert!(recorded.contains("--commit-message msg"), "{recorded}");
        assert!(recorded.contains("--commit-description desc"), "{recorded}");
        assert!(recorded.contains("--create-pr"), "{recorded}");

        let folder = tmp.path().join("folder");
        std::fs::create_dir_all(&folder).unwrap();
        let opts2 = UploadOptions {
            repo_type: "model".into(),
            num_workers: Some(8),
            no_report: true,
            no_bars: false,
            ..UploadOptions::default()
        };
        let mut child2 = client
            .spawn_upload_large_folder("org/model", &folder, &opts2)
            .unwrap();
        let mut tries = 0;
        while child2.try_wait().is_none() && tries < 200 {
            std::thread::sleep(Duration::from_millis(10));
            tries += 1;
        }
        let recorded2 = std::fs::read_to_string(&log).unwrap();
        assert!(recorded2.contains("upload-large-folder org/model"), "{recorded2}");
        assert!(recorded2.contains("--num-workers 8"), "{recorded2}");
        assert!(recorded2.contains("--no-report"), "{recorded2}");
    }

    #[test]
    fn datasets_and_spaces_commands_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" >> \"{}\"\necho '[]'\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let filters = SearchFilters {
            query: "code".into(),
            author: "org".into(),
            tags: vec!["text".into()],
            num_parameters: "min:1B".into(),
            sort: Some("downloads".into()),
            limit: 5,
        };
        let _ = client.search_repos_filtered(RepoType::Dataset, &filters, None);
        let _ = client.spaces_search("image", Some("chat"), Some("gradio"), 3);
        let _ = client.datasets_parquet("org/ds", Some("en"), Some("train"));
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("datasets ls"), "{recorded}");
        assert!(recorded.contains("--search code"), "{recorded}");
        assert!(!recorded.contains("--num-parameters"), "{recorded}");
        assert!(recorded.contains("spaces search image"), "{recorded}");
        assert!(recorded.contains("--filter chat"), "{recorded}");
        assert!(recorded.contains("--sdk gradio"), "{recorded}");
        assert!(recorded.contains("datasets parquet org/ds"), "{recorded}");
        assert!(recorded.contains("--subset en"), "{recorded}");
        assert!(recorded.contains("--split train"), "{recorded}");
    }

    #[test]
    fn space_actions_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" >> \"{}\"\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let _ = client.space_restart("org/sp", true);
        let _ = client.space_settings("org/sp", Some(300), Some("cpu-basic"));
        let _ = client.space_secrets_delete("org/sp", "TOKEN");
        let local = tmp.path().join("app.py");
        std::fs::write(&local, b"print(1)").unwrap();
        let _ = client.space_hot_reload("org/sp", Some("app.py"), &local);
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert!(recorded.contains("spaces restart org/sp --factory-reboot"), "{recorded}");
        assert!(recorded.contains("spaces settings org/sp --sleep-time 300 --hardware cpu-basic"), "{recorded}");
        assert!(recorded.contains("spaces secrets delete org/sp TOKEN -y"), "{recorded}");
        assert!(recorded.contains("spaces hot-reload org/sp app.py --local-file"), "{recorded}");
    }

    #[test]
    fn extended_cli_wrappers_build_expected_argv() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\nif [ \"$1 $2\" = \"auth token\" ]; then echo hf_secret; exit 0; fi\nprintf '%s\\n' \"$@\" >> \"{}\"\necho '[]'\n",
            log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let client = HfClient::new(hf);
        let _ = client.cache_ls(Some("/tmp/c"), Some("size>1GB"), Some("size"), Some(5), true);
        let _ = client.cache_prune(Some("/tmp/c"), true);
        let token = client.auth_token().unwrap();
        assert_eq!(token.trim(), "hf_secret");
        let _ = client.repos_duplicate("org/a", Some("org/b"), RepoType::Model, true, false, false, true);
        let _ = client.repos_move("org/a", "org/b", RepoType::Dataset);
        let _ = client.endpoint_update(
            "ep",
            Some("ns"),
            Some("org/m"),
            None,
            Some("cpu"),
            None,
            None,
            None,
            None,
            None,
            Some(1),
            Some(3),
            Some(60),
            Some("pendingRequests"),
            Some(0.5),
        );
        let _ = client.jobs_scheduled_inspect("job1,job2", Some("ns"));
        let _ = client.hf_sync(
            "./local",
            "hf://b/d",
            true,
            true,
            false,
            true,
            Some("/tmp/filters.txt"),
            &["*.json".to_string()],
            &["*.bin".to_string()],
            Some("/tmp/plan"),
            None,
            true,
            true,
            true,
        );
        let recorded = std::fs::read_to_string(&log).unwrap();
        for needle in [
            "cache\nls\n--cache-dir\n/tmp/c\n--filter\nsize>1GB\n--sort\nsize\n--limit\n5\n--revisions",
            "cache\nprune\n--cache-dir\n/tmp/c\n--dry-run",
            "repos\nduplicate\norg/a\norg/b\n--type\nmodel\n--private\n--exist-ok",
            "repos\nmove\norg/a\norg/b\n--type\ndataset",
            "endpoints\nupdate\nep\n--namespace\nns\n--repo\norg/m\n--accelerator\ncpu",
            "jobs\nscheduled\ninspect\njob1\njob2\n--namespace\nns",
            "sync\n./local\nhf://b/d\n--delete\n--ignore-times\n--dry-run\n--filter-from\n/tmp/filters.txt\n--include\n*.json\n--exclude\n*.bin\n--plan\n/tmp/plan\n--existing\n--ignore-existing\n--verbose",
        ] {
            assert!(recorded.contains(needle), "missing {needle:?} in {recorded}");
        }
    }
}
