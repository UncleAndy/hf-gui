//! Каталог хранения моделей: скан подкаталогов <автор>/<модель> и удаление.
//!
//! Модели хранятся в пользовательском каталоге (по умолчанию `~/models`)
//! как подкаталоги `<автор>/<модель>` — например `systran/faster-whisper-base`.
//! `hf download --local-dir <корень>/<автор>/<модель>` — единственный путь записи.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cli::models::CacheEntry;

/// Каталог хранения моделей по умолчанию: `~/models`.
pub fn default_storage_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("models")
}

/// Каталог модели в каталоге хранения: `<корень>/<автор>/<модель>`.
///
/// Принимает `org/name` или уже преобразованный `model/org/name`.
pub fn target_dir(root: &Path, repo_id: &str) -> PathBuf {
    let bare = repo_id.strip_prefix("model/").unwrap_or(repo_id);
    let parts: Vec<&str> = bare.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => root.to_path_buf(),
        [single] => root.join(single),
        [author, rest @ ..] => {
            // <автор>/<модель> — модель может содержать вложенный путь,
            // но по ТЗ всегда ровно один уровень: берём первый сегмент как автора.
            root.join(author).join(rest.join("/"))
        }
    }
}

/// Рекурсивно посчитать размер файлов и последний mtime в каталоге.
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
        // Симлинки/промежуточные каталоги игнорируем — модель живёт как обычные файлы.
    }
}

/// Человекочитаемый возраст «N дн назад» для поля last_modified.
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

/// Сканировать каталог хранения: `<корень>/<автор>/<модель>`.
/// Возвращает записи, отсортированные по id.
pub fn scan(root: &Path) -> std::io::Result<Vec<CacheEntry>> {
    if !root.exists() {
        return Ok(Vec::new());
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
    let mut entries = Vec::new();
    for author_entry in std::fs::read_dir(root)? {
        let author_entry = author_entry?;
        if !author_entry.file_type()?.is_dir() {
            continue;
        }
        let author = author_entry.file_name().to_string_lossy().to_string();
        for model_entry in std::fs::read_dir(author_entry.path())? {
            let model_entry = model_entry?;
            if !model_entry.file_type()?.is_dir() {
                continue;
            }
            let model = model_entry.file_name().to_string_lossy().to_string();
            let mut size: u64 = 0;
            let mut max_mtime: u64 = 0;
            collect_stats(&model_entry.path(), &mut size, &mut max_mtime);
            let last_modified = if max_mtime == 0 {
                None
            } else {
                Some(humanize_age(now.saturating_sub(max_mtime)))
            };
            entries.push(CacheEntry {
                id: format!("{author}/{model}"),
                size_bytes: Some(size),
                last_modified,
                refs: Vec::new(),
            });
        }
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(entries)
}

/// Недокачанная модель: в `<модель>/.cache/huggingface/download` остались
/// `*.incomplete` (hf с `--local-dir` оставляет их после обрыва загрузки).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncompleteModel {
    pub repo_id: String,
    /// Уже скачано байт: готовые файлы (без `.cache`) + `.incomplete`.
    pub downloaded_bytes: u64,
    /// Число незавершённых файлов.
    pub incomplete_files: usize,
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

/// Просуммировать размеры готовых файлов, пропуская служебный `.cache`.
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
            *bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
}

/// Найти в каталоге хранения недокачанные модели (`<автор>/<модель>`).
pub fn scan_incomplete(root: &Path) -> Vec<IncompleteModel> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return out;
    }
    let Ok(authors) = std::fs::read_dir(root) else {
        return out;
    };
    for author_entry in authors.flatten() {
        if !author_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let author = author_entry.file_name().to_string_lossy().to_string();
        let Ok(models) = std::fs::read_dir(author_entry.path()) else {
            continue;
        };
        for model_entry in models.flatten() {
            if !model_entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let model = model_entry.file_name().to_string_lossy().to_string();
            let model_dir = model_entry.path();
            let dl_dir = model_dir.join(".cache").join("huggingface").join("download");
            let mut inc_bytes = 0u64;
            let mut inc_count = 0usize;
            collect_incomplete(&dl_dir, &mut inc_bytes, &mut inc_count);
            if inc_count == 0 {
                continue;
            }
            let mut done_bytes = 0u64;
            collect_done_bytes(&model_dir, &model_dir.join(".cache"), &mut done_bytes);
            out.push(IncompleteModel {
                repo_id: format!("{author}/{model}"),
                downloaded_bytes: done_bytes + inc_bytes,
                incomplete_files: inc_count,
            });
        }
    }
    out.sort_by(|a, b| a.repo_id.cmp(&b.repo_id));
    out
}

/// Удалить модель из каталога хранения (каталог `<корень>/<автор>/<модель>`).
///
/// Удалять только записи внутри корня — при любом подозрительном id (пути
/// `../..`, не-таргет-путь) возвращаем ошибку, а не трогаем что-то вне корня.
pub fn delete(root: &Path, repo_id: &str) -> std::io::Result<()> {
    let target = target_dir(root, repo_id);
    let root_canon = root.canonicalize()?;
    let target_canon = target.canonicalize().map_err(|e| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("модель не найдена: {} ({e})", target.display()),
        )
    })?;
    if !target_canon.starts_with(&root_canon) || target_canon == root_canon {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("цель вне каталога хранения: {}", target_canon.display()),
        ));
    }
    std::fs::remove_dir_all(&target_canon)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn target_dir_splits_author_and_model() {
        let root = Path::new("/tmp/root");
        assert_eq!(
            target_dir(root, "systran/faster-whisper-base"),
            PathBuf::from("/tmp/root/systran/faster-whisper-base")
        );
        // префикс model/ отбрасывается
        assert_eq!(
            target_dir(root, "model/systran/faster-whisper-base"),
            PathBuf::from("/tmp/root/systran/faster-whisper-base")
        );
        // без слеша — под корнем
        assert_eq!(
            target_dir(root, "gpt2"),
            PathBuf::from("/tmp/root/gpt2")
        );
    }

    #[test]
    fn scan_reports_models_in_author_subdirs() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        let model_dir = root.join("systran").join("faster-whisper-base");
        fs::create_dir_all(&model_dir).unwrap();
        fs::write(model_dir.join("config.json"), b"{}").unwrap();
        fs::write(model_dir.join("weights.bin"), vec![0u8; 100]).unwrap();
        let other = root.join("openai").join("gpt2");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("a.txt"), b"x").unwrap();

        let entries = scan(&root).unwrap();
        assert_eq!(entries.len(), 2);
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert!(ids.contains(&"openai/gpt2"));
        assert!(ids.contains(&"systran/faster-whisper-base"));
        let systran = entries.iter().find(|e| e.id == "systran/faster-whisper-base").unwrap();
        assert_eq!(systran.size_bytes, Some(2 + 100));
        assert!(systran.last_modified.is_some());
    }

    #[test]
    fn scan_missing_root_returns_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("no-such");
        assert!(scan(&root).unwrap().is_empty());
    }

    #[test]
    fn scan_incomplete_detects_incomplete_files_and_sums_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        // Недокачанная модель: готовый файл + .incomplete.
        let part = root.join("org").join("partial");
        fs::create_dir_all(part.join(".cache/huggingface/download")).unwrap();
        fs::write(part.join("config.json"), b"{}").unwrap(); // 2 байта
        fs::write(
            part.join(".cache/huggingface/download/x.etag.incomplete"),
            vec![0u8; 50],
        )
        .unwrap();
        fs::write(
            part.join(".cache/huggingface/download/x.metadata"),
            b"hash\netag\n1",
        )
        .unwrap();
        // Полная модель — без .incomplete.
        let full = root.join("org").join("full");
        fs::create_dir_all(full.join(".cache/huggingface/download")).unwrap();
        fs::write(full.join("w.bin"), b"data").unwrap();
        fs::write(
            full.join(".cache/huggingface/download/w.bin.metadata"),
            b"hash\netag\n1",
        )
        .unwrap();

        let found = scan_incomplete(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].repo_id, "org/partial");
        assert_eq!(found[0].downloaded_bytes, 2 + 50);
        assert_eq!(found[0].incomplete_files, 1);
    }

    #[test]
    fn scan_incomplete_missing_root_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(scan_incomplete(&tmp.path().join("nope")).is_empty());
    }

    #[test]
    fn delete_removes_model_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("models");
        let model_dir = root.join("org").join("m");
        fs::create_dir_all(&model_dir).unwrap();
        fs::write(model_dir.join("f.bin"), b"x").unwrap();

        delete(&root, "org/m").unwrap();
        assert!(!model_dir.exists());
        assert!(root.exists());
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
        // Корень не существует как каталог модели — не должен удалять что-то
        // вне корня.
        let err = delete(&root, "../../etc-ish").unwrap_err();
        assert!(err.to_string().contains("вне каталога") || err.to_string().contains("не найдена"), "{err}");
    }
}
