use crate::legacy_ccleaner_config::{read_legacy_ccleaner_config_file, LegacyCcleanerConfigFile};
use app_core::ccleaner_rules::{
    apply_saved_rule_state, ccleaner_rule_identity, parse_rule_pack, parse_rule_pack_for_import,
    serialize_rule_pack, visible_builtin_ccleaner_rules, CcleanerRule,
    CcleanerRuleManagerPreferences, MAX_RULE_PACK_BYTES, RULE_STATE_FILE_VERSION,
    RULE_STATE_KEY_MODE,
};
use app_core::error::AppError;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const BUILTIN_RULES: &str = include_str!("../../../resources/ccleaner_default_rules.json");
const STATE_FILE_NAME: &str = "ccleaner-default-rule-state.json";
const CUSTOM_RULES_FILE_NAME: &str = "ccleaner-custom-rules.json";
const MANAGER_PREFERENCES_FILE_NAME: &str = "ccleaner-rule-manager-preferences.json";
const MAX_STATE_BYTES: u64 = 64 * 1024;
const MAX_MANAGER_PREFERENCES_BYTES: u64 = 256 * 1024;
const MANAGER_PREFERENCES_VERSION: u64 = 1;

pub fn load_default_ccleaner_rules() -> Result<Vec<CcleanerRule>, AppError> {
    let mut rules = parse_rule_pack(BUILTIN_RULES)?;
    if rules.len() != 36 || rules.iter().any(|rule| rule.is_custom) {
        return Err(AppError::new(
            "C Cleaner Plus 冻结版内置规则目录数量或身份校验失败。",
        ));
    }
    for rule in &mut rules {
        rule.path = expand_windows_environment(&rule.path)?;
    }
    Ok(rules)
}

pub fn default_ccleaner_rule_import_identities(
) -> Result<std::collections::BTreeSet<String>, AppError> {
    let rules = parse_rule_pack(BUILTIN_RULES)?;
    Ok(rules.iter().map(rule_import_identity).collect())
}

pub fn apply_imported_ccleaner_rule_state(
    rules: &mut Vec<CcleanerRule>,
    state: &serde_json::Value,
) -> Result<(), AppError> {
    let raw_defaults = parse_rule_pack(BUILTIN_RULES)?;
    let expanded_defaults = load_default_ccleaner_rules()?;
    if raw_defaults.len() != expanded_defaults.len() {
        return Err(AppError::new(
            "C Cleaner Plus 内置规则目录无法映射旧版状态。",
        ));
    }

    let mut raw_to_expanded_path = std::collections::BTreeMap::new();
    let mut expanded_to_raw_path = std::collections::BTreeMap::new();
    for (raw, expanded) in raw_defaults.iter().zip(&expanded_defaults) {
        if rule_identity_without_path(raw) != rule_identity_without_path(expanded) {
            return Err(AppError::new(
                "C Cleaner Plus 内置规则顺序无法映射旧版状态。",
            ));
        }
        let raw_identity = rule_identity(raw);
        let expanded_identity = rule_identity(expanded);
        if raw_to_expanded_path
            .insert(raw_identity, expanded.path.clone())
            .is_some()
            || expanded_to_raw_path
                .insert(expanded_identity, raw.path.clone())
                .is_some()
        {
            return Err(AppError::new(
                "C Cleaner Plus 内置规则身份重复，无法恢复旧版状态。",
            ));
        }
    }

    for rule in rules.iter_mut().filter(|rule| !rule.is_custom) {
        let Some(raw_path) = expanded_to_raw_path.get(&rule_identity(rule)) else {
            return Err(AppError::new(
                "导入状态包含无法映射的 C Cleaner Plus 内置规则。",
            ));
        };
        rule.path = raw_path.clone();
    }
    apply_saved_rule_state(rules, state);
    for rule in rules.iter_mut().filter(|rule| !rule.is_custom) {
        let Some(expanded_path) = raw_to_expanded_path.get(&rule_identity(rule)) else {
            return Err(AppError::new(
                "恢复状态后无法映射 C Cleaner Plus 内置规则路径。",
            ));
        };
        rule.path = expanded_path.clone();
    }
    Ok(())
}

fn rule_identity_without_path(rule: &CcleanerRule) -> String {
    serde_json::to_string(&(
        rule.name.as_str(),
        rule.kind.as_str(),
        rule.note.as_str(),
        rule.pattern.as_str(),
    ))
    .unwrap_or_default()
}

pub fn load_default_ccleaner_rules_with_state() -> Result<Vec<CcleanerRule>, AppError> {
    let (rules, preferences) = load_default_ccleaner_rules_for_manager()?;
    Ok(visible_builtin_ccleaner_rules(&rules, &preferences))
}

pub fn load_default_ccleaner_rules_for_manager(
) -> Result<(Vec<CcleanerRule>, CcleanerRuleManagerPreferences), AppError> {
    let mut rules = load_default_ccleaner_rules()?;
    if let Some(path) = default_rule_state_path() {
        if !path.is_absolute() {
            return Err(AppError::new(
                "LOCALAPPDATA 必须是绝对路径，无法读取 C Cleaner Plus 内置规则状态。",
            ));
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(AppError::new(format!(
                    "读取 C Cleaner Plus 内置规则状态失败：{error}"
                )));
            }
        };
        if let Some(metadata) = metadata {
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || metadata.len() > MAX_STATE_BYTES
            {
                return Err(AppError::new(
                    "C Cleaner Plus 内置规则状态必须是 64 KiB 内的普通文件。",
                ));
            }
            ensure_no_reparse_ancestors(&path)?;
            let bytes = std::fs::read(&path)
                .map_err(|error| AppError::new(format!("读取内置规则状态文件失败：{error}")))?;
            let state: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|error| AppError::new(format!("内置规则状态 JSON 无效：{error}")))?;
            validate_saved_state(&state)?;
            apply_saved_rule_state(&mut rules, &state);
        } else if let Some(bytes) =
            read_legacy_ccleaner_config_file(LegacyCcleanerConfigFile::RuleState)?
        {
            import_legacy_ccleaner_rule_state(&mut rules, &bytes)?;
        }
    }
    let preferences = load_ccleaner_rule_manager_preferences()?;
    Ok((rules, preferences))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ManagerPreferencesFile {
    version: u64,
    protect_builtin_rules: bool,
    deleted_builtin_rule_identities: Vec<String>,
    #[serde(default)]
    rule_type_order: Vec<bool>,
}

pub fn load_ccleaner_rule_manager_preferences() -> Result<CcleanerRuleManagerPreferences, AppError>
{
    let Some(path) = manager_preferences_path() else {
        return Ok(CcleanerRuleManagerPreferences::default());
    };
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 必须是绝对路径，无法读取 C Cleaner Plus 规则偏好。",
        ));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return load_legacy_ccleaner_rule_manager_preferences();
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 C Cleaner Plus 规则偏好失败：{error}"
            )));
        }
    };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > MAX_MANAGER_PREFERENCES_BYTES
    {
        return Err(AppError::new(
            "C Cleaner Plus 规则偏好必须是 256 KiB 内的普通文件。",
        ));
    }
    ensure_no_reparse_ancestors(&path)?;
    let mut bytes = Vec::new();
    std::fs::File::open(&path)
        .and_then(|file| {
            file.take(MAX_MANAGER_PREFERENCES_BYTES + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| AppError::new(format!("读取 C Cleaner Plus 规则偏好失败：{error}")))?;
    if bytes.len() as u64 > MAX_MANAGER_PREFERENCES_BYTES {
        return Err(AppError::new(
            "C Cleaner Plus 规则偏好超过 256 KiB 大小限制。",
        ));
    }
    let persisted: ManagerPreferencesFile = serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("C Cleaner Plus 规则偏好 JSON 无效：{error}")))?;
    validate_manager_preferences_file(&persisted)?;
    Ok(CcleanerRuleManagerPreferences {
        protect_builtin_rules: persisted.protect_builtin_rules,
        deleted_builtin_rule_identities: persisted.deleted_builtin_rule_identities,
        rule_type_order: persisted.rule_type_order,
    })
}

fn load_legacy_ccleaner_rule_manager_preferences(
) -> Result<CcleanerRuleManagerPreferences, AppError> {
    let Some(bytes) = read_legacy_ccleaner_config_file(LegacyCcleanerConfigFile::GlobalSettings)?
    else {
        return Ok(CcleanerRuleManagerPreferences::default());
    };
    let settings: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("旧版 Cleaner Plus 设置 JSON 无效：{error}")))?;
    if !settings.is_object() {
        return Err(AppError::new("旧版 Cleaner Plus 设置必须是 JSON 对象。"));
    }
    let protect_builtin_rules = settings
        .get("protect_builtin_rules")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    let rules = load_default_ccleaner_rules()?;
    let mut deleted_builtin_rule_identities = std::collections::BTreeSet::new();
    if let Some(deleted) = settings
        .get("deleted_builtin_rules")
        .and_then(serde_json::Value::as_array)
    {
        for item in deleted.iter().take(10_000) {
            let Some(key) = item.as_array() else {
                continue;
            };
            let Some(name) = key.first().and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(path) = key.get(1).and_then(serde_json::Value::as_str) else {
                continue;
            };
            let Some(kind) = key.get(2).and_then(serde_json::Value::as_str) else {
                continue;
            };
            let kind = match kind.trim().to_ascii_lowercase().as_str() {
                "dir" | "directory" => "dir",
                "file" => "file",
                "glob" => "glob",
                _ => continue,
            };
            let Ok(path) = expand_windows_environment(path) else {
                continue;
            };
            let pattern = if kind == "glob" {
                key.get(3)
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|pattern| !pattern.is_empty())
                    .unwrap_or("thumbcache*.db")
            } else {
                ""
            };
            if let Some(rule) = rules.iter().find(|rule| {
                rule.name == name
                    && rule.path == path
                    && rule.kind.as_str() == kind
                    && rule.pattern == pattern
            }) {
                deleted_builtin_rule_identities.insert(ccleaner_rule_identity(rule));
            }
        }
    }
    Ok(CcleanerRuleManagerPreferences {
        protect_builtin_rules,
        deleted_builtin_rule_identities: deleted_builtin_rule_identities.into_iter().collect(),
        rule_type_order: Vec::new(),
    })
}

pub fn save_ccleaner_rule_manager_preferences(
    preferences: &CcleanerRuleManagerPreferences,
) -> Result<(), AppError> {
    let persisted = ManagerPreferencesFile {
        version: MANAGER_PREFERENCES_VERSION,
        protect_builtin_rules: preferences.protect_builtin_rules,
        deleted_builtin_rule_identities: preferences.deleted_builtin_rule_identities.clone(),
        rule_type_order: preferences.rule_type_order.clone(),
    };
    validate_manager_preferences_file(&persisted)?;
    let json = serde_json::to_vec_pretty(&persisted)
        .map_err(|error| AppError::new(format!("序列化 C Cleaner Plus 规则偏好失败：{error}")))?;
    if json.len() as u64 > MAX_MANAGER_PREFERENCES_BYTES {
        return Err(AppError::new(
            "C Cleaner Plus 规则偏好超过 256 KiB 大小限制。",
        ));
    }
    let path = manager_preferences_path()
        .ok_or_else(|| AppError::new("当前用户缺少 LOCALAPPDATA 路径。"))?;
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 必须是绝对路径，无法保存 C Cleaner Plus 规则偏好。",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法解析规则偏好目录。"))?;
    ensure_no_reparse_ancestors(&path)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建规则偏好目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&path)?;
    let temporary = parent.join(format!(
        "ccleaner-rule-preferences-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建规则偏好临时文件失败：{error}")))?;
    if let Err(error) = file.write_all(&json).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!("写入规则偏好临时文件失败：{error}")));
    }
    drop(file);
    ensure_no_reparse_ancestors(&temporary)?;
    publish_state_atomically(&temporary, &path)
}

fn validate_manager_preferences_file(file: &ManagerPreferencesFile) -> Result<(), AppError> {
    if file.version != MANAGER_PREFERENCES_VERSION
        || file.deleted_builtin_rule_identities.len() > 10_000
        || file.rule_type_order.len() > app_core::ccleaner_rules::MAX_RULES_PER_PACK + 36
        || file.deleted_builtin_rule_identities.iter().any(|identity| {
            identity.is_empty() || identity.len() > 32 * 1024 || identity.contains('\0')
        })
    {
        return Err(AppError::new("C Cleaner Plus 规则偏好版本或结构不受支持。"));
    }
    let identities = file
        .deleted_builtin_rule_identities
        .iter()
        .collect::<std::collections::BTreeSet<_>>();
    if identities.len() != file.deleted_builtin_rule_identities.len() {
        return Err(AppError::new(
            "C Cleaner Plus 规则偏好包含重复内置规则身份。",
        ));
    }
    Ok(())
}

pub fn import_legacy_ccleaner_rule_type_order(
    builtin_rules: &[CcleanerRule],
    custom_rules: &[CcleanerRule],
) -> Result<Option<Vec<bool>>, AppError> {
    for path in [
        default_rule_state_path(),
        custom_rules_path(),
        manager_preferences_path(),
    ]
    .into_iter()
    .flatten()
    {
        match std::fs::symlink_metadata(&path) {
            Ok(_) => return Ok(None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(AppError::new(format!(
                    "检查 Rust C Cleaner Plus 规则存储失败：{error}"
                )))
            }
        }
    }

    let Some(bytes) = read_legacy_ccleaner_config_file(LegacyCcleanerConfigFile::RuleState)? else {
        return Ok(None);
    };
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err(AppError::new("旧版规则状态文件超过 64 KiB 限制。"));
    }
    let payload: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("旧版规则状态 JSON 无效：{error}")))?;
    let state = payload
        .get("state")
        .or_else(|| payload.get("rule_state"))
        .unwrap_or(&payload);
    if !state.is_object() {
        return Err(AppError::new("旧版规则状态必须是 JSON 对象。"));
    }
    if state.get("key_mode").is_some() {
        validate_saved_state(state)?;
    }
    let mut rules = builtin_rules.to_vec();
    rules.extend(custom_rules.iter().cloned());
    apply_imported_ccleaner_rule_state(&mut rules, state)?;
    Ok(Some(
        app_core::ccleaner_rules::build_ccleaner_rule_type_order(&rules),
    ))
}

pub fn load_custom_ccleaner_rules() -> Result<Vec<CcleanerRule>, AppError> {
    let Some(path) = custom_rules_path() else {
        return Ok(Vec::new());
    };
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 必须是绝对路径，无法读取 C Cleaner Plus 自定义规则。",
        ));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let Some(bytes) =
                read_legacy_ccleaner_config_file(LegacyCcleanerConfigFile::CustomRules)?
            else {
                return Ok(Vec::new());
            };
            let json = std::str::from_utf8(&bytes)
                .map_err(|error| AppError::new(format!("旧版自定义规则编码无效：{error}")))?;
            let (mut rules, _, _) = parse_rule_pack_for_import(json)?;
            if let Some(state) =
                read_legacy_ccleaner_config_file(LegacyCcleanerConfigFile::RuleState)?
            {
                import_legacy_ccleaner_rule_state(&mut rules, &state)?;
            }
            return Ok(rules);
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 C Cleaner Plus 自定义规则状态失败：{error}"
            )))
        }
    };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > app_core::ccleaner_rules::MAX_RULE_PACK_BYTES as u64
    {
        return Err(AppError::new(
            "C Cleaner Plus 自定义规则必须是 4 MiB 内的普通文件。",
        ));
    }
    ensure_no_reparse_ancestors(&path)?;
    let bytes = std::fs::read(&path)
        .map_err(|error| AppError::new(format!("读取 C Cleaner Plus 自定义规则失败：{error}")))?;
    let json = std::str::from_utf8(&bytes)
        .map_err(|error| AppError::new(format!("C Cleaner Plus 自定义规则编码无效：{error}")))?;
    let (rules, _, _) = parse_rule_pack_for_import(json)?;
    Ok(rules)
}

pub fn save_custom_ccleaner_rules(rules: &[CcleanerRule]) -> Result<(), AppError> {
    if rules.iter().any(|rule| !rule.is_custom) {
        return Err(AppError::new("自定义规则文件包含内置规则。"));
    }
    let path =
        custom_rules_path().ok_or_else(|| AppError::new("当前用户缺少 LOCALAPPDATA 路径。"))?;
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 必须是绝对路径，无法保存 C Cleaner Plus 自定义规则。",
        ));
    }
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法解析自定义规则目录。"))?;
    ensure_no_reparse_ancestors(&path)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建自定义规则目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&path)?;

    let json = serialize_rule_pack(rules)?;
    if json.len() > MAX_RULE_PACK_BYTES {
        return Err(AppError::new(
            "C Cleaner Plus 自定义规则超过 4 MiB 大小限制。",
        ));
    }
    let temporary = parent.join(format!(
        "ccleaner-custom-rules-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建自定义规则临时文件失败：{error}")))?;
    if let Err(error) = file
        .write_all(json.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "写入自定义规则临时文件失败：{error}"
        )));
    }
    drop(file);
    ensure_no_reparse_ancestors(&temporary)?;
    publish_state_atomically(&temporary, &path)
}

fn custom_rules_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|path| {
        PathBuf::from(path)
            .join("AntiDefender")
            .join(CUSTOM_RULES_FILE_NAME)
    })
}

pub fn default_rule_state_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|path| {
        PathBuf::from(path)
            .join("AntiDefender")
            .join(STATE_FILE_NAME)
    })
}

fn manager_preferences_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|path| {
        PathBuf::from(path)
            .join("AntiDefender")
            .join(MANAGER_PREFERENCES_FILE_NAME)
    })
}

pub fn save_default_ccleaner_rule_state(rules: &[CcleanerRule]) -> Result<(), AppError> {
    let defaults = load_default_ccleaner_rules()?;
    let expected = defaults
        .iter()
        .map(rule_identity)
        .collect::<std::collections::BTreeSet<_>>();
    let actual = rules
        .iter()
        .map(rule_identity)
        .collect::<std::collections::BTreeSet<_>>();
    if rules.len() != defaults.len()
        || rules.iter().any(|rule| rule.is_custom)
        || actual.len() != rules.len()
        || actual != expected
    {
        return Err(AppError::new("内置规则目录已变化或包含未授权条目。"));
    }
    let path = default_rule_state_path()
        .ok_or_else(|| AppError::new("当前用户缺少 LOCALAPPDATA 路径。"))?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法解析内置规则状态目录。"))?;
    ensure_no_reparse_ancestors(&path)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建内置规则状态目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&path)?;
    let json = serde_json::to_vec_pretty(&app_core::ccleaner_rules::build_saved_rule_state(rules))
        .map_err(|error| AppError::new(format!("序列化内置规则状态失败：{error}")))?;
    if json.len() as u64 > MAX_STATE_BYTES {
        return Err(AppError::new("内置规则状态文件超过 64 KiB 限制。"));
    }
    let temporary = parent.join(format!(
        "ccleaner-default-rule-state-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建内置规则状态临时文件失败：{error}")))?;
    if let Err(error) = file.write_all(&json).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "写入内置规则状态临时文件失败：{error}"
        )));
    }
    drop(file);
    ensure_no_reparse_ancestors(&temporary)?;
    publish_state_atomically(&temporary, &path)
}

fn rule_identity(rule: &CcleanerRule) -> String {
    serde_json::to_string(&(
        &rule.name,
        &rule.path,
        rule.kind.as_str(),
        &rule.note,
        &rule.pattern,
    ))
    .unwrap_or_default()
}

fn rule_import_identity(rule: &CcleanerRule) -> String {
    serde_json::to_string(&(
        rule.name.as_str(),
        rule.path.as_str(),
        rule.kind.as_str(),
        rule.pattern.as_str(),
    ))
    .unwrap_or_default()
}

fn publish_state_atomically(temporary: &Path, destination: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        let source = temporary
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let target = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved.as_bool() {
            Ok(())
        } else {
            let error = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(temporary);
            Err(AppError::new(format!("原子保存内置规则状态失败：{error}")))
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(temporary, destination).map_err(|error| {
            let _ = std::fs::remove_file(temporary);
            AppError::new(format!("原子保存内置规则状态失败：{error}"))
        })
    }
}

pub fn import_legacy_ccleaner_rule_state(
    rules: &mut Vec<CcleanerRule>,
    bytes: &[u8],
) -> Result<(), AppError> {
    if bytes.len() as u64 > MAX_STATE_BYTES {
        return Err(AppError::new("旧版内置规则状态文件超过 64 KiB 限制。"));
    }
    let payload: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| AppError::new(format!("旧版规则状态 JSON 无效：{error}")))?;
    let state = payload
        .get("state")
        .or_else(|| payload.get("rule_state"))
        .unwrap_or(&payload);
    if !state.is_object() {
        return Err(AppError::new("旧版规则状态必须是 JSON 对象。"));
    }
    if state.get("key_mode").is_some() {
        validate_saved_state(state)?;
    }
    apply_saved_rule_state(rules, state);
    Ok(())
}

pub fn validate_saved_state(state: &serde_json::Value) -> Result<(), AppError> {
    let object = state
        .as_object()
        .ok_or_else(|| AppError::new("内置规则状态必须是 JSON 对象。"))?;
    if object.get("version").and_then(serde_json::Value::as_u64) != Some(RULE_STATE_FILE_VERSION)
        || object.get("key_mode").and_then(serde_json::Value::as_str) != Some(RULE_STATE_KEY_MODE)
        || !object.get("order").is_some_and(serde_json::Value::is_array)
        || !object
            .get("states")
            .is_some_and(serde_json::Value::is_object)
    {
        return Err(AppError::new("内置规则状态版本或结构不受支持。"));
    }
    Ok(())
}

fn expand_windows_environment(value: &str) -> Result<String, AppError> {
    let mut expanded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        expanded.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let Some(end) = after_start.find('%') else {
            expanded.push_str(&rest[start..]);
            return Err(AppError::new("内置规则路径包含未闭合的环境变量。"));
        };
        let name = &after_start[..end];
        let resolved =
            if name.eq_ignore_ascii_case("systemroot") && std::env::var_os(name).is_none() {
                Some("C:\\Windows".into())
            } else if name.eq_ignore_ascii_case("programdata") && std::env::var_os(name).is_none() {
                Some("C:\\ProgramData".into())
            } else {
                std::env::var_os(name).map(|path| path.to_string_lossy().into_owned())
            };
        let Some(resolved) = resolved else {
            return Err(AppError::new(format!(
                "无法解析内置规则环境变量 %{name}%。"
            )));
        };
        expanded.push_str(&resolved);
        rest = &after_start[end + 1..];
    }
    expanded.push_str(rest);
    Ok(expanded)
}

pub(crate) fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };

        let mut current = Some(path);
        while let Some(ancestor) = current {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code) if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 as i32
                        || code == windows::Win32::Foundation::ERROR_PATH_NOT_FOUND.0 as i32
                ) {
                    current = ancestor.parent();
                    continue;
                }
                return Err(AppError::new(format!(
                    "检查 C Cleaner Plus 配置路径失败：{}：{error}",
                    ancestor.display()
                )));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(format!(
                    "C Cleaner Plus 配置路径包含重解析点：{}",
                    ancestor.display()
                )));
            }
            current = ancestor.parent();
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let mut current = path.parent();
        while let Some(parent) = current {
            match std::fs::symlink_metadata(parent) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(AppError::new("C Cleaner Plus 配置路径包含符号链接。"));
                }
                Ok(_) => current = parent.parent(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    current = parent.parent();
                }
                Err(error) => {
                    return Err(AppError::new(format!(
                        "检查 C Cleaner Plus 配置目录失败：{error}"
                    )));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        import_legacy_ccleaner_rule_state, load_default_ccleaner_rules,
        save_default_ccleaner_rule_state, validate_saved_state,
    };

    #[test]
    fn bundled_default_rule_catalog_matches_legacy_count_identity_and_checked_defaults() {
        let rules = load_default_ccleaner_rules().expect("frozen defaults load");
        assert_eq!(rules.len(), 36);
        assert!(rules.iter().all(|rule| !rule.is_custom));
        assert_eq!(rules.iter().filter(|rule| rule.enabled).count(), 8);
        assert_eq!(rules.first().unwrap().name, "用户临时文件");
        assert_eq!(rules.last().unwrap().name, "Delivery Opt");
        assert!(rules.iter().all(|rule| !rule.path.contains('%')));
    }

    #[test]
    fn saved_state_requires_the_supported_version_and_token_shape() {
        assert!(validate_saved_state(&serde_json::json!({
            "version": 2,
            "key_mode": "rule_token",
            "order": [],
            "states": {}
        }))
        .is_ok());
        assert!(validate_saved_state(&serde_json::json!({
            "version": 1,
            "key_mode": "rule_token",
            "order": [],
            "states": {}
        }))
        .is_err());
    }

    #[test]
    fn imports_legacy_name_order_and_enabled_state_for_frozen_rules() {
        let mut rules = load_default_ccleaner_rules().expect("frozen defaults load");
        import_legacy_ccleaner_rule_state(
            &mut rules,
            r#"{"state":{"order":["Delivery Opt","用户临时文件"],"states":{"用户临时文件":false}}}"#.as_bytes(),
        )
        .expect("legacy state imports");

        assert_eq!(rules.first().unwrap().name, "Delivery Opt");
        assert_eq!(rules.get(1).unwrap().name, "用户临时文件");
        assert!(!rules.get(1).unwrap().enabled);
        assert_eq!(rules.len(), 36);
    }

    #[test]
    fn rejects_duplicate_or_replaced_frozen_rules_before_writing_state() {
        let mut rules = load_default_ccleaner_rules().expect("frozen defaults load");
        rules[35] = rules[0].clone();

        assert!(save_default_ccleaner_rule_state(&rules).is_err());
    }
}
