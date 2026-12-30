//! Менеджер загрузок: очередь, параллелизм, отмена, прогресс.

use crate::cli::hf::{DownloadOptions, HfClient};
use crate::cli::runner::SpawnedProcess;
use crate::log;
use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskStatus {
    Queued,
    Running,
    /// Недокачанная модель на диске: показана как пауза после запуска
    /// приложения; старт загрузки продолжает её.
    Paused,
    Completed,
    Failed(String),
    Cancelled,
}

impl TaskStatus {
    pub fn is_finished(&self) -> bool {
        matches!(self, TaskStatus::Completed | TaskStatus::Failed(_) | TaskStatus::Cancelled)
    }
}

#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub id: String,
    pub repo_id: String,
    /// Relative subdirectory inside the storage root ("" = root).
    pub dest_subdir: String,
    /// Exact target directory captured when the task was enqueued.
    pub target_dir: PathBuf,
    /// File filters/revision/flags passed to `hf download`.
    pub options: DownloadOptions,
    pub status: TaskStatus,
    pub progress_line: Option<String>,
    pub progress_pct: Option<f64>,
    pub error: Option<String>,
    pub started_at: Option<SystemTime>,
    pub finished_at: Option<SystemTime>,
}

impl DownloadTask {
    fn new(id: String, repo_id: String, dest_subdir: String, target_dir: PathBuf) -> Self {
        Self {
            id,
            repo_id,
            dest_subdir,
            target_dir,
            options: DownloadOptions::default(),
            status: TaskStatus::Queued,
            progress_line: None,
            progress_pct: None,
            error: None,
            started_at: None,
            finished_at: None,
        }
    }
}

/// Paused (incomplete) model discovered by scanning local storage.
#[derive(Debug, Clone, PartialEq)]
pub struct PausedTask {
    pub repo_id: String,
    pub progress_pct: Option<f64>,
    pub dest_subdir: String,
    pub target_dir: PathBuf,
}

/// События, выдаваемые менеджером на UI.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ManagerEvent {
    /// Задача запущена.
    Started(String),
    /// Новая строка stderr (прогресс).
    Progress(String, String),
    /// Задача завершилась (состояние + опциональная ошибка).
    Finished(String, TaskStatus),
    /// Задача завершилась с ошибкой авторизации (требуется токен).
    /// (id задачи, repo_id, detail — последние непустые строки stderr).
    AuthRequired(String, String, String),
}

/// Detect the `hf` error shown when a file exceeds the regular HTTP download
/// limit (50 GB) and Xet is required/disabled. In that case the download must
/// be retried with Xet enabled (`HF_HUB_DISABLE_XET=0`).
pub fn looks_xet_required(stderr: &str) -> bool {
    let text = stderr.to_ascii_lowercase();
    text.contains("too large to be downloaded using the regular download method")
        || text.contains("xet-powered downloads")
        || text.contains("to use optimized download using xet storage")
        || (text.contains("hf_xet")
            && (text.contains("too large") || text.contains("large file")))
        || (text.contains("xet") && text.contains("too large"))
}

/// Грубое определение «требуется токен/доступ к репозиторию» по stderr `hf`.
pub fn looks_auth_required(stderr: &str) -> bool {
    let text = stderr.to_ascii_lowercase();
    let patterns = [
        "access denied",
        "requires approval",
        "unauthorized",
        "forbidden",
        "401",
        "403",
        "invalid token",
        "invalid access token",
        "missing token",
        // Реальные сообщения `hf` (CLI 1.16):
        //   "Model 'org/repo' not found. If the repo is private, make sure
        //    you are authenticated and your token has the required permissions."
        //   "Not logged in. Run 'hf auth login' first."
        "if the repo is private",
        "make sure you are authenticated",
        "token has the required permissions",
        "hf auth login",
        "not logged in",
    ];
    patterns.iter().any(|p| text.contains(p))
}

struct RunningTask {
    task: DownloadTask,
    child: SpawnedProcess,
    /// Последние строки stderr (для диагностики ошибки), до ~10 штук.
    stderr_lines: Vec<String>,
}

/// Очередь загрузок. Объект живет в главном потоке, spawn — в подпроцессе.
pub struct DownloadManager {
    client: HfClient,
    history: Vec<DownloadTask>,
    queued: VecDeque<DownloadTask>,
    running: Vec<RunningTask>,
    /// Недокачанные модели (найдены сканом каталога) — «пауза».
    paused: Vec<DownloadTask>,
    max_concurrent: usize,
    /// Файл сохранения истории загрузок (если задан).
    history_file: Option<PathBuf>,
}

fn new_id(repo_id: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{}-{}", repo_id, now)
}

impl DownloadManager {
    pub fn new(client: HfClient, max_concurrent: u32) -> Self {
        Self {
            client,
            history: Vec::new(),
            queued: VecDeque::new(),
            running: Vec::new(),
            paused: Vec::new(),
            max_concurrent: max_concurrent.max(1) as usize,
            history_file: None,
        }
    }

    /// Подключить файл истории: загрузить прошлые записи и сохранять изменения.
    pub fn attach_history_file(&mut self, path: PathBuf) {
        self.load_history(&path);
        self.history_file = Some(path);
    }

    fn load_history(&mut self, path: &Path) {
        let Ok(data) = fs::read_to_string(path) else {
            return;
        };
        let Ok(saved) = serde_json::from_str::<Vec<SavedTask>>(&data) else {
            return;
        };
        for s in saved {
            let status = match s.status.as_str() {
                "completed" => TaskStatus::Completed,
                "cancelled" => TaskStatus::Cancelled,
                "failed" => {
                    TaskStatus::Failed(s.error.clone().unwrap_or_else(|| "error".into()))
                }
                // Прерванные (queued/running) и paused не показываем как ошибку:
                // недокачанные модели подхватываются сканом каталога в «паузу».
                _ => continue,
            };
            let target_dir = s
                .target_dir
                .as_deref()
                .map(PathBuf::from)
                .or_else(|| storage::model_path(&self.client.storage_root(), &s.repo_id, &s.dest_subdir).ok())
                .unwrap_or_default();
            let mut task = DownloadTask::new(s.id, s.repo_id, s.dest_subdir, target_dir);
            task.status = status;
            task.error = s.error;
            task.started_at = s.started_at.map(|t| UNIX_EPOCH + Duration::from_secs(t));
            task.finished_at = s.finished_at.map(|t| UNIX_EPOCH + Duration::from_secs(t));
            self.history.push(task);
        }
    }

    fn persist_history(&self) {
        let Some(path) = &self.history_file else {
            return;
        };
        let saved: Vec<SavedTask> = self
            .history
            .iter()
            .filter(|t| t.status.is_finished())
            .map(SavedTask::from_task)
            .collect();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&saved) {
            let _ = fs::write(path, json);
        }
    }

    /// Изменить максимум параллельных загрузок (1–3).
    pub fn set_max_concurrent(&mut self, n: u32) {
        self.max_concurrent = n.clamp(1, 3) as usize;
    }

    /// Enqueue a model download at the storage root (convenience wrapper).
    #[allow(dead_code)]
    pub fn add(&mut self, repo_id: String) -> String {
        match self.add_with_dest(repo_id, String::new()) {
            Ok(id) => id,
            Err(e) => {
                log::op("DOWNLOAD", &format!("failed to add task: {e}"));
                String::new()
            }
        }
    }

    /// Enqueue a download into a chosen relative subdirectory.
    #[allow(dead_code)]
    pub fn add_with_dest(&mut self, repo_id: String, dest_subdir: String) -> Result<String, String> {
        self.add_with_dest_opts(repo_id, dest_subdir, DownloadOptions::default())
    }

    /// Enqueue a download into a subdirectory with file filters/options.
    pub fn add_with_dest_opts(
        &mut self,
        repo_id: String,
        dest_subdir: String,
        options: DownloadOptions,
    ) -> Result<String, String> {
        let subdir = storage::normalize_subdir(&dest_subdir)?;
        let target = storage::model_path(&self.client.storage_root(), &repo_id, &subdir)?;
        storage::check_target_collision(&target, &repo_id)?;
        self.enqueue_task_opts(repo_id, subdir, target, options)
    }

    /// Enqueue into an explicit existing directory (used to resume legacy models).
    #[allow(dead_code)]
    pub fn add_at_path(
        &mut self,
        repo_id: String,
        dest_subdir: String,
        target_dir: PathBuf,
    ) -> Result<String, String> {
        self.add_at_path_opts(repo_id, dest_subdir, target_dir, DownloadOptions::default())
    }

    pub fn add_at_path_opts(
        &mut self,
        repo_id: String,
        dest_subdir: String,
        target_dir: PathBuf,
        options: DownloadOptions,
    ) -> Result<String, String> {
        let subdir = storage::normalize_subdir(&dest_subdir).unwrap_or_default();
        self.enqueue_task_opts(repo_id, subdir, target_dir, options)
    }

    fn enqueue_task(
        &mut self,
        repo_id: String,
        dest_subdir: String,
        target_dir: PathBuf,
    ) -> Result<String, String> {
        self.enqueue_task_opts(repo_id, dest_subdir, target_dir, DownloadOptions::default())
    }

    fn enqueue_task_opts(
        &mut self,
        repo_id: String,
        dest_subdir: String,
        target_dir: PathBuf,
        options: DownloadOptions,
    ) -> Result<String, String> {
        if self.has_active(&repo_id) {
            return Err(format!("download {repo_id} is already running or queued"));
        }
        // A new download supersedes a paused row for the same repo.
        self.paused.retain(|t| t.repo_id != repo_id);
        let id = new_id(&repo_id);
        log::op(
            "DOWNLOAD",
            &format!(
                "task added: {repo_id} -> {} (files: {}, id={id})",
                target_dir.display(),
                options.include.len()
            ),
        );
        let mut task = DownloadTask::new(id.clone(), repo_id, dest_subdir, target_dir);
        task.options = options;
        self.queued.push_back(task);
        self.persist_history();
        Ok(id)
    }

    /// Задачи-«паузы» (недокачанные модели, найденные на диске).
    pub fn paused_tasks(&self) -> &[DownloadTask] {
        &self.paused
    }

    pub fn paused_len(&self) -> usize {
        self.paused.len()
    }

    /// Репозиторий уже в очереди или качается?
    pub fn has_active(&self, repo_id: &str) -> bool {
        self.running.iter().any(|r| r.task.repo_id == repo_id)
            || self.queued.iter().any(|t| t.repo_id == repo_id)
    }

    /// Replace paused tasks with a fresh scan result.
    /// Active repos (queued/running) are skipped.
    pub fn set_paused(&mut self, items: Vec<PausedTask>) {
        self.paused.clear();
        for item in items {
            if self.has_active(&item.repo_id) {
                continue;
            }
            let mut task = DownloadTask::new(
                format!("paused:{}", item.repo_id),
                item.repo_id,
                item.dest_subdir,
                item.target_dir,
            );
            task.status = TaskStatus::Paused;
            task.progress_pct = item.progress_pct;
            self.paused.push(task);
        }
    }

    /// Resume a paused incomplete model using its stored subdirectory/path.
    pub fn resume_paused(&mut self, task_id: &str) -> bool {
        if let Some(pos) = self.paused.iter().position(|t| t.id == task_id) {
            let t = self.paused.remove(pos);
            log::op("DOWNLOAD", &format!("resuming: {}", t.repo_id));
            match self.enqueue_task(
                t.repo_id.clone(),
                t.dest_subdir.clone(),
                t.target_dir.clone(),
            ) {
                Ok(_) => return true,
                Err(e) => {
                    log::op("DOWNLOAD", &format!("resume error: {e}"));
                    self.paused.insert(pos, t);
                    return false;
                }
            }
        }
        false
    }

    pub fn history(&self) -> &[DownloadTask] {
        &self.history
    }

    pub fn queued_tasks(&self) -> &VecDeque<DownloadTask> {
        &self.queued
    }

    pub fn running_tasks(&self) -> impl Iterator<Item = &DownloadTask> {
        self.running.iter().map(|r| &r.task)
    }

    pub fn running_len(&self) -> usize {
        self.running.len()
    }

    pub fn queued_len(&self) -> usize {
        self.queued.len()
    }

    #[allow(dead_code)]
    pub fn max_concurrent(&self) -> usize {
        self.max_concurrent
    }

    /// Найти задачу по id в любом списке (running/queued/paused/history).
    pub fn find_task(&self, task_id: &str) -> Option<&DownloadTask> {
        self.running
            .iter()
            .map(|r| &r.task)
            .find(|t| t.id == task_id)
            .or_else(|| self.queued.iter().find(|t| t.id == task_id))
            .or_else(|| self.paused.iter().find(|t| t.id == task_id))
            .or_else(|| self.history.iter().find(|t| t.id == task_id))
    }

    /// Приостановить задачу: из очереди — просто в «паузу»; активную — убить
    /// процесс hf (файлы `.incomplete` остаются на диске для докачки).
    pub fn pause(&mut self, task_id: &str) -> bool {
        if let Some(pos) = self.queued.iter().position(|t| t.id == task_id) {
            let mut task = self.queued.remove(pos).unwrap();
            task.status = TaskStatus::Paused;
            log::op("DOWNLOAD", &format!("pause (queued): {}", task.repo_id));
            self.paused.push(task);
            return true;
        }
        if let Some(pos) = self.running.iter().position(|r| r.task.id == task_id) {
            let mut rt = self.running.remove(pos);
            rt.child.kill();
            rt.task.status = TaskStatus::Paused;
            log::op("DOWNLOAD", &format!("pause (download): {}", rt.task.repo_id));
            self.paused.push(rt.task);
            return true;
        }
        false
    }

    /// Убрать конкретную задачу из списка загрузок (любой статус).
    pub fn remove_task(&mut self, task_id: &str) -> bool {
        let mut removed = false;
        let before = self.history.len();
        self.history.retain(|t| t.id != task_id);
        removed |= self.history.len() != before;
        let before = self.paused.len();
        self.paused.retain(|t| t.id != task_id);
        removed |= self.paused.len() != before;
        let before = self.queued.len();
        self.queued.retain(|t| t.id != task_id);
        removed |= self.queued.len() != before;
        let mut killed = false;
        self.running.retain_mut(|r| {
            if r.task.id == task_id {
                r.child.kill();
                killed = true;
                false
            } else {
                true
            }
        });
        removed |= killed;
        if removed {
            self.persist_history();
        }
        removed
    }

    /// Убрать все записи о репозитории из списка загрузок (любой статус).
    pub fn remove_repo_tasks(&mut self, repo_id: &str) -> bool {
        let mut removed = false;
        let before = self.history.len();
        self.history.retain(|t| t.repo_id != repo_id);
        removed |= self.history.len() != before;
        let before = self.paused.len();
        self.paused.retain(|t| t.repo_id != repo_id);
        removed |= self.paused.len() != before;
        let before = self.queued.len();
        self.queued.retain(|t| t.repo_id != repo_id);
        removed |= self.queued.len() != before;
        let mut killed = false;
        self.running.retain_mut(|r| {
            if r.task.repo_id == repo_id {
                r.child.kill();
                killed = true;
                false
            } else {
                true
            }
        });
        removed |= killed;
        if removed {
            self.persist_history();
        }
        removed
    }

    /// Отменить задачу. Возвращает true, если задача была найдена и отменена.
    #[allow(dead_code)]
    pub fn cancel(&mut self, task_id: &str) -> bool {
        // пауза — снять с паузы (убрать строку)
        if let Some(pos) = self.paused.iter().position(|t| t.id == task_id) {
            let mut task = self.paused.remove(pos);
            task.status = TaskStatus::Cancelled;
            task.finished_at = Some(SystemTime::now());
            log::op("DOWNLOAD", &format!("resumed: {task_id}"));
            self.history.push(task);
            self.persist_history();
            return true;
        }
        // пришла быть отменена из очереди
        if let Some(pos) = self.queued.iter().position(|t| t.id == task_id) {
            let mut task = self.queued.remove(pos).unwrap();
            task.status = TaskStatus::Cancelled;
            task.finished_at = Some(SystemTime::now());
            log::op("DOWNLOAD", &format!("task cancelled (queued): {task_id}"));
            self.history.push(task);
            self.persist_history();
            return true;
        }
        // пришла быть отменена из running
        if let Some(pos) = self.running.iter().position(|r| r.task.id == task_id) {
            let mut rt = self.running.remove(pos);
            rt.child.kill();
            rt.task.status = TaskStatus::Cancelled;
            rt.task.finished_at = Some(SystemTime::now());
            log::op("DOWNLOAD", &format!("task cancelled (running): {task_id}"));
            self.history.push(rt.task);
            self.persist_history();
            return true;
        }
        false
    }

    /// Сменить каталог кэша для этого менеджера.
    pub fn set_cache_dir(&mut self, dir: Option<std::path::PathBuf>) {
        log::op("CONFIG", &format!("manager cache directory: {:?}", dir));
        self.client = self.client.clone().with_storage_dir(dir);
    }

    /// Сменить токен авторизации для этого менеджера.
    pub fn set_token(&mut self, token: Option<String>) {
        log::op("CONFIG", &format!("manager token: {}", if token.is_some() { "set" } else { "cleared" }));
        self.client = self.client.clone().with_hf_token(token);
    }

    /// Очистить завершённые задачи из истории.
    pub fn clear_finished(&mut self) {
        self.history.retain(|t| !t.status.is_finished());
        self.persist_history();
    }

    /// Обновить: прочитать stderr, обновить завершённые, стартовать новые.
    pub fn poll(&mut self, events: Option<&mpsc::Sender<ManagerEvent>>) {
        // 1. stderr сводок
        for rt in self.running.iter_mut() {
            while let Ok(raw_line) = rt.child.stderr_rx.try_recv() {
                let line = clean_progress_line(&raw_line);
                if line.is_empty() {
                    continue;
                }
                if let Some(pct) = parse_tqdm_line(&line) {
                    rt.task.progress_pct = Some(pct);
                }
                rt.task.progress_line = Some(line.clone());
                rt.stderr_lines.push(line.clone());
                if rt.stderr_lines.len() > 10 {
                    rt.stderr_lines.remove(0);
                }
                if let Some(e) = events { let _ = e.send(ManagerEvent::Progress(rt.task.id.clone(), line)); }
            }
        }

        // 2. завершенные — переносим в историю
        let mut i = 0;
        while i < self.running.len() {
            let (code, _stdout) = match self.running[i].child.try_wait() {
                Some(x) => x,
                None => {
                    i += 1;
                    continue;
                }
            };
            let mut rt = self.running.remove(i);
            rt.task.finished_at = Some(SystemTime::now());
            // Вычитать остаток stderr (процесс мёртв — канал замкнётся).
            // Для успешных задач stderr не нужен — пропускаем ожидание.
            let mut stderr_lines = rt.stderr_lines;
            if code != 0 {
                let drain_deadline = SystemTime::now() + std::time::Duration::from_millis(100);
                loop {
                    match rt.child.stderr_rx.try_recv() {
                        Ok(line) => stderr_lines.push(line),
                        Err(std::sync::mpsc::TryRecvError::Empty) => {
                            if SystemTime::now() >= drain_deadline { break; }
                            std::thread::sleep(std::time::Duration::from_millis(2));
                        }
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    }
                }
            }
            let stderr_text = stderr_lines.join("\n");
            let detail = stderr_lines
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .rev()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n");
            if code != 0
                && !rt.task.options.use_xet
                && looks_xet_required(&stderr_text)
            {
                log::op(
                    "DOWNLOAD",
                    &format!(
                        "file too large for HTTP, retrying with Xet enabled: {}",
                        rt.task.repo_id
                    ),
                );
                rt.task.options.use_xet = true;
                rt.task.status = TaskStatus::Queued;
                rt.task.error = None;
                rt.task.finished_at = None;
                rt.task.started_at = None;
                rt.task.progress_pct = None;
                rt.task.progress_line = None;
                if let Some(e) = events {
                    let _ = e.send(ManagerEvent::Progress(
                        rt.task.id.clone(),
                        "File requires Xet; retrying with Xet enabled...".into(),
                    ));
                }
                self.queued.push_front(rt.task);
                continue;
            }
            rt.task.status = if code == 0 {
                TaskStatus::Completed
            } else if looks_auth_required(&stderr_text) {
                let detail = if detail.is_empty() {
                    format!("hf error (code {})", code)
                } else {
                    detail
                };
                rt.task.error = Some(detail.clone());
                TaskStatus::Failed(detail.clone())
            } else {
                let d = if detail.is_empty() {
                    format!("code {}", code)
                } else {
                    detail
                };
                rt.task.error = Some(d.clone());
                TaskStatus::Failed(d)
            };
            finalize_target_meta(&rt.task.target_dir);
            if let Some(e) = events {
                let _ = e.send(ManagerEvent::Finished(rt.task.id.clone(), rt.task.status.clone()));
                if code != 0 && looks_auth_required(&stderr_text) {
                    let _ = e.send(ManagerEvent::AuthRequired(
                        rt.task.id.clone(),
                        rt.task.repo_id.clone(),
                        rt.task.error.clone().unwrap_or_else(|| "authorization error".into()),
                    ));
                }
            }
            match &rt.task.status {
                TaskStatus::Completed => {
                    log::op("DOWNLOAD", &format!("completed: {}", rt.task.repo_id));
                }
                TaskStatus::Failed(err) => {
                    log::op("DOWNLOAD", &format!("error: {} — {}", rt.task.repo_id, err));
                }
                TaskStatus::Cancelled => {
                    log::op("DOWNLOAD", &format!("cancelled: {}", rt.task.repo_id));
                }
                _ => {}
            }
            self.history.push(rt.task);
            self.persist_history();
            // НЕ увеличиваем i — после remove следующий элемент сдвинулся влево
        }

        // 3. start queued tasks after preparing their target directory/sidecar
        while self.running.len() < self.max_concurrent {
            let Some(mut task) = self.queued.pop_front() else { break };
            if let Err(e) = prepare_target_start(&task) {
                task.status = TaskStatus::Failed(e.clone());
                task.error = Some(e.clone());
                task.finished_at = Some(SystemTime::now());
                if let Some(ev) = events {
                    let _ = ev.send(ManagerEvent::Finished(task.id.clone(), task.status.clone()));
                }
                log::op("DOWNLOAD", &format!("directory preparation error: {} — {e}", task.repo_id));
                self.history.push(task);
                continue;
            }
            match self
                .client
                .spawn_download_with_options(&task.repo_id, &task.target_dir, &task.options)
            {
                Ok(child) => {
                    task.status = TaskStatus::Running;
                    task.started_at = Some(SystemTime::now());
                    let id = task.id.clone();
                    if let Some(e) = events { let _ = e.send(ManagerEvent::Started(id)); }
                    log::op("DOWNLOAD", &format!("started: {} -> {}", task.repo_id, task.target_dir.display()));
                    self.running.push(RunningTask { task, child, stderr_lines: Vec::new() });
                }
                Err(e) => {
                    task.status = TaskStatus::Failed(e.to_string());
                    task.error = Some(e.to_string());
                    task.finished_at = Some(SystemTime::now());
                    finalize_target_meta(&task.target_dir);
                    if let Some(ev) = events { let _ = ev.send(ManagerEvent::Finished(task.id.clone(), task.status.clone())); }
                    log::op("DOWNLOAD", &format!("start error: {} — {}", task.repo_id, e));
                    self.history.push(task);
                }
            }
        }
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Create the target directory and write/update the delivery sidecar before
/// starting `hf download`.
fn prepare_target_start(task: &DownloadTask) -> Result<(), String> {
    std::fs::create_dir_all(&task.target_dir).map_err(|e| {
        format!("failed to create directory {}: {e}", task.target_dir.display())
    })?;
    let mut meta = storage::read_meta(&task.target_dir).unwrap_or_else(|| {
        storage::RepoMeta::new(&task.repo_id, storage::DEFAULT_REPO_TYPE, &task.dest_subdir)
    });
    meta.schema = storage::META_SCHEMA;
    meta.repo_id = task.repo_id.clone();
    let repo_type = task.options.repo_type.trim();
    meta.repo_type = if repo_type.is_empty() {
        storage::DEFAULT_REPO_TYPE.to_string()
    } else {
        repo_type.to_string()
    };
    meta.dest_subdir = task.dest_subdir.clone();
    meta.started_at = Some(meta.started_at.unwrap_or_else(now_unix_secs));
    meta.completed_at = None;
    storage::write_meta(&task.target_dir, &meta).map_err(|e| {
        format!("failed to write metadata {}: {e}", task.target_dir.display())
    })
}

fn finalize_target_meta(target_dir: &Path) {
    let mut meta = storage::read_meta(target_dir).unwrap_or_else(|| {
        storage::RepoMeta::new("", storage::DEFAULT_REPO_TYPE, "")
    });
    meta.schema = storage::META_SCHEMA;
    meta.completed_at = Some(now_unix_secs());
    if let Err(e) = storage::write_meta(target_dir, &meta) {
        log::op("DOWNLOAD", &format!("failed to update metadata {}: {e}", target_dir.display()));
    }
}

/// Очистить строку прогресса tqdm: оставить последнее обновление
/// (до `\r`), убрать ANSI escape-последовательности, обрезать пробелы.
pub fn clean_progress_line(line: &str) -> String {
    // tqdm пишет несколько обновлений в одной строке через \r — берём последнее
    // непустое после очистки.
    for seg in line.rsplit('\r') {
        let cleaned = strip_ansi(seg);
        let cleaned = cleaned.trim();
        if !cleaned.is_empty() {
            return cleaned.to_string();
        }
    }
    String::new()
}

/// Убрать ANSI CSI-последовательности (ESC [ ... финальный байт @..~).
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&n) = chars.peek() {
                    chars.next();
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
            continue;
        }
        if c == '\r' {
            continue;
        }
        out.push(c);
    }
    out
}

/// Сохраняемая запись истории загрузок (JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedTask {
    id: String,
    repo_id: String,
    status: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    started_at: Option<u64>,
    #[serde(default)]
    finished_at: Option<u64>,
    #[serde(default)]
    dest_subdir: String,
    #[serde(default)]
    target_dir: Option<String>,
}

impl SavedTask {
    fn from_task(t: &DownloadTask) -> Self {
        let status = match &t.status {
            TaskStatus::Completed => "completed",
            TaskStatus::Failed(_) => "failed",
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Queued => "queued",
            TaskStatus::Running => "running",
            TaskStatus::Paused => "paused",
        };
        let to_secs = |s: Option<SystemTime>| -> Option<u64> {
            s.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs())
        };
        Self {
            id: t.id.clone(),
            repo_id: t.repo_id.clone(),
            status: status.to_string(),
            error: t.error.clone(),
            started_at: to_secs(t.started_at),
            finished_at: to_secs(t.finished_at),
            dest_subdir: t.dest_subdir.clone(),
            target_dir: Some(t.target_dir.to_string_lossy().to_string()),
        }
    }
}

/// Извлечь процент из tqdm-подобной строки ("... 42% ...").
pub fn parse_tqdm_line(line: &str) -> Option<f64> {
    let start = line.find('%')?;
    let before = line[..start].trim_end();
    let bytes = before.as_bytes();
    let mut i = bytes.len();
    while i > 0 && (bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b'.') {
        i -= 1;
    }
    let num_str = before[i..].trim();
    if num_str.is_empty() {
        return None;
    }
    if num_str.matches('.').count() > 1 {
        return None;
    }
    num_str.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn make_fake_hf(tmp: &tempfile::TempDir, script: &str) -> PathBuf {
        let hf = tmp.path().join("fake-hf");
        fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            fs::set_permissions(&hf, p).unwrap();
        }
        hf
    }

    fn make_client(tmp: &tempfile::TempDir, script: &str) -> HfClient {
        let hf = make_fake_hf(tmp, script);
        HfClient::new(hf).with_storage_dir(Some(tmp.path().join("models")))
    }

    #[test]
    fn parses_tqdm_percentages() {
        assert_eq!(parse_tqdm_line("downloading model... 42.5%|#####     "), Some(42.5));
        assert_eq!(parse_tqdm_line("100%|##########"), Some(100.0));
        assert_eq!(parse_tqdm_line("no percent here"), None);
        assert_eq!(parse_tqdm_line("0%|"), Some(0.0));
    }

    #[test]
    fn cleans_ansi_and_cr_from_tqdm_lines() {
        // Реальная строка tqdm/hf 1.16 из stderr.
        let raw = "\rDownloading (incomplete total...):  10%|██        | 13.7k/27.2M [00:01<00:20, 3.61kB/s]\u{1b}[A";
        let clean = clean_progress_line(raw);
        assert!(!clean.contains('\r') && !clean.contains('\u{1b}'), "{clean:?}");
        assert_eq!(parse_tqdm_line(&clean), Some(10.0));
        assert!(clean.contains("Downloading"), "{clean:?}");

        // Несколько обновлений в одной строке (через \r) — берём последнее.
        let multi = "\rFetching 10 files:  70%|███████   | 7/10 [00:01<00:00]\u{1b}[A\rFetching 10 files: 100%|██████████| 10/10 [00:01<00:00]";
        let clean = clean_progress_line(multi);
        assert_eq!(parse_tqdm_line(&clean), Some(100.0));
        assert!(clean.starts_with("Fetching 10 files: 100%"), "{clean:?}");
    }

    #[test]
    fn history_is_persisted_and_restored() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.json");
        let script = "#!/run/current-system/sw/bin/bash\necho 'progress 50%' >&2\nsleep 0.1\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        mgr.attach_history_file(path.clone());
        let id = mgr.add("org/model".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(None);
            let hist = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && t.status == TaskStatus::Completed) { break; }
            if Instant::now() > deadline { panic!("task not finished in time"); }
            std::thread::sleep(Duration::from_millis(50));
        }
        let client2 = make_client(&tmp, "#!/run/current-system/sw/bin/bash\n");
        let mut mgr2 = DownloadManager::new(client2, 1);
        mgr2.attach_history_file(path.clone());
        let hist = mgr2.history().to_vec();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].repo_id, "org/model");
        assert_eq!(hist[0].status, TaskStatus::Completed);
    }

    #[test]
    fn instant_exit_0_task_completes() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\necho 'chunking' >&2\nsleep 0.1\necho done\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, rx) = mpsc::channel();
        let id = mgr.add("a/b".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            std::thread::sleep(Duration::from_millis(50));
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && t.status == TaskStatus::Completed) { break; }
            if Instant::now() > deadline { panic!("task not completed in time"); }
        }
        let _ = rx;
    }

    #[test]
    fn exit_nonzero_task_fails() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\nexit 3\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, rx) = mpsc::channel();
        let id = mgr.add("x/y".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            std::thread::sleep(Duration::from_millis(50));
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && matches!(t.status, TaskStatus::Failed(_))) { break; }
            if Instant::now() > deadline { panic!("task not failed in time"); }
        }
        let _ = rx;
    }

    #[test]
    fn cancel_running_task_marks_cancelled() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\nsleep 30\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, _rx) = mpsc::channel();
        let id = mgr.add("slow/one".to_string());
        mgr.poll(Some(&tx));
        assert_eq!(mgr.running_len(), 1);
        assert!(mgr.cancel(&id));
        assert_eq!(mgr.running_len(), 0);
        let hist: Vec<_> = mgr.history().to_vec();
        let task = hist.iter().find(|t| t.id == id).unwrap();
        assert_eq!(task.status, TaskStatus::Cancelled);
    }

    #[test]
    fn one_slot_runs_sequential_tasks() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\nsleep 0.2\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, _rx) = mpsc::channel();
        let id1 = mgr.add("a/b".to_string());
        let id2 = mgr.add("c/d".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            std::thread::sleep(Duration::from_millis(50));
            let hist: Vec<_> = mgr.history().to_vec();
            let done: Vec<_> = hist.into_iter().filter(|t| t.status == TaskStatus::Completed).collect();
            if done.len() >= 2 { break; }
            if Instant::now() > deadline { panic!("tasks not completed in time"); }
        }
        let hist: Vec<_> = mgr.history().to_vec();
        assert!(hist.iter().any(|t| t.id == id1));
        assert!(hist.iter().any(|t| t.id == id2));
    }

    #[test]
    fn clear_finished_empties_history_of_finished_tasks() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\nexit 0\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, _rx) = mpsc::channel();
        let id = mgr.add("a/b".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            std::thread::sleep(Duration::from_millis(50));
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && t.status == TaskStatus::Completed) { break; }
            if Instant::now() > deadline { panic!("not completed"); }
        }
        mgr.clear_finished();
        assert!(mgr.history().is_empty());
    }

    #[test]
    fn looks_xet_required_matches_real_and_descriptive_errors() {
        assert!(looks_xet_required(
            "ValueError: The file is too large to be downloaded using the regular download method.  Install `hf_xet` with `pip install hf_xet` for xet-powered downloads."
        ));
        assert!(looks_xet_required(
            "To use optimized download using Xet storage, you need to install the hf_xet package."
        ));
        assert!(looks_xet_required("This file is too large for regular download; use hf_xet"));
        assert!(!looks_xet_required("downloading model... 42.5%"));
        assert!(!looks_xet_required("Access Denied: User has no access to this repository"));
        assert!(!looks_xet_required(""));
    }

    #[test]
    fn xet_required_error_auto_retries_with_xet_enabled() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\nif [ \"$HF_HUB_DISABLE_XET\" = \"1\" ]; then\n  echo 'ValueError: The file is too large to be downloaded using the regular download method.  Install hf_xet with pip install hf_xet for xet-powered downloads.' >&2\n  exit 1\nfi\necho 'xet download ok' >&2\nexit 0\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let id = mgr.add("huge/model".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(None);
            let hist = mgr.history().to_vec();
            if let Some(t) = hist.iter().find(|t| t.id == id) {
                assert_eq!(t.status, TaskStatus::Completed, "unexpected status");
                assert!(t.options.use_xet);
                assert!(hist.iter().filter(|t| t.id == id).count() == 1);
                break;
            }
            if Instant::now() > deadline {
                panic!("xet fallback did not complete in time");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn looks_auth_required_matches_gate_errors() {
        assert!(looks_auth_required("Access Denied: User has no access to this repository"));
        assert!(looks_auth_required("401 Client Error: Unauthorized"));
        assert!(looks_auth_required("invalid token provided"));
        assert!(looks_auth_required("requires approval for gated repo"));
        assert!(!looks_auth_required("downloading model... 42.5%"));
        assert!(!looks_auth_required(""));
    }

    #[test]
    fn looks_auth_required_matches_real_hf_cli_messages() {
        // Реальный вывод hf 1.16 при закрытом/приватном репозитории без токена.
        assert!(looks_auth_required(
            "Hint: A new version of huggingface_hub (2.8.0) is available! You are using version 1.16.0.\nError: Model 'org/priv' not found. If the repo is private, make sure you are authenticated and your token has the required permissions.\n"
        ));
        assert!(looks_auth_required("Error: Access denied. This repository requires approval."));
        assert!(looks_auth_required("Error: Not logged in. Run 'hf auth login' first."));
        // Предупреждение о лимитах без ошибки попадает в stderr успешной загрузки —
        // одно оно не должно считаться требованием авторизации.
        assert!(!looks_auth_required(
            "Warning: You are sending unauthenticated requests to the HF Hub. Please set a HF_TOKEN to enable higher rate limits and faster downloads.\n"
        ));
    }

    #[test]
    fn auth_failure_emits_auth_required_event() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\necho 'Access Denied: User has no access to this repository' >&2\nexit 1\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, rx) = mpsc::channel();
        let id = mgr.add("gated/one".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen_auth = false;
        loop {
            mgr.poll(Some(&tx));
            while let Ok(ev) = rx.try_recv() {
                if let ManagerEvent::AuthRequired(task_id, repo_id, _detail) = ev {
                    assert_eq!(task_id, id);
                    assert_eq!(repo_id, "gated/one");
                    seen_auth = true;
                }
            }
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && matches!(t.status, TaskStatus::Failed(_))) { break; }
            if Instant::now() > deadline { panic!("task not failed in time"); }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(seen_auth, "waiting for AuthRequired event");
        let hist: Vec<_> = mgr.history().to_vec();
        let task = hist.iter().find(|t| t.id == id).unwrap();
        assert!(matches!(task.status, TaskStatus::Failed(_)));
    }

    #[test]
    fn paused_tasks_set_and_resume() {
        let tmp = tempfile::tempdir().unwrap();
        let client = make_client(&tmp, "#!/run/current-system/sw/bin/bash\nexit 0\n");
        let mut mgr = DownloadManager::new(client, 1);
        mgr.set_paused(vec![
            PausedTask {
                repo_id: "org/part".to_string(),
                progress_pct: Some(37.5),
                dest_subdir: "LLM".to_string(),
                target_dir: PathBuf::from("/tmp/models/LLM/part.org"),
            },
            PausedTask {
                repo_id: "org/no-pct".to_string(),
                progress_pct: None,
                dest_subdir: String::new(),
                target_dir: PathBuf::from("/tmp/models/no-pct.org"),
            },
        ]);
        assert_eq!(mgr.paused_len(), 2);
        let t = mgr.paused_tasks().iter().find(|t| t.repo_id == "org/part").unwrap();
        assert_eq!(t.status, TaskStatus::Paused);
        assert_eq!(t.progress_pct, Some(37.5));

        // Старт загрузки: пауза снимается, задача уходит в очередь.
        let id = t.id.clone();
        assert!(mgr.resume_paused(&id));
        assert_eq!(mgr.paused_len(), 1);
        assert_eq!(mgr.queued_len(), 1);
        assert!(mgr.has_active("org/part"));

        // add() по тому же repo вытесняет паузу.
        mgr.set_paused(vec![PausedTask {
            repo_id: "org/dup".to_string(),
            progress_pct: Some(10.0),
            dest_subdir: String::new(),
            target_dir: PathBuf::from("/tmp/models/dup.org"),
        }]);
        mgr.add("org/dup".to_string());
        assert_eq!(mgr.paused_len(), 0);
    }

    #[test]
    fn pause_running_task_moves_to_paused_and_resume_queues() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\necho 'Downloading 1%' >&2\nsleep 5\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let id = mgr.add("org/slow".to_string());
        mgr.poll(None);
        assert_eq!(mgr.running_len(), 1);
        assert!(mgr.pause(&id));
        assert_eq!(mgr.running_len(), 0);
        assert_eq!(mgr.paused_len(), 1);
        assert_eq!(mgr.find_task(&id).unwrap().status, TaskStatus::Paused);
        assert!(mgr.resume_paused(&id));
        assert_eq!(mgr.queued_len(), 1);
        assert_eq!(mgr.paused_len(), 0);
    }

    #[test]
    fn remove_task_and_remove_repo_tasks() {
        let tmp = tempfile::tempdir().unwrap();
        let client = make_client(&tmp, "#!/run/current-system/sw/bin/bash\n");
        let mut mgr = DownloadManager::new(client, 1);
        mgr.set_paused(vec![
            PausedTask {
                repo_id: "org/a".to_string(),
                progress_pct: Some(5.0),
                dest_subdir: String::new(),
                target_dir: PathBuf::from("/tmp/models/a.org"),
            },
            PausedTask {
                repo_id: "org/b".to_string(),
                progress_pct: Some(7.0),
                dest_subdir: String::new(),
                target_dir: PathBuf::from("/tmp/models/b.org"),
            },
        ]);
        assert_eq!(mgr.paused_len(), 2);
        // remove_task по id паузы
        assert!(mgr.remove_task("paused:org/a"));
        assert_eq!(mgr.paused_len(), 1);
        // remove_repo_tasks убирает всё по repo_id (очередь + пауза)
        mgr.add("org/a".to_string());
        assert_eq!(mgr.queued_len(), 1);
        assert!(mgr.remove_repo_tasks("org/a"));
        assert_eq!(mgr.queued_len(), 0);
        assert_eq!(mgr.paused_len(), 1);
    }

    #[test]
    fn interrupted_history_entries_are_skipped_on_load() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.json");
        std::fs::write(
            &path,
            r#"[
                {"id":"a","repo_id":"org/done","status":"completed"},
                {"id":"b","repo_id":"org/run","status":"running"},
                {"id":"c","repo_id":"org/q","status":"queued"},
                {"id":"d","repo_id":"org/p","status":"paused"},
                {"id":"e","repo_id":"org/fail","status":"failed","error":"boom"}
            ]"#,
        )
        .unwrap();
        let client = make_client(&tmp, "#!/run/current-system/sw/bin/bash\n");
        let mut mgr = DownloadManager::new(client, 1);
        mgr.attach_history_file(path);
        let hist = mgr.history();
        assert_eq!(hist.len(), 2);
        assert!(hist.iter().any(|t| t.repo_id == "org/done" && t.status == TaskStatus::Completed));
        assert!(hist.iter().any(|t| t.repo_id == "org/fail" && matches!(t.status, TaskStatus::Failed(_))));
    }

    #[test]
    fn non_auth_failure_does_not_emit_auth_required() {
        let tmp = tempfile::tempdir().unwrap();
        let script = "#!/run/current-system/sw/bin/bash\necho 'connection refused' >&2\nexit 7\n";
        let client = make_client(&tmp, script);
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, rx) = mpsc::channel();
        let id = mgr.add("a/b".to_string());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            while let Ok(ev) = rx.try_recv() {
                if let ManagerEvent::AuthRequired(..) = ev { panic!("must not be AuthRequired"); }
            }
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && matches!(t.status, TaskStatus::Failed(_))) { break; }
            if Instant::now() > deadline { panic!("task not failed in time"); }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn add_with_dest_creates_sidecar_and_passes_target() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        let args_log = tmp.path().join("args.log");
        let script = format!(
            "#!/run/current-system/sw/bin/bash\necho \"$@\" > \"{}\"\nsleep 0.05\n",
            args_log.display()
        );
        std::fs::write(&hf, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let storage_root = tmp.path().join("models");
        let client = HfClient::new(hf).with_storage_dir(Some(storage_root.clone()));
        let mut mgr = DownloadManager::new(client, 1);
        let (tx, _rx) = mpsc::channel();
        let id = mgr.add_with_dest("org/name".to_string(), "LLM/Qwen".to_string()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            mgr.poll(Some(&tx));
            std::thread::sleep(Duration::from_millis(30));
            let hist: Vec<_> = mgr.history().to_vec();
            if hist.iter().any(|t| t.id == id && t.status == TaskStatus::Completed) { break; }
            if Instant::now() > deadline { panic!("task not completed in time"); }
        }
        let target = storage_root.join("LLM").join("Qwen").join("name.org");
        let recorded = std::fs::read_to_string(&args_log).unwrap();
        assert!(recorded.contains(&target.to_string_lossy().to_string()), "{recorded}");
        let meta = storage::read_meta(&target).expect("sidecar written");
        assert_eq!(meta.repo_id, "org/name");
        assert_eq!(meta.dest_subdir, "LLM/Qwen");
        assert!(meta.started_at.is_some());
        assert!(meta.completed_at.is_some());
    }

    #[test]
    fn add_with_dest_rejects_active_duplicate_and_collision() {
        let tmp = tempfile::tempdir().unwrap();
        let hf = tmp.path().join("fake-hf");
        std::fs::write(&hf, "#!/run/current-system/sw/bin/bash\nsleep 30\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = std::fs::metadata(&hf).unwrap().permissions();
            p.set_mode(0o755);
            std::fs::set_permissions(&hf, p).unwrap();
        }
        let storage_root = tmp.path().join("models");
        let client = HfClient::new(hf).with_storage_dir(Some(storage_root.clone()));
        let mut mgr = DownloadManager::new(client, 1);
        let id = mgr.add_with_dest("org/dup".to_string(), "LLM".to_string()).unwrap();
        let err = mgr.add_with_dest("org/dup".to_string(), "Other".to_string()).unwrap_err();
        assert!(err.contains("already"), "{err}");
        mgr.cancel(&id);

        // Collision with another repository's sidecar.
        let foreign = storage_root.join("Other").join("dup.org");
        storage::write_meta(&foreign, &storage::RepoMeta::new("other/one", "model", "Other")).unwrap();
        let err = mgr.add_with_dest("org/dup".to_string(), "Other".to_string()).unwrap_err();
        assert!(err.contains("already"), "{err}");
    }

    #[test]
    fn resume_paused_keeps_stored_subdir_and_path() {
        let tmp = tempfile::tempdir().unwrap();
        let client = make_client(&tmp, "#!/run/current-system/sw/bin/bash\nexit 0\n");
        let mut mgr = DownloadManager::new(client, 1);
        mgr.set_paused(vec![PausedTask {
            repo_id: "org/part".to_string(),
            progress_pct: Some(10.0),
            dest_subdir: "LLM/Qwen".to_string(),
            target_dir: PathBuf::from("/tmp/models/LLM/Qwen/part.org"),
        }]);
        assert!(mgr.resume_paused("paused:org/part"));
        let task = mgr.queued_tasks().front().unwrap();
        assert_eq!(task.dest_subdir, "LLM/Qwen");
        assert_eq!(task.target_dir, PathBuf::from("/tmp/models/LLM/Qwen/part.org"));
    }
}
