//! Общее состояние приложения.

use crate::config::Config;
use crate::downloads::DownloadManager;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Статус обнаружения `hf`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HfStatus {
    Missing,
    Found { version: String },
    Error(String),
    Unknown,
}

impl Default for HfStatus {
    fn default() -> Self {
        HfStatus::Unknown
    }
}

/// Состояние авторизации.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthState {
    Unknown,
    Authenticated(String),
    NotAuthenticated,
    Error(String),
}

impl Default for AuthState {
    fn default() -> Self {
        AuthState::Unknown
    }
}

/// Состояние самого приложения: конфиг, статус hf, авторизация, очередь загрузок.
#[derive(Debug, Clone, Default)]
pub struct AppState {
    pub hf_status: HfStatus,
    pub auth: AuthState,
    pub config: Config,
    pub cache_dir: Option<PathBuf>,
    /// Токен Hugging Face (из файла секретов). Передаётся как `HF_TOKEN` в subprocess.
    pub hf_token: Option<String>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let cache_dir = config.cache_dir.clone();
        Self {
            hf_status: HfStatus::Unknown,
            auth: AuthState::Unknown,
            config,
            cache_dir,
            hf_token: None,
        }
    }

    /// Каталог хранения моделей (конкретный путь): пользовательский выбор
    /// или дефолт `~/models`.
    pub fn effective_storage_dir(&self) -> PathBuf {
        self.config
            .cache_dir
            .clone()
            .unwrap_or_else(crate::storage::default_storage_dir)
    }

    pub fn set_config(&mut self, config: Config) {
        self.cache_dir = config.cache_dir.clone();
        self.config = config;
    }

    pub fn set_hf_status(&mut self, hf_status: HfStatus) {
        self.hf_status = hf_status;
    }

    pub fn set_auth(&mut self, auth: AuthState) {
        self.auth = auth;
    }
}

/// События, доставляемые из воркеров в GTK-поток.
#[derive(Debug, Clone)]
pub enum UiEvent {
    HfStatusDetected(HfStatus),
    AuthChanged(AuthState),
    SearchStarted(u64, String),
    SearchDone(u64, Result<Vec<crate::cli::models::ModelInfo>, String>),
    CacheListDone(Result<crate::storage::CatalogScan, String>),
    DownloadEvent(crate::downloads::ManagerEvent),
    /// Принудительный перезапуск списка кэша (например, после удаления модели).
    CacheRerender,
    /// Scan result: incomplete models with their target path and progress.
    PartialFound(Vec<crate::downloads::PausedTask>),
    /// README модели загружен: (repo_id, markdown или текст ошибки).
    ReadmeLoaded(String, Result<String, String>),
    /// Repository details loaded: (repo_id, (info, files) or error).
    RepoLoaded(
        String,
        Result<(crate::cli::models::ModelInfo, Vec<crate::cli::models::RepoFile>), String>,
    ),
    /// Result of a datasets tool command (leaderboard/parquet/sql).
    DatasetToolDone(Result<String, String>),
    /// Result of a spaces tool command (logs/actions/settings/secrets/...).
    SpacesToolDone(Result<String, String>),
    /// Result of a misc page tool command: (page tag, result).
    MiscToolDone(String, Result<String, String>),
    /// Paper markdown loaded for the viewer: (viewer key, text or error).
    PaperReadDone(String, Result<String, String>),
}

/// Главный контекст приложения: хранится в GTK-потоке через Rc<RefCell<AppCtx>>.
pub struct AppCtx {
    pub state: AppState,
    pub download_manager: DownloadManager,
    pub upload_manager: crate::uploads::UploadManager,
    pub evt_tx: mpsc::Sender<UiEvent>,
    pub evt_rx: mpsc::Receiver<UiEvent>,
    pub search_id: u64,
    pub current_search_cancel: Option<Arc<AtomicBool>>,
    pub need_catalog_refresh: bool,
    /// Repositories that failed with auth errors: (repo_id, dest_subdir).
    /// They are re-queued after the token dialog succeeds.
    pub failed_auth_tasks: Vec<(String, String, crate::cli::hf::DownloadOptions)>,
}

impl AppCtx {
    pub fn new(
        state: AppState,
        download_manager: DownloadManager,
        upload_manager: crate::uploads::UploadManager,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            state,
            download_manager,
            upload_manager,
            evt_tx: tx,
            evt_rx: rx,
            search_id: 0,
            current_search_cancel: None,
            need_catalog_refresh: false,
            failed_auth_tasks: Vec::new(),
        }
    }

    pub fn next_search_id(&mut self) -> u64 {
        self.search_id += 1;
        self.search_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_state_defaults_to_unknown() {
        let s = AppState::new(Config::default());
        assert_eq!(s.hf_status, HfStatus::Unknown);
        assert_eq!(s.auth, AuthState::Unknown);
        assert!(s.cache_dir.is_none());
        assert_eq!(s.config.default_concurrent_downloads, 1);
    }

    #[test]
    fn effective_storage_dir_defaults_to_home_models() {
        let cfg = Config::default();
        let s = AppState::new(cfg.clone());
        let p = s.effective_storage_dir();
        assert!(p.to_string_lossy().ends_with("models"), "{p:?}");

        let mut cfg = Config::default();
        cfg.cache_dir = Some(PathBuf::from("/tmp/x"));
        let mut s = AppState::new(cfg.clone());
        s.set_config(cfg.clone());
        assert_eq!(s.effective_storage_dir(), PathBuf::from("/tmp/x"));
    }
}
