//! Upload manager: queue, progress, cancellation for `hf upload` and
//! `hf upload-large-folder`.

use crate::cli::hf::{HfClient, UploadOptions};
use crate::cli::runner::SpawnedProcess;
use crate::downloads::{clean_progress_line, looks_auth_required};
use crate::log;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadStatus {
    Queued,
    Running,
    Completed,
    Failed(String),
    Cancelled,
}

impl UploadStatus {
    pub fn is_finished(&self) -> bool {
        matches!(self, UploadStatus::Completed | UploadStatus::Failed(_) | UploadStatus::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadMode {
    Single,
    LargeFolder,
}

#[derive(Debug, Clone)]
pub struct UploadTask {
    pub id: String,
    pub repo_id: String,
    pub repo_type: String,
    pub local_path: PathBuf,
    pub path_in_repo: Option<String>,
    pub mode: UploadMode,
    pub options: UploadOptions,
    pub status: UploadStatus,
    pub progress_line: Option<String>,
    pub error: Option<String>,
    pub started_at: Option<SystemTime>,
    pub finished_at: Option<SystemTime>,
}

struct RunningUpload {
    task: UploadTask,
    child: SpawnedProcess,
    stderr_lines: Vec<String>,
}

pub struct UploadManager {
    client: HfClient,
    queued: VecDeque<UploadTask>,
    running: Option<RunningUpload>,
    history: Vec<UploadTask>,
}

fn new_id(repo_id: &str) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("upload-{}-{}", repo_id, now)
}

impl UploadManager {
    pub fn new(client: HfClient) -> Self {
        Self {
            client,
            queued: VecDeque::new(),
            running: None,
            history: Vec::new(),
        }
    }

    pub fn set_token(&mut self, token: Option<String>) {
        self.client = self.client.clone().with_hf_token(token);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        repo_id: String,
        repo_type: String,
        local_path: PathBuf,
        path_in_repo: Option<String>,
        mode: UploadMode,
        options: UploadOptions,
    ) -> Result<String, String> {
        if repo_id.trim().is_empty() {
            return Err("не указан репозиторий".to_string());
        }
        if !local_path.exists() {
            return Err(format!("путь не найден: {}", local_path.display()));
        }
        if mode == UploadMode::LargeFolder && !local_path.is_dir() {
            return Err("upload-large-folder требует каталог".to_string());
        }
        let id = new_id(repo_id.trim());
        log::op(
            "UPLOAD",
            &format!(
                "задача добавлена: {} ({:?}) {} -> {}",
                repo_id.trim(),
                mode,
                local_path.display(),
                path_in_repo.clone().unwrap_or_else(|| "/".into())
            ),
        );
        let task = UploadTask {
            id: id.clone(),
            repo_id: repo_id.trim().to_string(),
            repo_type,
            local_path,
            path_in_repo,
            mode,
            options,
            status: UploadStatus::Queued,
            progress_line: None,
            error: None,
            started_at: None,
            finished_at: None,
        };
        self.queued.push_back(task);
        Ok(id)
    }

    pub fn queued_tasks(&self) -> &VecDeque<UploadTask> {
        &self.queued
    }

    pub fn running_task(&self) -> Option<&UploadTask> {
        self.running.as_ref().map(|r| &r.task)
    }

    pub fn history(&self) -> &[UploadTask] {
        &self.history
    }

    pub fn is_active(&self) -> bool {
        self.running.is_some() || !self.queued.is_empty()
    }

    pub fn find_task(&self, task_id: &str) -> Option<&UploadTask> {
        self.running
            .as_ref()
            .map(|r| &r.task)
            .filter(|t| t.id == task_id)
            .or_else(|| self.queued.iter().find(|t| t.id == task_id))
            .or_else(|| self.history.iter().find(|t| t.id == task_id))
    }

    pub fn cancel(&mut self, task_id: &str) -> bool {
        if let Some(pos) = self.queued.iter().position(|t| t.id == task_id) {
            let mut task = self.queued.remove(pos).unwrap();
            task.status = UploadStatus::Cancelled;
            task.finished_at = Some(SystemTime::now());
            log::op("UPLOAD", &format!("отменена (очередь): {}", task.repo_id));
            self.history.push(task);
            return true;
        }
        if let Some(mut r) = self.running.take() {
            if r.task.id == task_id {
                let mut task = r.task;
                r.child.kill();
                task.status = UploadStatus::Cancelled;
                task.finished_at = Some(SystemTime::now());
                log::op("UPLOAD", &format!("отменена: {}", task.repo_id));
                self.history.push(task);
                return true;
            }
            // Not the requested task: put it back.
            self.running = Some(RunningUpload {
                task: r.task,
                child: r.child,
                stderr_lines: r.stderr_lines,
            });
        }
        false
    }

    /// Poll stderr and start/finish tasks. Returns true if state changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(rt) = self.running.as_mut() {
            while let Ok(raw) = rt.child.stderr_rx.try_recv() {
                let line = clean_progress_line(&raw);
                if line.is_empty() {
                    continue;
                }
                rt.task.progress_line = Some(line.clone());
                rt.stderr_lines.push(line);
                if rt.stderr_lines.len() > 20 {
                    rt.stderr_lines.remove(0);
                }
                changed = true;
            }
        }

        let finished = self
            .running
            .as_mut()
            .and_then(|r| r.child.try_wait());
        if let Some((code, stdout)) = finished {
            if let Some(mut rt) = self.running.take() {
                // Drain remaining stderr when the process has exited.
                while let Ok(raw) = rt.child.stderr_rx.try_recv() {
                    let line = clean_progress_line(&raw);
                    if !line.is_empty() {
                        rt.stderr_lines.push(line);
                    }
                }
                rt.task.finished_at = Some(SystemTime::now());
                let stderr_text = rt.stderr_lines.join("\n");
                if code == 0 {
                    rt.task.status = UploadStatus::Completed;
                    log::op(
                        "UPLOAD",
                        &format!(
                            "завершена: {} {}",
                            rt.task.repo_id,
                            stdout.trim()
                        ),
                    );
                } else {
                    let detail = stderr_text
                        .lines()
                        .rev()
                        .map(|l| l.trim())
                        .find(|l| !l.is_empty())
                        .unwrap_or("")
                        .to_string();
                    let msg = if detail.is_empty() {
                        format!("код {code}")
                    } else if looks_auth_required(&stderr_text) {
                        format!("требуется авторизация: {detail}")
                    } else {
                        detail
                    };
                    rt.task.error = Some(msg.clone());
                    rt.task.status = UploadStatus::Failed(msg.clone());
                    log::op("UPLOAD", &format!("ошибка: {} — {msg}", rt.task.repo_id));
                }
                self.history.push(rt.task);
                changed = true;
            }
        }

        if self.running.is_none() {
            while let Some(mut task) = self.queued.pop_front() {
                let spawn_result = match task.mode {
                    UploadMode::Single => self.client.spawn_upload(
                        &task.repo_id,
                        &task.local_path,
                        task.path_in_repo.as_deref(),
                        &task.options,
                    ),
                    UploadMode::LargeFolder => self.client.spawn_upload_large_folder(
                        &task.repo_id,
                        &task.local_path,
                        &task.options,
                    ),
                };
                match spawn_result {
                    Ok(child) => {
                        task.status = UploadStatus::Running;
                        task.started_at = Some(SystemTime::now());
                        log::op(
                            "UPLOAD",
                            &format!("запущена: {} -> {}", task.repo_id, task.local_path.display()),
                        );
                        self.running = Some(RunningUpload {
                            task,
                            child,
                            stderr_lines: Vec::new(),
                        });
                        changed = true;
                        break;
                    }
                    Err(e) => {
                        task.status = UploadStatus::Failed(e.to_string());
                        task.error = Some(e.to_string());
                        task.finished_at = Some(SystemTime::now());
                        log::op("UPLOAD", &format!("ошибка запуска: {} — {e}", task.repo_id));
                        self.history.push(task);
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

/// Convenience check used by tests and UI validation.
pub fn path_exists(path: &Path) -> bool {
    path.exists()
}
