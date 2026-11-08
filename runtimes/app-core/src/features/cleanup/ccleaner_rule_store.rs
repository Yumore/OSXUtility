use serde_json::Value;

use crate::error::AppError;

pub const MAX_RULE_STORE_INDEX_BYTES: usize = 1024 * 1024;
pub const MAX_RULE_STORE_ITEMS: usize = 1_000;
pub const MAX_RULE_PACK_FILENAME_CHARS: usize = 160;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleStoreItem {
    pub title: String,
    pub filename: String,
    pub source: String,
    pub summary: String,
    pub detail: String,
}

pub fn normalize_rule_pack_filename(value: &str) -> Option<String> {
    let filename = value.trim();
    if filename.is_empty()
        || filename.chars().count() > MAX_RULE_PACK_FILENAME_CHARS
        || !filename.to_ascii_lowercase().ends_with(".json")
        || filename == "."
        || filename == ".."
        || filename
            .chars()
            .any(|character| !(character.is_alphanumeric() || matches!(character, '_' | '-' | '.')))
    {
        return None;
    }
    Some(filename.to_owned())
}

pub fn parse_rule_store_index(bytes: &[u8]) -> Result<Vec<CcleanerRuleStoreItem>, AppError> {
    if bytes.len() > MAX_RULE_STORE_INDEX_BYTES {
        return Err(AppError::new("规则商店清单超过 1 MiB 限制。"));
    }
    let json = std::str::from_utf8(bytes)
        .map_err(|error| AppError::new(format!("规则商店清单不是有效 UTF-8：{error}")))?;
    let payload: Value = serde_json::from_str(json)
        .map_err(|error| AppError::new(format!("规则商店清单 JSON 无效：{error}")))?;
    let entries = match &payload {
        Value::Array(entries) => entries,
        Value::Object(object) => object
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::new("规则商店清单缺少 items 数组。"))?,
        _ => return Err(AppError::new("规则商店清单必须为数组或包含 items 的对象。")),
    };
    if entries.len() > MAX_RULE_STORE_ITEMS {
        return Err(AppError::new("规则商店条目超过 1,000 项限制。"));
    }

    let items = entries
        .iter()
        .filter_map(normalize_store_item)
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Err(AppError::new("规则商店清单为空或没有有效规则包。"));
    }
    Ok(items)
}

fn normalize_store_item(value: &Value) -> Option<CcleanerRuleStoreItem> {
    let object = value.as_object()?;
    let title = bounded_text(object.get("title")?.as_str()?, 512)?;
    let filename = normalize_rule_pack_filename(object.get("filename")?.as_str()?)?;
    let source =
        optional_bounded_text(object.get("source"), 256).unwrap_or_else(|| "远程规则源".to_owned());
    let summary = optional_bounded_text(object.get("summary"), 2_048).unwrap_or_default();
    let detail = optional_bounded_text(object.get("detail"), 8_192)
        .unwrap_or_else(|| "暂无详细介绍".to_owned());
    Some(CcleanerRuleStoreItem {
        title,
        filename,
        source,
        summary,
        detail,
    })
}

fn bounded_text(value: &str, max_chars: usize) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value.chars().count() <= max_chars && !value.contains('\0'))
        .then(|| value.to_owned())
}

fn optional_bounded_text(value: Option<&Value>, max_chars: usize) -> Option<String> {
    let text = value.and_then(Value::as_str).unwrap_or_default();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    bounded_text(text, max_chars)
}

#[cfg(test)]
mod tests {
    use super::{normalize_rule_pack_filename, parse_rule_store_index};

    #[test]
    fn parses_legacy_rule_store_items_and_applies_defaults() {
        let items = parse_rule_store_index(
            r#"{"items":[{"title":"开发工具","filename":"rules_dev_tools.json","source":"官方","summary":"缓存规则"},{"title":"自定义","filename":"custom.json"},{"title":"无效路径","filename":"../outside.json"}]}"#
                .as_bytes(),
        )
        .expect("valid entries are loaded");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "开发工具");
        assert_eq!(items[0].source, "官方");
        assert_eq!(items[1].source, "远程规则源");
        assert_eq!(items[1].detail, "暂无详细介绍");
    }

    #[test]
    fn rejects_oversized_or_malformed_store_indexes() {
        assert!(parse_rule_store_index(&vec![b' '; 1024 * 1024 + 1]).is_err());
        assert!(parse_rule_store_index(b"not json").is_err());
        assert!(parse_rule_store_index(br#"{"entries":[]}"#).is_err());
        assert!(parse_rule_store_index(br#"{"items":[]}"#).is_err());
    }

    #[test]
    fn only_accepts_bare_json_filenames() {
        assert_eq!(
            normalize_rule_pack_filename(" rules_cn_apps.json "),
            Some("rules_cn_apps.json".to_owned())
        );
        for unsafe_name in [
            "../rules.json",
            "folder/rules.json",
            "folder\\rules.json",
            "C:\\rules.json",
            ".",
            "..",
            "rules.txt",
            "rules name.json",
        ] {
            assert!(normalize_rule_pack_filename(unsafe_name).is_none());
        }
    }
}
