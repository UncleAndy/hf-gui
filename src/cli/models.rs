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
    fn ignores_unknown_fields_and_missing_ones() {
        let json = r#"[{"id":"a/b","whatever_extra":true,"unknown_field":42}]"#;
        let items = parse_search_json(json).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "a/b");
    }
}
