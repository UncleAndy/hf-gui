//! Типизированные обёртки над командами `hf`.
//!
//! Все команды вызываются с `--json` (для списков/детальных запросов) или
//! с `--quiet` (для скачивания). Никакого shell=True.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::cli::models::{
    parse_cache_json, parse_search_json, CacheEntry, ModelInfo,
};
use crate::cli::runner::{
    capture, capture_cancellable, base_hf_cmd, RunnerError, SpawnedProcess,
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
            HfError::Spawn(e) => write!(f, "не удалось запустить hf: {}", e),
            HfError::Timeout(d) => write!(f, "hf не ответил за {:?}", d),
            HfError::Cancelled => write!(f, "отменено"),
            HfError::Exit(c) => write!(f, "hf завершился с кодом {}", c),
            HfError::BadOutput(s) => write!(f, "неожиданная ошибка hf: {}", s),
            HfError::Parse(s) => write!(f, "не удалось разобрать ответ hf: {}", s),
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
            RunnerError::ExitUnknown => HfError::BadOutput("неизвестный код возврата".into()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HfClient {
    hf_bin: PathBuf,
    cache_dir: Option<PathBuf>,
    /// Токен доступа к Hugging Face Hub. Передаётся в subprocess как `HF_TOKEN`.
    hf_token: Option<String>,
}

impl HfClient {
    pub fn new(hf_bin: PathBuf) -> Self {
        Self {
            hf_bin,
            cache_dir: None,
            hf_token: None,
        }
    }

    pub fn with_cache_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.cache_dir = dir;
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

    fn append_cache_dir(&self, cmd: &mut Command) {
        if let Some(dir) = &self.cache_dir {
            cmd.arg("--cache-dir").arg(dir);
        }
    }

    /// `hf --version`
    pub fn version(&self) -> Result<String, HfError> {
        let mut cmd = self.cmd();
        cmd.arg("--version");
        let out = capture(cmd, Duration::from_secs(10))?;
        let text = out.stdout.trim().to_string();
        if text.is_empty() {
            return Err(HfError::BadOutput("пустой ответ на --version".into()));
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

    /// `hf cache ls --json [--cache-dir DIR]`
    pub fn cache_list(&self) -> Result<Vec<CacheEntry>, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["cache", "ls", "--json"]);
        self.append_cache_dir(&mut cmd);
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::Exit(out.code));
        }
        parse_cache_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))
    }

    /// `hf models info <repo_id> --json`
    pub fn model_info(&self, repo_id: &str) -> Result<ModelInfo, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["models", "info", repo_id, "--json"]);
        let out = capture(cmd, Duration::from_secs(30))?;
        if out.code != 0 {
            return Err(HfError::Exit(out.code));
        }
        let mut items = parse_search_json(&out.stdout).map_err(|e| HfError::Parse(e.to_string()))?;
        items
            .pop()
            .map(|i| i)
            .ok_or_else(|| HfError::BadOutput("пустой ответ models info".into()))
    }

    /// `hf cache rm -y model/<id>` — подтверждение удаления уже показано
    /// в диалоге приложения, поэтому `-y` для пропуска интерактивного запроса.
    ///
    /// `repo_id` может приходить как `org/name` или уже в формате `model/org/name`
    /// (из `hf cache ls`, где id включает префикс типа репозитория) — нормализуем.
    pub fn cache_rm(&self, repo_id: &str) -> Result<(), HfError> {
        let bare = repo_id
            .strip_prefix("model/")
            .unwrap_or(repo_id);
        let target = format!("model/{}", bare);
        let mut cmd = self.cmd();
        cmd.args(["cache", "rm", "-y", &target]);
        self.append_cache_dir(&mut cmd);
        let out = capture(cmd, Duration::from_secs(60))?;
        if out.code != 0 {
            let msg = if out.stderr.trim().is_empty() {
                "hf cache rm завершился с ошибкой".to_string()
            } else {
                out.stderr.trim().lines().next().unwrap_or("").to_string()
            };
            return Err(HfError::BadOutput(msg));
        }
        // `hf cache rm` возвращает exit 0 даже когда ничего не удалено
        // («Nothing to delete.») — это не успех операции.
        let text = format!("{} {}", out.stdout, out.stderr);
        if text.contains("Nothing to delete") {
            return Err(HfError::BadOutput(
                "модель не найдена в кэше (Nothing to delete)".to_string(),
            ));
        }
        Ok(())
    }

    /// Запустить `hf download <id>` и стримить строки stderr.
    pub fn spawn_download(&self, repo_id: &str) -> Result<SpawnedProcess, HfError> {
        let mut cmd = self.cmd();
        cmd.args(["download", repo_id, "--quiet"]);
        self.append_cache_dir(&mut cmd);
        SpawnedProcess::new(cmd).map_err(HfError::from)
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
    fn cache_list_parses_array() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\necho '[{\"id\":\"model/a/b\",\"size\":123}]'\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }

        let client = HfClient::new(hf);
        let items = client.cache_list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "model/a/b");
    }

    #[test]
    fn cache_rm_passes_yes_flag_and_model_target() {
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
        client.cache_rm("test-org/test-model").unwrap();
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert_eq!(recorded.trim(), "cache rm -y model/test-org/test-model");
    }

    #[test]
    fn cache_rm_strips_model_prefix() {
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
        client.cache_rm("model/test-org/test-model").unwrap();
        let recorded = std::fs::read_to_string(&log).unwrap();
        assert_eq!(recorded.trim(), "cache rm -y model/test-org/test-model");
    }

    #[test]
    fn cache_rm_errors_on_nothing_to_delete() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(
            &hf,
            "#!/run/current-system/sw/bin/bash\necho 'Warning: Could not find in cache:'\necho '  - model/test-org/test-model'\necho 'Nothing to delete.'\n",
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
        let err = client.cache_rm("test-org/test-model").unwrap_err();
        assert!(err.to_string().contains("Nothing to delete"), "{err}");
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
}
