//! Атомарная конфигурация приложения и валидация каталога загрузок.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    pub cache_dir: Option<PathBuf>,
    pub default_concurrent_downloads: u32,
    pub last_search_query: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cache_dir: None,
            default_concurrent_downloads: 1,
            last_search_query: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    NotFound(PathBuf),
    NotDirectory(PathBuf),
    NotWritable(PathBuf),
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationError::NotFound(p) => write!(f, "путь не существует: {:?}", p),
            ValidationError::NotDirectory(p) => write!(f, "путь — не каталог: {:?}", p),
            ValidationError::NotWritable(p) => write!(f, "каталог недоступен для записи: {:?}", p),
        }
    }
}

impl std::error::Error for ValidationError {}

impl Config {
    /// Живой путь конфига (XDG config dir).
    pub fn config_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("hf-gui").join("config.toml")
    }

    /// Загрузить конфиг; при любой ошибке — значения по умолчанию.
    pub fn load(path: &Path) -> Self {
        let data = match fs::read_to_string(path) {
            Ok(d) => d,
            Err(_) => return Self::default(),
        };
        toml::from_str(&data).unwrap_or_default()
    }

    /// Сохранить конфиг атомарно (temp + rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        let data = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, data)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Каталог кэша по умолчанию, как считает сам `hf`:
    /// `HF_HUB_CACHE`, иначе `HF_HOME/hub`, иначе `<XDG cache>/huggingface/hub`.
    pub fn default_cache_dir() -> PathBuf {
        if let Ok(hf_cache) = std::env::var("HF_HUB_CACHE") {
            if !hf_cache.is_empty() {
                return PathBuf::from(hf_cache);
            }
        }
        if let Ok(hf_home) = std::env::var("HF_HOME") {
            if !hf_home.is_empty() {
                return PathBuf::from(hf_home).join("hub");
            }
        }
        dirs::cache_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("huggingface")
            .join("hub")
    }
}

/// Секреты приложения (токен Hugging Face). Хранятся в отдельном файле с
/// правами 0600 — отдельно от конфигурации.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct Secrets {
    pub hf_token: Option<String>,
}

impl Secrets {
    pub fn secrets_path() -> PathBuf {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("hf-gui").join("secrets.toml")
    }

    pub fn load(path: &Path) -> Self {
        let data = match fs::read_to_string(path) {
            Ok(d) => d,
            Err(_) => return Self::default(),
        };
        toml::from_str(&data).unwrap_or_default()
    }

    /// Атомарное сохранение с правами 0600 (файл доступен только владельцу).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
        let tmp = path.with_extension("tmp");
        let data = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut p = fs::metadata(&tmp)?.permissions();
            p.set_mode(0o600);
            fs::set_permissions(&tmp, p)?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Токен из файла секретов; пустой/отсутствующий → None.
    pub fn load_hf_token(path: &Path) -> Option<String> {
        let token = Self::load(path).hf_token;
        token.filter(|t| !t.trim().is_empty())
    }

    /// Сохранить токен (или None для очистки). Пустой/пробельный → None.
    pub fn save_hf_token(path: &Path, token: Option<&str>) -> std::io::Result<()> {
        let trimmed = token.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        Secrets { hf_token: trimmed }.save(path)
    }
}

/// Проверить, что каталог существует, является каталогом и доступен для записи.
pub fn validate_cache_dir(path: &Path) -> Result<(), ValidationError> {
    if !path.exists() {
        return Err(ValidationError::NotFound(path.to_path_buf()));
    }
    if !path.is_dir() {
        return Err(ValidationError::NotDirectory(path.to_path_buf()));
    }
    let probe = path.join(".hf-gui-write-probe");
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => Err(ValidationError::NotWritable(path.to_path_buf())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_cache_dir_finds_and_accepts_writable_dir() {
        let dir = tempfile::tempdir().unwrap();
        assert!(validate_cache_dir(dir.path()).is_ok());
        // probe file removed
        assert!(!dir.path().join(".hf-gui-write-probe").exists());
    }

    #[test]
    fn validate_cache_dir_rejects_missing_path() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope");
        assert_eq!(
            validate_cache_dir(&missing),
            Err(ValidationError::NotFound(missing))
        );
    }

    #[test]
    fn validate_cache_dir_rejects_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        fs::write(&file, b"x").unwrap();
        assert_eq!(
            validate_cache_dir(&file),
            Err(ValidationError::NotDirectory(file))
        );
    }

    #[test]
    fn validate_cache_dir_rejects_unwritable_via_symlink() {
        // symlink to a path in a missing parent: write fails
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".hf-gui-write-probe");
        std::os::unix::fs::symlink("/nonexistent/.hf-gui-write-probe", &link).unwrap();
        assert_eq!(
            validate_cache_dir(dir.path()),
            Err(ValidationError::NotWritable(dir.path().to_path_buf()))
        );
    }

    #[test]
    fn config_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        let mut cfg = Config::default();
        cfg.cache_dir = Some(dir.path().join("cache"));
        cfg.default_concurrent_downloads = 2;
        cfg.last_search_query = Some("bert".to_string());
        cfg.save(&path).unwrap();
        let loaded = Config::load(&path);
        assert_eq!(loaded, cfg);
    }

    #[test]
    fn config_load_returns_default_on_missing_or_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("nope.toml");
        assert_eq!(Config::load(&missing), Config::default());

        let garbage = dir.path().join("garbage.toml");
        fs::write(&garbage, b"this is not toml = [").unwrap();
        assert_eq!(Config::load(&garbage), Config::default());
    }

    #[test]
    fn secrets_roundtrip_and_0600_perms() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hf-gui").join("secrets.toml");
        Secrets::save_hf_token(&path, Some("hf_secret_token_123")).unwrap();
        assert_eq!(
            Secrets::load_hf_token(&path).as_deref(),
            Some("hf_secret_token_123")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // очистка токена
        Secrets::save_hf_token(&path, Some("   ")).unwrap();
        assert_eq!(Secrets::load_hf_token(&path), None);
    }

    #[test]
    fn default_cache_dir_prefers_hf_home_when_set() {
        if let Ok(hf_cache) = std::env::var("HF_HUB_CACHE") {
            if !hf_cache.is_empty() {
                assert_eq!(Config::default_cache_dir(), PathBuf::from(hf_cache));
                return;
            }
        }
        if let Ok(hf_home) = std::env::var("HF_HOME") {
            if !hf_home.is_empty() {
                assert_eq!(Config::default_cache_dir(), PathBuf::from(hf_home).join("hub"));
                return;
            }
        }
        let p = Config::default_cache_dir();
        assert!(p.to_string_lossy().ends_with("huggingface/hub"));
    }

    #[test]
    fn default_cache_dir_uses_hf_hub_cache_when_set() {
        // Тест должен быть независим от окружения, поэтому проверяем только
        // поведение при наличии переменных — без искусственного выставления env.
        if let Ok(hf_cache) = std::env::var("HF_HUB_CACHE") {
            if !hf_cache.is_empty() {
                assert_eq!(Config::default_cache_dir(), PathBuf::from(hf_cache));
            }
        }
    }
}
