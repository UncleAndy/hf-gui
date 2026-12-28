//! Local model catalog: layout, scanning, sidecar metadata, validation and deletion.
//!
//! New downloads live in a single directory `<root>/<subdir>/<model>.<author>`
//! (e.g. `LLM/Qwen/Qwen2.5-7B-Instruct.Qwen`). Legacy `<root>/<author>/<model>`
//! directories remain readable. Every new model directory carries a
//! `.hf-gui.json` sidecar with the exact repository id and download metadata.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const META_FILE: &str = ".hf-gui.json";
pub const META_SCHEMA: u32 = 1;
pub const DEFAULT_REPO_TYPE: &str = "model";

/// Metadata stored in `<model_dir>/.hf-gui.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepoMeta {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub repo_id: String,
    #[serde(default = "default_repo_type")]
    pub repo_type: String,
    #[serde(default)]
    pub revision: Option<String>,
    #[serde(default)]
    pub dest_subdir: String,
    #[serde(default)]
    pub started_at: Option<u64>,
    #[serde(default)]
    pub completed_at: Option<u64>,
}

fn default_repo_type() -> String {
    DEFAULT_REPO_TYPE.to_string()
}

impl RepoMeta {
    pub fn new(repo_id: &str, repo_type: &str, dest_subdir: &str) -> Self {
        Self {
            schema: META_SCHEMA,
            repo_id: repo_id.to_string(),
            repo_type: if repo_type.is_empty() {
                DEFAULT_REPO_TYPE.to_string()
            } else {
                repo_type.to_string()
            },
            revision: None,
            dest_subdir: dest_subdir.to_string(),
            started_at: None,
            completed_at: None,
        }
    }
}

/// Model found in the local storage tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalModel {
    pub repo_id: String,
    pub repo_type: String,
    pub path: PathBuf,
    /// Relative user subdirectory of the model inside the storage root.
    /// Empty for models directly under the root; legacy models also use "".
    pub subdir: String,
    pub legacy: bool,
    pub size_bytes: Option<u64>,
    pub last_modified: Option<String>,
    pub incomplete: bool,
}

/// Directory in storage found during recursion.
#[derive(Debug, Clone)]
struct ModelDir {
    repo_id: String,
    repo_type: String,
    path: PathBuf,
    subdir: String,
    legacy: bool,
}

/// Default storage directory: `~/models`.
pub fn default_storage_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("models")
}

/// Convert a repo id (`author/model` or `model/author/model`) into the single
/// directory name `<model>.<author>`.
pub fn model_dir_name(repo_id: &str) -> Option<String> {
    let bare = repo_id.strip_prefix("model/").unwrap_or(repo_id).trim();
    if bare.is_empty() {
        return None;
    }
    let (author, model) = match bare.split_once('/') {
        Some((a, m)) => (a.trim(), m.trim()),
        None => ("", bare),
    };
    if model.is_empty() || model == "." || model == ".." || model.starts_with('.') {
        return None;
    }
    if author == "." || author == ".." || author.starts_with('.') {
        return None;
    }
    // A repository model name must stay a single path component.
    let model_clean = model.replace('/', "_");
    if author.is_empty() {
        Some(model_clean)
    } else {
        Some(format!("{model_clean}.{author}"))
    }
}

/// Fallback parser for `<model>.<author>` directory names. Prefer the sidecar.
pub fn repo_id_from_dir_name(name: &str) -> Option<String> {
    let (model, author) = name.rsplit_once('.')?;
    if model.is_empty() || author.is_empty() {
        return None;
    }
    Some(format!("{author}/{model}"))
}

/// Normalize and validate a user-supplied relative subdirectory.
/// Empty input (or whitespace) means the root directory.
pub fn normalize_subdir(input: &str) -> Result<String, String> {
    let trimmed = input.trim().replace('\\', "/");
    let trimmed = trimmed.trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('/') {
        return Err("путь должен быть относительным".to_string());
    }
    let mut parts = Vec::new();
    for raw in trimmed.split('/') {
        let part = raw.trim();
        if part.is_empty() {
            return Err("пустой сегмент пути".to_string());
        }
        if part == "." || part == ".." {
            return Err("сегменты «.» и «..» запрещены".to_string());
        }
        if part.starts_with('.') {
            return Err(format!("скрытые каталоги запрещены: {part}"));
        }
        if part.contains('\0') || part.chars().any(|c| c.is_control()) {
            return Err("недопустимые символы в пути".to_string());
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

/// Full target directory for a model inside `root`.
pub fn model_path(root: &Path, repo_id: &str, subdir: &str) -> Result<PathBuf, String> {
    let subdir = normalize_subdir(subdir)?;
    let dir_name = model_dir_name(repo_id)
        .ok_or_else(|| format!("недопустимый идентификатор репозитория: {repo_id}"))?;
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut cur = root.to_path_buf();
    if !subdir.is_empty() {
        for part in subdir.split('/') {
            let next = cur.join(part);
            match std::fs::symlink_metadata(&next) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err(format!("символические ссылки запрещены: {}", next.display()));
                    }
                    if !meta.is_dir() {
                        return Err(format!("путь не является каталогом: {}", next.display()));
                    }
                    cur = next;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    cur = next;
                }
                Err(e) => return Err(format!("ошибка доступа к {}: {e}", next.display())),
            }
        }
        if cur.exists() {
            let canon = cur
                .canonicalize()
                .map_err(|e| format!("ошибка доступа к {}: {e}", cur.display()))?;
            if !canon.starts_with(&root_canon) {
                return Err("путь выходит за каталог хранения".to_string());
            }
        }
    }
    Ok(cur.join(dir_name))
}

/// Target directory at the root of storage (empty subdirectory).
pub fn target_dir(root: &Path, repo_id: &str) -> PathBuf {
    model_path(root, repo_id, "").unwrap_or_else(|_| {
        root.join(repo_id.strip_prefix("model/").unwrap_or(repo_id).replace('/', "_"))
    })
}

/// Reject collisions with another repository or a non-empty foreign directory.
pub fn check_target_collision(target: &Path, repo_id: &str) -> Result<(), String> {
    if !target.exists() {
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(target)
        .map_err(|e| format!("ошибка доступа к {}: {e}", target.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("цель — символическая ссылка: {}", target.display()));
    }
    if !meta.is_dir() {
        return Err(format!("цель существует и не является каталогом: {}", target.display()));
    }
    if let Some(existing) = read_meta(target) {
        if !existing.repo_id.trim().is_empty() && existing.repo_id != repo_id {
            return Err(format!(
                "каталог уже занят другой моделью: {}",
                existing.repo_id
            ));
        }
    } else {
        let empty = std::fs::read_dir(target)
            .map(|mut it| it.next().is_none())
            .unwrap_or(true);
        if !empty {
            return Err(format!(
                "каталог уже существует и не содержит метаданных этой модели: {}",
                target.display()
            ));
        }
    }
    Ok(())
}

/// Read `.hf-gui.json` sidecar.
pub fn read_meta(dir: &Path) -> Option<RepoMeta> {
    let data = std::fs::read_to_string(dir.join(META_FILE)).ok()?;
    serde_json::from_str(&data).ok()
}

/// Write `.hf-gui.json` sidecar atomically.
pub fn write_meta(dir: &Path, meta: &RepoMeta) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{META_FILE}.tmp"));
    let data = serde_json::to_string_pretty(meta)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, dir.join(META_FILE))?;
    Ok(())
}

/// Recursively collect file sizes and the newest mtime.
fn collect_stats(dir: &Path, size: &mut u64, max_mtime_secs: &mut u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if file_type.is_dir() {
            collect_stats(&path, size, max_mtime_secs);
        } else if file_type.is_file() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name == META_FILE || name.starts_with(".hf-gui.json.") {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                *size += meta.len();
                if let Ok(modified) = meta.modified() {
                    if let Ok(secs) = modified.duration_since(UNIX_EPOCH) {
                        if secs.as_secs() > *max_mtime_secs {
                            *max_mtime_secs = secs.as_secs();
                        }
                    }
                }
            }
        }
    }
}

fn humanize_age(secs_ago: u64) -> String {
    if secs_ago < 60 {
        "только что".to_string()
    } else if secs_ago < 3600 {
        format!("{} мин назад", secs_ago / 60)
    } else if secs_ago < 86400 {
        format!("{} ч назад", secs_ago / 3600)
    } else {
        format!("{} дн назад", secs_ago / 86400)
    }
}

/// Does this directory look like a model directory (has files or an hf cache)?
fn looks_like_model_dir(dir: &Path) -> bool {
    if dir.join(".cache").join("huggingface").is_dir() {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == META_FILE || name.starts_with('.') {
            continue;
        }
        if entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            return true;
        }
    }
    false
}

fn parent_subdir(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

fn discover_models(root: &Path) -> (Vec<ModelDir>, Vec<String>) {
    let mut models = Vec::new();
    let mut subdirs = Vec::new();
    if !root.is_dir() {
        return (models, subdirs);
    }
    walk_dir(root, root, "", 0, &mut models, &mut subdirs);
    models.sort_by(|a, b| a.repo_id.cmp(&b.repo_id).then_with(|| a.path.cmp(&b.path)));
    subdirs.sort();
    subdirs.dedup();
    (models, subdirs)
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    rel: &str,
    depth: usize,
    models: &mut Vec<ModelDir>,
    subdirs: &mut Vec<String>,
) {
    let _ = root;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // Symlinks are skipped (file_type() does not follow them).
        if !ft.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let child = entry.path();
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let child_depth = depth + 1;

        // 1. Sidecar metadata: authoritative for newly downloaded models.
        if let Some(meta) = read_meta(&child) {
            if !meta.repo_id.trim().is_empty() {
                models.push(ModelDir {
                    repo_id: meta.repo_id,
                    repo_type: if meta.repo_type.is_empty() {
                        DEFAULT_REPO_TYPE.to_string()
                    } else {
                        meta.repo_type
                    },
                    path: child,
                    subdir: parent_subdir(&child_rel),
                    legacy: false,
                });
                continue;
            }
        }

        let looks_model = looks_like_model_dir(&child);

        // 2. Legacy layout: <root>/<author>/<model> (depth 2, no sidecar).
        if child_depth == 2 && looks_model {
            let parts: Vec<&str> = child_rel.split('/').collect();
            if parts.len() == 2 {
                models.push(ModelDir {
                    repo_id: format!("{}/{}", parts[0], parts[1]),
                    repo_type: DEFAULT_REPO_TYPE.to_string(),
                    path: child,
                    subdir: String::new(),
                    legacy: true,
                });
                continue;
            }
        }

        // 3. New-style directory without sidecar: fallback to last-dot split.
        // Ambiguous at depth 2 (legacy layout), so only use at other depths.
        if child_depth != 2 && looks_model {
            if let Some(repo_id) = repo_id_from_dir_name(&name) {
                models.push(ModelDir {
                    repo_id,
                    repo_type: DEFAULT_REPO_TYPE.to_string(),
                    path: child,
                    subdir: parent_subdir(&child_rel),
                    legacy: false,
                });
                continue;
            }
        }

        subdirs.push(child_rel.clone());
        walk_dir(root, &child, &child_rel, child_depth, models, subdirs);
    }
}

/// List existing user subdirectories (excluding model directories).
pub fn list_subdirs(root: &Path) -> Vec<String> {
    discover_models(root).1
}

fn collect_incomplete(dir: &Path, bytes: &mut u64, count: &mut usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue; };
        let p = e.path();
        if ft.is_dir() {
            collect_incomplete(&p, bytes, count);
        } else if p.extension().map(|x| x == "incomplete").unwrap_or(false) {
            *bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            *count += 1;
        }
    }
}

/// Sum sizes of completed files, skipping the `.cache` metadata directory.
fn collect_done_bytes(dir: &Path, skip: &Path, bytes: &mut u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let Ok(ft) = e.file_type() else { continue; };
        let p = e.path();
        if p == skip {
            continue;
        }
        if ft.is_dir() {
            collect_done_bytes(&p, skip, bytes);
        } else if ft.is_file() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name == META_FILE || name.starts_with(".hf-gui.json.") {
                continue;
            }
            *bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
}

fn incomplete_stats(model_dir: &Path) -> (u64, usize) {
    let dl_dir = model_dir
        .join(".cache")
        .join("huggingface")
        .join("download");
    let mut inc_bytes = 0u64;
    let mut inc_count = 0usize;
    collect_incomplete(&dl_dir, &mut inc_bytes, &mut inc_count);
    (inc_bytes, inc_count)
}

/// Result of a local catalog scan: models plus all user subdirectories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogScan {
    pub models: Vec<LocalModel>,
    pub subdirs: Vec<String>,
}

/// Scan storage recursively once, returning both models and subdirectories.
pub fn scan_catalog(root: &Path) -> std::io::Result<CatalogScan> {
    if !root.exists() {
        return Ok(CatalogScan::default());
    }
    if !root.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("каталог хранения не является каталогом: {}", root.display()),
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (dirs, mut subdirs) = discover_models(root);
    let mut entries = Vec::new();
    for d in dirs {
        let mut size: u64 = 0;
        let mut max_mtime: u64 = 0;
        collect_stats(&d.path, &mut size, &mut max_mtime);
        let last_modified = if max_mtime == 0 {
            None
        } else {
            Some(humanize_age(now.saturating_sub(max_mtime)))
        };
        let (_, inc_count) = incomplete_stats(&d.path);
        entries.push(LocalModel {
            repo_id: d.repo_id,
            repo_type: d.repo_type,
            path: d.path,
            subdir: d.subdir,
            legacy: d.legacy,
            size_bytes: Some(size),
            last_modified,
            incomplete: inc_count > 0,
        });
    }
    entries.sort_by(|a, b| a.repo_id.cmp(&b.repo_id).then_with(|| a.path.cmp(&b.path)));
    subdirs.sort();
    subdirs.dedup();
    Ok(CatalogScan {
        models: entries,
        subdirs,
    })
}

/// Scan storage recursively. Returns models sorted by repo id.
pub fn scan(root: &Path) -> std::io::Result<Vec<LocalModel>> {
    Ok(scan_catalog(root)?.models)
}

/// Find a model by repo id (first match).
pub fn find_model(root: &Path, repo_id: &str) -> Option<LocalModel> {
    scan(root)
        .ok()?
        .into_iter()
        .find(|m| m.repo_id == repo_id)
}

/// Incomplete model found during scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteModel {
    pub repo_id: String,
    pub path: PathBuf,
    pub subdir: String,
    pub legacy: bool,
    /// Bytes already downloaded: completed files (without `.cache`) + `.incomplete`.
    pub downloaded_bytes: u64,
    /// Number of incomplete files.
    pub incomplete_files: usize,
}

/// Find incomplete models anywhere in the storage tree.
pub fn scan_incomplete(root: &Path) -> Vec<IncompleteModel> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return out;
    }
    let (dirs, _) = discover_models(root);
    for d in dirs {
        let (inc_bytes, inc_count) = incomplete_stats(&d.path);
        if inc_count == 0 {
            continue;
        }
        let mut done_bytes = 0u64;
        collect_done_bytes(&d.path, &d.path.join(".cache"), &mut done_bytes);
        out.push(IncompleteModel {
            repo_id: d.repo_id,
            path: d.path,
            subdir: d.subdir,
            legacy: d.legacy,
            downloaded_bytes: done_bytes + inc_bytes,
            incomplete_files: inc_count,
        });
    }
    out.sort_by(|a, b| a.repo_id.cmp(&b.repo_id).then_with(|| a.path.cmp(&b.path)));
    out
}

/// Delete all local copies of a model (new layout and legacy).
pub fn delete(root: &Path, repo_id: &str) -> std::io::Result<()> {
    if !root.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("модель не найдена: {repo_id}"),
        ));
    }
    let models = scan(root)?;
    let targets: Vec<LocalModel> = models.into_iter().filter(|m| m.repo_id == repo_id).collect();
    if targets.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("модель не найдена: {repo_id}"),
        ));
    }
    let root_canon = root.canonicalize()?;
    for m in targets {
        let target_canon = m.path.canonicalize().map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("модель не найдена: {} ({e})", m.path.display()),
            )
        })?;
        if !target_canon.starts_with(&root_canon) || target_canon == root_canon {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("цель вне каталога хранения: {}", target_canon.display()),
            ));
        }
        std::fs::remove_dir_all(&target_canon)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn model_dir_name_uses_model_dot_author() {
        assert_eq!(
            model_dir_name("systran/faster-whisper-base").as_deref(),
            Some("faster-whisper-base.systran")
        );
        assert_eq!(
            model_dir_name("model/systran/faster-whisper-base").as_deref(),
            Some("faster-whisper-base.systran")
        );
        assert_eq!(
            model_dir_name("Qwen/Qwen2.5-7B-Instruct").as_deref(),
            Some("Qwen2.5-7B-Instruct.Qwen")
        );
        assert_eq!(model_dir_name("gpt2").as_deref(), Some("gpt2"));
        assert_eq!(model_dir_name(""), None);
    }

    #[test]
    fn repo_id_from_dir_name_uses_last_dot() {
        assert_eq!(
            repo_id_from_dir_name("Qwen2.5-7B-Instruct.Qwen").as_deref(),
            Some("Qwen/Qwen2.5-7B-Instruct")
        );
        assert_eq!(
            repo_id_from_dir_name("gpt2.openai-community").as_deref(),
            Some("openai-community/gpt2")
        );
        assert_eq!(repo_id_from_dir_name("nodot"), None);
    }

    #[test]
    fn normalize_subdir_validates_relative_paths() {
        assert_eq!(normalize_subdir("").unwrap(), "");
        assert_eq!(normalize_subdir("   ").unwrap(), "");
        assert_eq!(normalize_subdir("LLM/Qwen/").unwrap(), "LLM/Qwen");
        assert_eq!(normalize_subdir(" LLM / Qwen ").unwrap(), "LLM/Qwen");
        assert_eq!(normalize_subdir(r"LLM\Qwen").unwrap(), "LLM/Qwen");
        assert_eq!(normalize_subdir("Модели/LLM").unwrap(), "Модели/LLM");
        assert!(normalize_subdir("/abs").is_err());
        assert!(normalize_subdir("LLM/../Qwen").is_err());
        assert!(normalize_subdir(".").is_err());
        assert!(normalize_subdir("LLM/./Qwen").is_err());
        assert!(normalize_subdir("LLM//Qwen").is_err());
        assert!(normalize_subdir(".hidden/LLM").is_err());
        assert!(normalize_subdir("bad\0name").is_err());
    }

    #[test]
    fn model_path_builds_nested_target_and_rejects_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(
            model_path(&root, "openai/gpt2", "LLM/Qwen").unwrap(),
            root.join("LLM").join("Qwen").join("gpt2.openai")
        );
        assert_eq!(
            model_path(&root, "openai/gpt2", "").unwrap(),
            root.join("gpt2.openai")
        );
        assert!(model_path(&root, "openai/gpt2", "../escape").is_err());
        assert!(model_path(&root, "openai/gpt2", "/abs").is_err());
        // A symlink inside root must not be traversed.
        let outside = tmp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        assert!(model_path(&root, "openai/gpt2", "link/sub").is_err());
    }

    #[test]
    fn sidecar_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("gpt2.openai");
        let meta = RepoMeta::new("openai/gpt2", "model", "LLM");
        write_meta(&dir, &meta).unwrap();
        assert_eq!(read_meta(&dir).unwrap(), meta);
        assert!(!dir.join(".hf-gui.json.tmp").exists());
    }

    #[test]
    fn scan_detects_nested_new_models_and_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");

        // New nested layout with sidecar.
        let nested = root.join("LLM").join("Qwen").join("Qwen2.5-7B-Instruct.Qwen");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("config.json"), b"{}").unwrap();
        fs::write(nested.join("weights.bin"), vec![0u8; 100]).unwrap();
        write_meta(&nested, &RepoMeta::new("Qwen/Qwen2.5-7B-Instruct", "model", "LLM/Qwen")).unwrap();

        // Legacy layout without sidecar.
        let legacy = root.join("systran").join("faster-whisper-base");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("config.json"), b"{}").unwrap();
        fs::write(legacy.join("weights.bin"), b"xx").unwrap();

        // New layout at root without sidecar (dot-split fallback).
        let root_level = root.join("gpt2.openai");
        fs::create_dir_all(&root_level).unwrap();
        fs::write(root_level.join("a.bin"), b"data").unwrap();

        let dirs = list_subdirs(&root);
        assert!(dirs.contains(&"LLM".to_string()), "{dirs:?}");
        assert!(dirs.contains(&"LLM/Qwen".to_string()), "{dirs:?}");

        let entries = scan(&root).unwrap();
        assert_eq!(entries.len(), 3, "{entries:?}");
        let qwen = entries.iter().find(|e| e.repo_id == "Qwen/Qwen2.5-7B-Instruct").unwrap();
        assert_eq!(qwen.subdir, "LLM/Qwen");
        assert!(!qwen.legacy);
        assert_eq!(qwen.size_bytes, Some(2 + 100));
        assert!(!qwen.incomplete);
        let whisper = entries.iter().find(|e| e.repo_id == "systran/faster-whisper-base").unwrap();
        assert!(whisper.legacy);
        assert_eq!(whisper.subdir, "");
        assert_eq!(whisper.size_bytes, Some(4));
        let gpt2 = entries.iter().find(|e| e.repo_id == "openai/gpt2").unwrap();
        assert!(!gpt2.legacy);
        assert_eq!(gpt2.subdir, "");
        assert_eq!(gpt2.size_bytes, Some(4));
    }

    #[test]
    fn scan_missing_root_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("no-such");
        assert!(scan(&root).unwrap().is_empty());
    }

    #[test]
    fn scan_incomplete_finds_nested_and_legacy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");

        // Nested new layout partial.
        let part = root.join("LLM").join("partial.org");
        fs::create_dir_all(part.join(".cache/huggingface/download")).unwrap();
        fs::write(part.join("config.json"), b"{}").unwrap();
        fs::write(
            part.join(".cache/huggingface/download/x.etag.incomplete"),
            vec![0u8; 50],
        )
        .unwrap();
        write_meta(&part, &RepoMeta::new("org/partial", "model", "LLM")).unwrap();

        // Legacy layout full model (no incomplete).
        let full = root.join("org").join("full");
        fs::create_dir_all(full.join(".cache/huggingface/download")).unwrap();
        fs::write(full.join("w.bin"), b"data").unwrap();
        fs::write(
            full.join(".cache/huggingface/download/w.bin.metadata"),
            b"hash",
        )
        .unwrap();

        let found = scan_incomplete(&root);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].repo_id, "org/partial");
        assert_eq!(found[0].subdir, "LLM");
        assert_eq!(found[0].downloaded_bytes, 2 + 50);
        assert_eq!(found[0].incomplete_files, 1);
        assert_eq!(found[0].path, part);
    }

    #[test]
    fn scan_incomplete_missing_root_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(scan_incomplete(&tmp.path().join("nope")).is_empty());
    }

    #[test]
    fn check_target_collision_accepts_empty_and_own_sidecar_rejects_foreign() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("gpt2.openai");
        assert!(check_target_collision(&target, "openai/gpt2").is_ok());
        fs::create_dir_all(&target).unwrap();
        assert!(check_target_collision(&target, "openai/gpt2").is_ok());
        write_meta(&target, &RepoMeta::new("other/repo", "model", "")).unwrap();
        let err = check_target_collision(&target, "openai/gpt2").unwrap_err();
        assert!(err.contains("занят"), "{err}");
        // Own sidecar is fine.
        write_meta(&target, &RepoMeta::new("openai/gpt2", "model", "")).unwrap();
        assert!(check_target_collision(&target, "openai/gpt2").is_ok());
        // Foreign non-empty dir without sidecar is rejected.
        let foreign = tmp.path().join("foreign");
        fs::create_dir_all(&foreign).unwrap();
        fs::write(foreign.join("x"), b"x").unwrap();
        assert!(check_target_collision(&foreign, "openai/gpt2").is_err());
    }

    #[test]
    fn delete_removes_new_and_legacy_models() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        let new_dir = root.join("LLM").join("m.org");
        fs::create_dir_all(&new_dir).unwrap();
        fs::write(new_dir.join("f.bin"), b"x").unwrap();
        write_meta(&new_dir, &RepoMeta::new("org/m", "model", "LLM")).unwrap();
        let legacy = root.join("org").join("old");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("f.bin"), b"x").unwrap();

        delete(&root, "org/m").unwrap();
        assert!(!new_dir.exists());
        assert!(root.exists());
        delete(&root, "org/old").unwrap();
        assert!(!legacy.exists());
    }

    #[test]
    fn delete_missing_model_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        fs::create_dir_all(&root).unwrap();
        let err = delete(&root, "org/nope").unwrap_err();
        assert!(err.to_string().contains("не найдена"), "{err}");
    }

    #[test]
    fn delete_refuses_path_outside_root() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        fs::create_dir_all(&root).unwrap();
        let err = delete(&root, "../../etc-ish").unwrap_err();
        assert!(
            err.to_string().contains("вне каталога") || err.to_string().contains("не найдена"),
            "{err}"
        );
    }
}
