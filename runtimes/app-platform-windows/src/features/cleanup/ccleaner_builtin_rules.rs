use app_core::ccleaner_rules::{
    apply_saved_rule_state, parse_rule_pack, CcleanerRule, RULE_STATE_FILE_VERSION,
    RULE_STATE_KEY_MODE,
};
use app_core::error::AppError;
use std::io::Write;
use std::path::{Path, PathBuf};

const BUILTIN_RULES: &str = include_str!("../../../resources/ccleaner_default_rules.json");
const STATE_FILE_NAME: &str = "ccleaner-default-rule-state.json";
const MAX_STATE_BYTES: u64 = 64 * 1024;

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

pub fn load_default_ccleaner_rules_with_state() -> Result<Vec<CcleanerRule>, AppError> {
    let mut rules = load_default_ccleaner_rules()?;
    let Some(path) = default_rule_state_path() else {
        return Ok(rules);
    };
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(rules),
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 C Cleaner Plus 内置规则状态失败：{error}"
            )));
        }
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_STATE_BYTES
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
    Ok(rules)
}

pub fn load_custom_ccleaner_rules() -> Result<Vec<CcleanerRule>, AppError> {
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") else {
        return Ok(Vec::new());
    };
    let path = PathBuf::from(local_app_data)
        .join("AntiDefender")
        .join("ccleaner-custom-rules.json");
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 必须是绝对路径，无法读取 C Cleaner Plus 自定义规则。",
        ));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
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
    let mut rules = parse_rule_pack(json)?;
    for rule in &mut rules {
        rule.is_custom = true;
    }
    Ok(rules)
}

pub fn default_rule_state_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|path| {
        PathBuf::from(path)
            .join("AntiDefender")
            .join(STATE_FILE_NAME)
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

fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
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
