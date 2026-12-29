//! Serde-типы для JSON-вывода `hf` и ленивый парсинг.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct ModelInfo {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub pipeline_tag: Option<String>,
    #[serde(default)]
    pub likes: Option<i64>,
    #[serde(default)]
    pub downloads: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub gated: Option<bool>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    #[serde(default)]
    pub private: Option<bool>,
    #[serde(default)]
    pub sha: Option<String>,
    #[serde(default)]
    pub library_name: Option<String>,
    #[serde(default)]
    pub card_data: Option<serde_json::Value>,
    #[serde(default)]
    pub safetensors: Option<serde_json::Value>,
    #[serde(default)]
    pub config: Option<serde_json::Value>,
    #[serde(default)]
    pub runtime: Option<serde_json::Value>,
    #[serde(default)]
    pub sdk: Option<String>,
}

/// Hub repository kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepoType {
    Model,
    Dataset,
    Space,
}

impl RepoType {
    /// Value for `--type` / sidecar `repo_type`.
    pub fn as_str(self) -> &'static str {
        match self {
            RepoType::Model => "model",
            RepoType::Dataset => "dataset",
            RepoType::Space => "space",
        }
    }

    /// CLI command group name.
    pub fn plural(self) -> &'static str {
        match self {
            RepoType::Model => "models",
            RepoType::Dataset => "datasets",
            RepoType::Space => "spaces",
        }
    }

    pub fn from_id(id: &str) -> RepoType {
        match id {
            "dataset" => RepoType::Dataset,
            "space" => RepoType::Space,
            _ => RepoType::Model,
        }
    }
}

impl ModelInfo {
    pub fn display_name(&self) -> &str {
        &self.id
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CacheEntry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub last_modified: Option<String>,
    #[serde(default)]
    pub refs: Vec<String>,
}

/// Filters for `hf models ls` / future repo types.
#[derive(Debug, Clone, Default)]
pub struct SearchFilters {
    pub query: String,
    pub author: String,
    pub tags: Vec<String>,
    pub num_parameters: String,
    pub sort: Option<String>,
    pub limit: u32,
}

/// One entry from `hf models ls <id> --recursive --json`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RepoFile {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default)]
    pub last_commit: Option<RepoCommit>,
    #[serde(default)]
    pub security: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct RepoCommit {
    #[serde(default)]
    pub oid: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    InvalidJson(String),
    WrongShape(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::InvalidJson(e) => write!(f, "некорректный JSON: {}", e),
            ParseError::WrongShape(e) => write!(f, "неожиданная форма JSON: {}", e),
        }
    }
}

impl std::error::Error for ParseError {}

/// Разобрать JSON из `hf models ls --json` (массив или объект-один).
pub fn parse_search_json(text: &str) -> Result<Vec<ModelInfo>, ParseError> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
    let items: Vec<serde_json::Value> = match v {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(_) => vec![v],
        _ => return Err(ParseError::WrongShape("ожидается массив или объект".to_string())),
    };
    let mut out = Vec::new();
    for item in items {
        // Строка — трактуем как id репозитория
        if let serde_json::Value::String(s) = item {
            out.push(ModelInfo {
                id: s,
                ..Default::default()
            });
            continue;
        }
        match serde_json::from_value::<ModelInfo>(item) {
            Ok(m) => out.push(m),
            Err(_) => continue, // терпим строку-объект без id
        }
    }
    Ok(out)
}



/// Суммарный размер файлов репозитория (байты) из JSON
/// `hf models ls <id> --recursive --json` (у каталогов поля `size` нет).
pub fn parse_repo_total_size(text: &str) -> Result<u64, ParseError> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
    let arr = v
        .as_array()
        .ok_or_else(|| ParseError::WrongShape("ожидается массив файлов".to_string()))?;
    let total = arr
        .iter()
        .filter_map(|item| item.get("size").and_then(|s| s.as_u64()))
        .sum();
    Ok(total)
}

/// Parse the file listing JSON from `hf models ls <id> -R --json`.
pub fn parse_repo_files_json(text: &str) -> Result<Vec<RepoFile>, ParseError> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ParseError::InvalidJson(e.to_string()))?;
    let arr = v
        .as_array()
        .ok_or_else(|| ParseError::WrongShape("ожидается массив файлов".to_string()))?;
    let mut out = Vec::new();
    for item in arr {
        match serde_json::from_value::<RepoFile>(item.clone()) {
            Ok(f) if !f.path.is_empty() => out.push(f),
            _ => continue,
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_search_fixture() {
        let json = r#"[
            {"id":"openai/gpt2","author":"openai","downloads":1000,"likes":50,"tags":["feature-extraction"],"pipeline_tag":"text-generation","gated":false},
            {"id":"bert-base","author":"google"}
        ]"#;
        let items = parse_search_json(json).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "openai/gpt2");
        assert_eq!(items[0].downloads, Some(1000));
        assert_eq!(items[0].tags, vec!["feature-extraction"]);
        assert_eq!(items[1].author.as_deref(), Some("google"));
        assert_eq!(items[1].downloads, None);
    }

    #[test]
    fn parses_single_object_and_numeric_aliases() {
        let json = r#"{"id":"a/b","downloads":7}"#;
        let items = parse_search_json(json).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "a/b");
    }

    #[test]
    fn parses_string_items_as_ids() {
        let json = r#"["a/b","c/d"]"#;
        let items = parse_search_json(json).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "a/b");
    }

    #[test]
    fn rejects_garbage_json() {
        assert!(parse_search_json("not json").is_err());
    }

    #[test]
    fn rejects_scalar_json() {
        assert!(parse_search_json("42").is_err());
    }

    #[test]
    fn parses_repo_total_size_from_tree_json() {
        let json = r#"[
            {"path":"onnx"},
            {"path":".gitattributes","size":445},
            {"path":"model.safetensors","size":548105171},
            {"path":"onnx/config.json","size":879}
        ]"#;
        assert_eq!(parse_repo_total_size(json).unwrap(), 548106495);
        assert!(parse_repo_total_size("not json").is_err());
        assert!(parse_repo_total_size("42").is_err());
    }

    #[test]
    fn parses_extended_model_info_fields() {
        let json = r#"{"id":"a/b","created_at":"2024-01-01T00:00:00Z","last_modified":"2024-02-01T00:00:00Z","private":false,"gated":false,"sha":"abc","library_name":"transformers","safetensors":{"total":12},"config":{"architectures":["X"]}}"#;
        let m = parse_search_json(json).unwrap().pop().unwrap();
        assert_eq!(m.created_at.as_deref(), Some("2024-01-01T00:00:00Z"));
        assert_eq!(m.last_modified.as_deref(), Some("2024-02-01T00:00:00Z"));
        assert_eq!(m.private, Some(false));
        assert_eq!(m.sha.as_deref(), Some("abc"));
        assert_eq!(m.library_name.as_deref(), Some("transformers"));
        assert!(m.safetensors.is_some());
    }

    #[test]
    fn parses_repo_files_with_size_and_commit() {
        let json = r#"[
            {"path":"onnx"},
            {"path":"config.json","size":2,"last_commit":{"oid":"x","title":"init","date":"2024-01-01"}},
            {"path":"model.safetensors","size":100,"last_commit":{"title":"weights"}}
        ]"#;
        let files = parse_repo_files_json(json).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[1].size, Some(2));
        assert_eq!(files[1].last_commit.as_ref().unwrap().title.as_deref(), Some("init"));
        assert!(parse_repo_files_json("not json").is_err());
        assert!(parse_repo_files_json("42").is_err());
    }

    #[test]
    fn ignores_unknown_fields_and_missing_ones() {
        let json = r#"[{"id":"a/b","whatever_extra":true,"unknown_field":42}]"#;
        let items = parse_search_json(json).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "a/b");
    }
}
