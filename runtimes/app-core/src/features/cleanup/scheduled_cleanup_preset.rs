use crate::error::AppError;
use crate::scheduled_cleanup_task::normalize_scheduled_cleanup_task_name;
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_SCHEDULED_CLEANUP_PRESET_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SCHEDULED_CLEANUP_PRESET_COUNT: usize = 1_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupTaskPreset {
    pub supported_features: BTreeSet<&'static str>,
    pub unsupported_features: Vec<String>,
    pub updated_at: Option<String>,
    pub uninstall_application_count: usize,
    pub uninstall_applications: Vec<LegacyScheduledUninstallApplication>,
    pub uninstall_prefer_silent: bool,
    pub uninstall_timeout_seconds: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyScheduledUninstallApplication {
    pub name: String,
    pub registry_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupUninstallConfiguration {
    pub applications: Vec<LegacyScheduledUninstallApplication>,
    pub prefer_silent: bool,
    pub timeout_seconds: Option<u64>,
}

pub fn parse_scheduled_cleanup_presets(
    bytes: &[u8],
) -> Result<BTreeMap<String, ScheduledCleanupTaskPreset>, AppError> {
    if bytes.len() > MAX_SCHEDULED_CLEANUP_PRESET_BYTES {
        return Err(AppError::new("定时任务预设文件超过 4 MiB 限制。"));
    }
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| AppError::new(format!("解析定时任务预设失败：{error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| AppError::new("定时任务预设根节点必须是 JSON 对象。"))?;
    if object.len() > MAX_SCHEDULED_CLEANUP_PRESET_COUNT {
        return Err(AppError::new("定时任务预设数量超过 1000 项限制。"));
    }

    let mut presets = BTreeMap::new();
    let mut normalized_names = BTreeSet::new();
    for (name, payload) in object {
        let normalized_name = normalize_scheduled_cleanup_task_name(name)?.to_lowercase();
        if !normalized_names.insert(normalized_name) {
            return Err(AppError::new("定时任务预设包含忽略大小写后重复的任务名。"));
        }
        let task_name = normalize_scheduled_cleanup_task_name(name)?;
        presets.insert(task_name, parse_scheduled_cleanup_task_preset(payload)?);
    }
    Ok(presets)
}

pub fn parse_scheduled_cleanup_task_preset(
    value: &serde_json::Value,
) -> Result<ScheduledCleanupTaskPreset, AppError> {
    let object = value
        .as_object()
        .ok_or_else(|| AppError::new("任务预设必须是 JSON 对象。"))?;
    let mut supported_features = BTreeSet::new();
    let mut unsupported_features = Vec::new();
    if let Some(features) = object.get("features") {
        let features = features
            .as_array()
            .ok_or_else(|| AppError::new("任务预设 features 必须是数组。"))?;
        for feature in features {
            let feature = feature
                .as_str()
                .map(str::trim)
                .filter(|feature| !feature.is_empty())
                .ok_or_else(|| AppError::new("任务预设包含无效功能名称。"))?;
            match feature {
                "clean" => {
                    supported_features.insert("clean");
                }
                "empty_dirs" => {
                    supported_features.insert("empty_dirs");
                }
                "shortcuts" => {
                    supported_features.insert("shortcuts");
                }
                "registry_cleanup" => {
                    supported_features.insert("registry_cleanup");
                }
                "uninstall_std" => {
                    supported_features.insert("uninstall_std");
                }
                other => unsupported_features.push(other.to_owned()),
            }
        }
    }
    let uninstall_configuration = object
        .get("uninstall_std")
        .and_then(serde_json::Value::as_object);
    let uninstall_items = uninstall_configuration
        .and_then(|uninstall| uninstall.get("items"))
        .and_then(serde_json::Value::as_array);
    let uninstall_application_count = uninstall_items.map(Vec::len).unwrap_or_default();
    let uninstall_applications = uninstall_items
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let item = item.as_object()?;
            let registry_path = item
                .get("reg")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())?
                .to_owned();
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(&registry_path)
                .to_owned();
            Some(LegacyScheduledUninstallApplication {
                name,
                registry_path,
            })
        })
        .collect();
    let uninstall_prefer_silent = uninstall_configuration
        .and_then(|uninstall| uninstall.get("prefer_silent"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let uninstall_timeout_seconds = uninstall_configuration
        .and_then(|uninstall| uninstall.get("timeout_sec"))
        .and_then(serde_json::Value::as_u64);
    unsupported_features.sort();
    unsupported_features.dedup();
    let updated_at = object
        .get("updated_at")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);

    Ok(ScheduledCleanupTaskPreset {
        supported_features,
        unsupported_features,
        updated_at,
        uninstall_application_count,
        uninstall_applications,
        uninstall_prefer_silent,
        uninstall_timeout_seconds,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        parse_scheduled_cleanup_presets, parse_scheduled_cleanup_task_preset,
        MAX_SCHEDULED_CLEANUP_PRESET_BYTES,
    };

    #[test]
    fn parses_legacy_standard_uninstall_targets_as_a_supported_feature() {
        let parsed = parse_scheduled_cleanup_presets(
            r#"{"C盘强力清理工具 - nightly":{"features":["clean","shortcuts","uninstall_std"],"updated_at":"2026-10-20 12:00:00","uninstall_std":{"items":[{"name":"Example","reg":"HKLM\\Software\\Example"}],"prefer_silent":true,"timeout_sec":1200}}}"#
                .as_bytes(),
        )
        .unwrap();
        let preset = parsed.get("C盘强力清理工具 - nightly").unwrap();
        assert!(preset.supported_features.contains("clean"));
        assert!(preset.supported_features.contains("shortcuts"));
        assert_eq!(preset.uninstall_application_count, 1);
        assert_eq!(preset.uninstall_applications[0].name, "Example");
        assert_eq!(
            preset.uninstall_applications[0].registry_path,
            r"HKLM\Software\Example"
        );
        assert!(preset.uninstall_prefer_silent);
        assert_eq!(preset.uninstall_timeout_seconds, Some(1200));
        assert_eq!(preset.updated_at.as_deref(), Some("2026-10-20 12:00:00"));
        assert!(preset.supported_features.contains("uninstall_std"));
        assert!(preset.unsupported_features.is_empty());
    }

    #[test]
    fn rejects_invalid_root_feature_types_and_oversized_payloads() {
        assert!(parse_scheduled_cleanup_presets(br#"[]"#).is_err());
        assert!(parse_scheduled_cleanup_presets(br#"{"task":{"features":"clean"}}"#).is_err());
        assert!(parse_scheduled_cleanup_presets(
            r#"{"C盘强力清理工具 - nightly":{"features":["clean"]},"c盘强力清理工具 - NIGHTLY":{"features":["clean"]}}"#
                .as_bytes()
        )
        .is_err());
        assert!(parse_scheduled_cleanup_task_preset(&serde_json::json!({
            "features": [false]
        }))
        .is_err());
        assert!(parse_scheduled_cleanup_presets(&vec![
            b' ';
            MAX_SCHEDULED_CLEANUP_PRESET_BYTES + 1
        ])
        .is_err());
    }
}
