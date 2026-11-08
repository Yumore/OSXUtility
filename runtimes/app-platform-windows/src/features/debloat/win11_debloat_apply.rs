use app_core::win11_debloat_telemetry_tasks::Win11DebloatTelemetryTaskSnapshot;
use app_core::{
    error::AppError,
    win11_debloat_regfile::{
        build_win11_debloat_capture_plan, Win11DebloatRegistryCapturePlan,
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind,
        Win11DebloatRegistryValue, MAX_WIN11_DEBLOAT_REG_OPERATIONS,
    },
};

use crate::{capture_win11_debloat_registry_snapshots, win11_debloat_restore};

pub const WIN11_DEBLOAT_APPLY_CONFIRMATION: &str = "APPLY-WIN11-DEBLOAT";

#[cfg(windows)]
pub fn restart_windows_explorer() -> Result<(), AppError> {
    use std::process::Command;
    use windows::Win32::System::{
        RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId,
    };

    let windows_dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| AppError::new("无法读取 Windows 系统目录，未重启 Explorer。"))?;
    let taskkill = windows_dir.join("System32").join("taskkill.exe");
    let explorer = windows_dir.join("explorer.exe");
    let mut session_id = 0;
    if !unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session_id) }.as_bool() {
        return Err(AppError::new(
            "无法确定当前 Windows 会话，未重启 Explorer。",
        ));
    }
    let output = crate::run_hidden_output(
        Command::new(&taskkill).args([
            "/F",
            "/IM",
            "explorer.exe",
            "/FI",
            &format!("SESSION eq {session_id}"),
        ]),
        &taskkill,
    )
    .map_err(|error| AppError::new(format!("无法停止 Explorer：{error}")))?;
    let status = output.status;
    if !status.success() {
        return Err(AppError::new(format!(
            "taskkill 退出码 {:?}；未启动新的 Explorer 进程。",
            status.code()
        )));
    }
    Command::new(explorer)
        .spawn()
        .map_err(|error| AppError::new(format!("Explorer 已停止，但重新启动失败：{error}")))?;
    Ok(())
}

#[cfg(not(windows))]
pub fn restart_windows_explorer() -> Result<(), AppError> {
    Err(AppError::new("重启 Explorer 目前仅支持 Windows。"))
}

#[cfg(windows)]
pub fn apply_win11_debloat_registry_operations(
    operations: &[Win11DebloatRegistryOperation],
    create_restore_point: bool,
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<(), AppError> {
    apply_win11_debloat_registry_operations_with_telemetry(
        operations,
        &[],
        None,
        create_restore_point,
        confirmed,
        confirmation_phrase,
    )
}

#[cfg(windows)]
pub fn apply_win11_debloat_registry_operations_with_telemetry(
    operations: &[Win11DebloatRegistryOperation],
    selected_feature_ids: &[String],
    telemetry_task_snapshot: Option<&[Win11DebloatTelemetryTaskSnapshot]>,
    create_restore_point: bool,
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<(), AppError> {
    validate_apply_confirmation(confirmed, confirmation_phrase)?;
    validate_operations(operations)?;
    let disable_telemetry = selected_feature_ids
        .iter()
        .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"));
    let telemetry_task_snapshot = if disable_telemetry {
        let snapshot = telemetry_task_snapshot.ok_or_else(|| {
            AppError::new(
                "DisableTelemetry 备份不含遥测计划任务原始状态；请先创建包含任务快照的新备份。",
            )
        })?;
        crate::ensure_win11_debloat_telemetry_task_states_current(snapshot)?;
        Some(snapshot)
    } else if telemetry_task_snapshot.is_some() {
        return Err(AppError::new(
            "未选择 DisableTelemetry，拒绝使用遥测计划任务快照。",
        ));
    } else {
        None
    };
    if operations.is_empty() && !create_restore_point {
        return Err(AppError::new("当前 Win11Debloat 方案没有注册表操作。"));
    }
    if operations.is_empty() {
        return crate::create_win11_debloat_system_restore_point();
    }
    let plan = build_win11_debloat_capture_plan(operations);
    let rollback = capture_win11_debloat_registry_snapshots(&plan)?;
    if create_restore_point {
        crate::create_win11_debloat_system_restore_point().map_err(|error| {
            AppError::new(format!("创建系统还原点失败；未应用注册表方案：{error}"))
        })?;
    }
    if let Err(apply_error) = apply_operations(operations) {
        match apply_error {
            Win11DebloatApplyOperationError::Write(apply_error) => {
                return match win11_debloat_restore::restore_snapshots(&rollback) {
                    Ok(()) => Err(AppError::new(format!(
                        "Win11Debloat 注册表应用失败；已恢复操作前状态：{apply_error}"
                    ))),
                    Err(rollback_error) => Err(AppError::new(format!(
                        "Win11Debloat 注册表应用失败，且自动回滚未能完全完成。应用错误：{apply_error}；回滚错误：{rollback_error}"
                    ))),
                };
            }
            Win11DebloatApplyOperationError::Readback(readback_error) => {
                return Err(AppError::new(format!(
                    "Win11Debloat 注册表写后读回无法确认；操作可能已部分生效。为避免覆盖其他进程同时修改的注册表值，未自动回滚。请使用操作前备份核对并还原。读回错误：{readback_error}"
                )));
            }
        }
    }
    if let Some(snapshot) = telemetry_task_snapshot {
        if let Err(task_error) = crate::disable_win11_debloat_telemetry_task_states(snapshot) {
            return match win11_debloat_restore::restore_snapshots(&rollback) {
                Ok(()) => Err(AppError::new(format!(
                    "遥测计划任务禁用失败；已将注册表恢复到应用前状态：{task_error}"
                ))),
                Err(registry_rollback_error) => Err(AppError::new(format!(
                    "遥测计划任务禁用失败，任务操作可能仅部分回滚，且注册表自动回滚未完成。任务错误：{task_error}；注册表回滚错误：{registry_rollback_error}"
                ))),
            };
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn apply_win11_debloat_registry_operations(
    _operations: &[Win11DebloatRegistryOperation],
    _create_restore_point: bool,
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<(), AppError> {
    validate_apply_confirmation(confirmed, confirmation_phrase)?;
    Err(AppError::new("Win11Debloat 注册表应用目前仅支持 Windows。"))
}

#[cfg(not(windows))]
pub fn apply_win11_debloat_registry_operations_with_telemetry(
    _operations: &[Win11DebloatRegistryOperation],
    _selected_feature_ids: &[String],
    _telemetry_task_snapshot: Option<&[Win11DebloatTelemetryTaskSnapshot]>,
    _create_restore_point: bool,
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<(), AppError> {
    validate_apply_confirmation(confirmed, confirmation_phrase)?;
    Err(AppError::new("Win11Debloat 注册表应用目前仅支持 Windows。"))
}

fn validate_apply_confirmation(confirmed: bool, confirmation_phrase: &str) -> Result<(), AppError> {
    if !confirmed || confirmation_phrase != WIN11_DEBLOAT_APPLY_CONFIRMATION {
        return Err(AppError::new(
            "应用 Win11Debloat 注册表方案需要勾选确认并输入完整确认短语。",
        ));
    }
    Ok(())
}

fn validate_operations(operations: &[Win11DebloatRegistryOperation]) -> Result<(), AppError> {
    if operations.len() > MAX_WIN11_DEBLOAT_REG_OPERATIONS {
        return Err(AppError::new("Win11Debloat 注册表操作超过数量限制。"));
    }
    for operation in operations {
        let Some((hive, subkey)) = operation.key_path.split_once('\\') else {
            return Err(AppError::new("Win11Debloat 注册表操作路径无效。"));
        };
        if !matches!(
            hive.to_ascii_uppercase().as_str(),
            "HKEY_LOCAL_MACHINE" | "HKEY_CURRENT_USER" | "HKEY_CLASSES_ROOT" | "HKEY_USERS"
        ) || subkey.is_empty()
            || operation.key_path.len() > 2048
            || operation.key_path.contains('\0')
            || operation.key_path.contains('/')
            || operation.key_path.chars().any(char::is_control)
            || subkey
                .split('\\')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return Err(AppError::new("Win11Debloat 注册表操作路径不受支持。"));
        }
        match &operation.kind {
            Win11DebloatRegistryOperationKind::SetValue(_)
            | Win11DebloatRegistryOperationKind::DeleteValue
                if operation.value_name.as_deref().is_some_and(|name| {
                    name.contains('\0')
                        || name.chars().any(char::is_control)
                        || name.encode_utf16().count() > 16_383
                }) =>
            {
                return Err(AppError::new("Win11Debloat 注册表值名称无效。"));
            }
            Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::String(
                value,
            )) if value.contains('\0') || value.encode_utf16().count() > (1024 * 1024 / 2) - 1 => {
                return Err(AppError::new("Win11Debloat 注册表字符串值无效或过长。"));
            }
            Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::Binary(
                value,
            )) if value.len() > 1024 * 1024 => {
                return Err(AppError::new("Win11Debloat 注册表二进制值超过 1 MiB。"));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(windows)]
enum Win11DebloatApplyOperationError {
    Write(AppError),
    Readback(AppError),
}

#[cfg(windows)]
fn apply_operations(
    operations: &[Win11DebloatRegistryOperation],
) -> Result<(), Win11DebloatApplyOperationError> {
    for operation in operations {
        apply_operation(operation).map_err(Win11DebloatApplyOperationError::Write)?;
        verify_operation(operation).map_err(Win11DebloatApplyOperationError::Readback)?;
    }
    Ok(())
}

#[cfg(windows)]
fn verify_operation(operation: &Win11DebloatRegistryOperation) -> Result<(), AppError> {
    use std::collections::BTreeSet;

    let mut value_names = BTreeSet::new();
    if matches!(
        &operation.kind,
        Win11DebloatRegistryOperationKind::DeleteValue
            | Win11DebloatRegistryOperationKind::SetValue(_)
    ) {
        value_names.insert(operation.value_name.clone().unwrap_or_default());
    }
    let plan = Win11DebloatRegistryCapturePlan {
        key_path: operation.key_path.clone(),
        include_subkeys: false,
        capture_all_values: false,
        value_names,
    };
    let snapshots = capture_win11_debloat_registry_snapshots(&[plan])?;
    let snapshot = snapshots
        .first()
        .ok_or_else(|| AppError::new("Win11Debloat 注册表写入后未能读取目标键。"))?;
    let mismatch = || {
        let value_name = operation.value_name.as_deref().unwrap_or_default();
        let target = if value_name.is_empty() {
            operation.key_path.clone()
        } else {
            format!("{}\\{}", operation.key_path, value_name)
        };
        AppError::new(format!(
            "Win11Debloat 注册表写后读回与预期不一致：{target}。"
        ))
    };

    match &operation.kind {
        Win11DebloatRegistryOperationKind::CreateKey if !snapshot.exists => Err(mismatch()),
        Win11DebloatRegistryOperationKind::DeleteKey if snapshot.exists => Err(mismatch()),
        Win11DebloatRegistryOperationKind::DeleteValue => {
            let name = operation.value_name.as_deref().unwrap_or_default();
            let remains = snapshot.exists
                && snapshot
                    .values
                    .iter()
                    .find(|value| value.name.eq_ignore_ascii_case(name))
                    .is_some_and(|value| value.exists);
            if remains {
                Err(mismatch())
            } else {
                Ok(())
            }
        }
        Win11DebloatRegistryOperationKind::SetValue(expected) => {
            let name = operation.value_name.as_deref().unwrap_or_default();
            let actual = snapshot
                .values
                .iter()
                .find(|value| value.name.eq_ignore_ascii_case(name));
            let (expected_kind, expected_data) = match expected {
                Win11DebloatRegistryValue::String(value) => {
                    ("String", serde_json::Value::String(value.clone()))
                }
                Win11DebloatRegistryValue::DWord(value) => {
                    ("DWord", serde_json::Value::from(*value))
                }
                Win11DebloatRegistryValue::Binary(value) => (
                    "Binary",
                    serde_json::Value::Array(
                        value.iter().copied().map(serde_json::Value::from).collect(),
                    ),
                ),
            };
            if !snapshot.exists
                || actual.is_none_or(|actual| {
                    !actual.exists
                        || actual.kind.as_deref() != Some(expected_kind)
                        || actual.data.as_ref() != Some(&expected_data)
                })
            {
                Err(mismatch())
            } else {
                Ok(())
            }
        }
        Win11DebloatRegistryOperationKind::CreateKey
        | Win11DebloatRegistryOperationKind::DeleteKey => Ok(()),
    }
}

#[cfg(windows)]
fn apply_operation(operation: &Win11DebloatRegistryOperation) -> Result<(), AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW,
            RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER,
            HKEY_LOCAL_MACHINE, HKEY_USERS, KEY_SET_VALUE, KEY_WRITE, REG_OPEN_CREATE_OPTIONS,
        },
    };

    let (hive_name, subkey) = operation
        .key_path
        .split_once('\\')
        .ok_or_else(|| AppError::new("Win11Debloat 注册表操作路径无效。"))?;
    let hive = match hive_name.to_ascii_uppercase().as_str() {
        "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        "HKEY_USERS" => HKEY_USERS,
        _ => return Err(AppError::new("Win11Debloat 注册表根键不受支持。")),
    };
    let wide_subkey = subkey.encode_utf16().chain([0]).collect::<Vec<_>>();
    match &operation.kind {
        Win11DebloatRegistryOperationKind::DeleteKey => {
            let tree = unsafe { RegDeleteTreeW(hive, PCWSTR::from_raw(wide_subkey.as_ptr())) };
            if tree.0 != 0 && tree.0 != 2 {
                return Err(registry_error("删除键树失败", &operation.key_path, tree.0));
            }
            let key = unsafe { RegDeleteKeyW(hive, PCWSTR::from_raw(wide_subkey.as_ptr())) };
            if key.0 != 0 && key.0 != 2 {
                return Err(registry_error("删除键失败", &operation.key_path, key.0));
            }
            Ok(())
        }
        Win11DebloatRegistryOperationKind::CreateKey
        | Win11DebloatRegistryOperationKind::SetValue(_) => {
            let mut key = HKEY::default();
            let access = if matches!(
                &operation.kind,
                Win11DebloatRegistryOperationKind::CreateKey
            ) {
                KEY_WRITE
            } else {
                KEY_SET_VALUE
            };
            let status = unsafe {
                RegCreateKeyExW(
                    hive,
                    PCWSTR::from_raw(wide_subkey.as_ptr()),
                    0,
                    PCWSTR::null(),
                    REG_OPEN_CREATE_OPTIONS(0),
                    access,
                    None,
                    &mut key,
                    None,
                )
            };
            if status.0 != 0 {
                return Err(registry_error(
                    "创建或打开键失败",
                    &operation.key_path,
                    status.0,
                ));
            }
            let result = if let Win11DebloatRegistryOperationKind::SetValue(value) = &operation.kind
            {
                let value_name = operation.value_name.as_deref().unwrap_or_default();
                let wide_name = value_name.encode_utf16().chain([0]).collect::<Vec<_>>();
                let (kind, bytes) = encode_value(value);
                let written = unsafe {
                    RegSetValueExW(
                        key,
                        PCWSTR::from_raw(wide_name.as_ptr()),
                        0,
                        kind,
                        Some(&bytes),
                    )
                };
                if written.0 != 0 {
                    Err(registry_error(
                        "写入值失败",
                        &format!("{}\\{}", operation.key_path, value_name),
                        written.0,
                    ))
                } else {
                    Ok(())
                }
            } else {
                Ok(())
            };
            let closed = unsafe { RegCloseKey(key) };
            result.and_then(|()| {
                if closed.0 == 0 {
                    Ok(())
                } else {
                    Err(registry_error(
                        "关闭键句柄失败",
                        &operation.key_path,
                        closed.0,
                    ))
                }
            })
        }
        Win11DebloatRegistryOperationKind::DeleteValue => {
            let mut key = HKEY::default();
            let opened = unsafe {
                RegOpenKeyExW(
                    hive,
                    PCWSTR::from_raw(wide_subkey.as_ptr()),
                    0,
                    KEY_SET_VALUE,
                    &mut key,
                )
            };
            if opened.0 == 2 {
                return Ok(());
            }
            if opened.0 != 0 {
                return Err(registry_error(
                    "打开键以删除值失败",
                    &operation.key_path,
                    opened.0,
                ));
            }
            let value_name = operation.value_name.as_deref().unwrap_or_default();
            let wide_name = value_name.encode_utf16().chain([0]).collect::<Vec<_>>();
            let deleted = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(wide_name.as_ptr())) };
            let closed = unsafe { RegCloseKey(key) };
            if deleted.0 != 0 && deleted.0 != 2 {
                return Err(registry_error(
                    "删除值失败",
                    &format!("{}\\{}", operation.key_path, value_name),
                    deleted.0,
                ));
            }
            if closed.0 != 0 {
                return Err(registry_error(
                    "关闭键句柄失败",
                    &operation.key_path,
                    closed.0,
                ));
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
fn encode_value(
    value: &Win11DebloatRegistryValue,
) -> (windows::Win32::System::Registry::REG_VALUE_TYPE, Vec<u8>) {
    use windows::Win32::System::Registry::{REG_BINARY, REG_DWORD, REG_SZ};
    match value {
        Win11DebloatRegistryValue::String(value) => {
            let units = value.encode_utf16().chain([0]);
            (REG_SZ, units.flat_map(u16::to_le_bytes).collect())
        }
        Win11DebloatRegistryValue::DWord(value) => (REG_DWORD, value.to_le_bytes().to_vec()),
        Win11DebloatRegistryValue::Binary(value) => (REG_BINARY, value.clone()),
    }
}

#[cfg(windows)]
fn registry_error(action: &str, path: &str, code: u32) -> AppError {
    AppError::new(format!("Win11Debloat {action}：{path}（Win32 {code}）。"))
}

#[cfg(test)]
mod tests {
    use super::{
        validate_apply_confirmation, validate_operations, WIN11_DEBLOAT_APPLY_CONFIRMATION,
    };
    use app_core::win11_debloat_regfile::{
        Win11DebloatRegistryOperation, Win11DebloatRegistryOperationKind, Win11DebloatRegistryValue,
    };

    #[test]
    fn registry_apply_validation_rejects_unsafe_paths_and_value_names() {
        for path in [
            "HKEY_USERS\\S-1-5\\..\\Software",
            "HKEY_CURRENT_CONFIG\\Software\\Example",
            "HKEY_LOCAL_MACHINE\\Software//Example",
        ] {
            let operation = Win11DebloatRegistryOperation {
                key_path: path.to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::CreateKey,
            };
            assert!(validate_operations(&[operation]).is_err());
        }
        let invalid_value = Win11DebloatRegistryOperation {
            key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            value_name: Some("Bad\nName".to_owned()),
            kind: Win11DebloatRegistryOperationKind::DeleteValue,
        };
        assert!(validate_operations(&[invalid_value]).is_err());
    }

    #[test]
    fn registry_apply_validation_accepts_supported_operations_and_default_values() {
        let operations = vec![
            Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::SetValue(
                    app_core::win11_debloat_regfile::Win11DebloatRegistryValue::String(
                        "value".to_owned(),
                    ),
                ),
            },
            Win11DebloatRegistryOperation {
                key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
                value_name: None,
                kind: Win11DebloatRegistryOperationKind::DeleteValue,
            },
        ];
        assert!(validate_operations(&operations).is_ok());
    }

    #[test]
    fn registry_apply_requires_explicit_confirmation_and_exact_phrase() {
        assert!(validate_apply_confirmation(false, WIN11_DEBLOAT_APPLY_CONFIRMATION).is_err());
        assert!(validate_apply_confirmation(true, "APPLY-WIN11-DEBLOAT ").is_err());
        assert!(validate_apply_confirmation(true, WIN11_DEBLOAT_APPLY_CONFIRMATION).is_ok());
    }

    #[test]
    fn registry_apply_string_limit_includes_the_required_terminator() {
        let operation = |value: String| Win11DebloatRegistryOperation {
            key_path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            value_name: None,
            kind: Win11DebloatRegistryOperationKind::SetValue(Win11DebloatRegistryValue::String(
                value,
            )),
        };
        assert!(validate_operations(&[operation("a".repeat(512 * 1024 - 1))]).is_ok());
        assert!(validate_operations(&[operation("a".repeat(512 * 1024))]).is_err());
    }
}
