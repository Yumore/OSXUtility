use crate::windows_platform::WindowsPlatform;
use app_core::error::AppError;
use app_core::platform::PlatformInfo;
use app_core::win11_upgrade_compatibility::{
    Win11CompatibilityOutcome, Win11CompatibilityPreflight, Win11CompatibilityStatus,
    Win11UpgradeCompatibilityProvider,
};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const REGISTRY_PATH: &str = "SYSTEM\\Setup\\MoSetup";
const REGISTRY_DISPLAY_PATH: &str = "HKLM\\SYSTEM\\Setup\\MoSetup";
const VALUE_NAME: &str = "AllowUpgradesWithUnsupportedTPMOrCPU";
const APPLIED_VALUE: u32 = 1;
const LEGACY_UPGRADE_TARGET_PATH: &str = r"C:\$WINDOWS.~BT\Sources\AppraiserRes.dll";
const LEGACY_BACKUP_FILE_NAME: &str = "AppraiserRes.dll.original";
const JOURNAL_RELATIVE_PATH: &str = "runtimes\\quarantine\\win11Update";
const OPERATION_TYPE: &str = "MoSetupTpmBypass";

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsWin11UpgradeCompatibility;

impl Win11UpgradeCompatibilityProvider for WindowsWin11UpgradeCompatibility {
    fn preflight(&self) -> Result<Win11CompatibilityPreflight, AppError> {
        let registry = read_compatibility_registry_state()?;
        let is_administrator = WindowsPlatform
            .snapshot()
            .map_err(|error| AppError::new(error.to_string()))?
            .elevated;
        Ok(Win11CompatibilityPreflight {
            is_administrator,
            registry_path: REGISTRY_DISPLAY_PATH.to_owned(),
            value_name: VALUE_NAME.to_owned(),
            key_exists: registry.key_exists,
            value_exists: registry.value_exists,
            value_kind: registry.value_kind,
            value: registry.value,
        })
    }

    fn apply(&self) -> Result<Win11CompatibilityOutcome, AppError> {
        ensure_administrator()?;
        let original = read_compatibility_registry_state()?;
        if original.value_exists
            && (original.value_kind != Some(REG_DWORD) || original.value.is_none())
        {
            return Err(AppError::new(format!(
                "现有注册表值类型不是 REG_DWORD（type={:?}），未修改系统。",
                original.value_kind
            )));
        }

        let run_id = create_run_id()?;
        let journal_path = write_journal(&run_id, &original)?;
        let current_before_write = read_compatibility_registry_state()?;
        if !matches_exact_snapshot(&current_before_write, &original) {
            return Err(AppError::new(format!(
                "兼容注册表状态在预检后发生变化，拒绝覆盖；回退记录：{}",
                journal_path.display()
            )));
        }
        if let Err(error) = write_compatibility_value(APPLIED_VALUE) {
            return Err(AppError::new(format_failed_apply_rollback(
                &error.to_string(),
                auto_restore_if_still_applied(
                    &original,
                    read_compatibility_registry_state(),
                    restore_registry_state,
                    read_compatibility_registry_state,
                ),
                &journal_path,
            )));
        }

        let applied = read_compatibility_registry_state();
        match applied {
            Ok(state) if is_applied(&state) => {}
            Ok(_) => {
                return Err(AppError::new(format!(
                    "Windows 11 兼容项回读验证失败：当前注册表值已不是本工具写入的值，为保护外部更改未执行自动回滚；回退记录：{}",
                    journal_path.display()
                )));
            }
            Err(error) => {
                return Err(AppError::new(format_failed_apply_rollback(
                    &format!("Windows 11 兼容项回读失败：{error}"),
                    auto_restore_if_still_applied(
                        &original,
                        read_compatibility_registry_state(),
                        restore_registry_state,
                        read_compatibility_registry_state,
                    ),
                    &journal_path,
                )));
            }
        }

        if open_windows_update_settings() {
            Ok(Win11CompatibilityOutcome {
                status: Win11CompatibilityStatus::Success,
                run_id: Some(run_id),
                journal_path: Some(journal_path.display().to_string()),
                message: "兼容注册表项已写入并验证；已打开 Windows Update。升级需由用户在系统设置中继续。".to_owned(),
            })
        } else {
            Ok(Win11CompatibilityOutcome {
                status: Win11CompatibilityStatus::Partial,
                run_id: Some(run_id),
                journal_path: Some(journal_path.display().to_string()),
                message: "兼容注册表项已写入并验证，但无法打开 Windows Update；可手动打开设置继续，或使用回退记录还原。".to_owned(),
            })
        }
    }

    fn revert(&self, run_id: &str) -> Result<Win11CompatibilityOutcome, AppError> {
        ensure_administrator()?;
        validate_run_id(run_id)?;
        let journal_path = journal_path(run_id)?;
        reject_reparse_file(&journal_path)?;
        let journal = read_journal(&journal_path)?;
        match journal_field(&journal, "operationType", "OperationType") {
            Some(serde_json::Value::String(operation_type)) if operation_type == OPERATION_TYPE => {
                validate_journal_identity(&journal, run_id)?;
            }
            Some(_) => {
                return Err(AppError::new("回退记录的操作类型不受支持。"));
            }
            None => {
                let restored = restore_legacy_upgrade_file(
                    &journal,
                    &journal_path,
                    run_id,
                    Path::new(LEGACY_UPGRADE_TARGET_PATH),
                )?;
                return Ok(Win11CompatibilityOutcome {
                    status: Win11CompatibilityStatus::Success,
                    run_id: Some(run_id.to_owned()),
                    journal_path: Some(journal_path.display().to_string()),
                    message: format!(
                        "早期 Windows 11 升级兼容文件已从校验过的备份恢复：{}",
                        restored.display()
                    ),
                });
            }
        }
        let current = read_compatibility_registry_state()?;
        if !is_applied(&current) {
            return Err(AppError::new(
                "兼容注册表项已被外部修改或删除；为保护该更改，拒绝覆盖。",
            ));
        }

        let original = registry_snapshot_from_journal(&journal)?;
        restore_registry_state(&original)?;
        let restored = read_compatibility_registry_state()?;
        if !matches_restored_state(&restored, &original) {
            return Err(AppError::new(
                "注册表回退后状态与记录不一致；请检查系统注册表。",
            ));
        }
        let left_empty_key = !original.key_exists && restored.key_exists;
        Ok(Win11CompatibilityOutcome {
            status: if left_empty_key {
                Win11CompatibilityStatus::Partial
            } else {
                Win11CompatibilityStatus::Success
            },
            run_id: Some(run_id.to_owned()),
            journal_path: Some(journal_path.display().to_string()),
            message: if left_empty_key {
                "注册表值已还原；键中出现了其他值，因此保留该键以避免删除外部数据。".to_owned()
            } else {
                "原始 Windows 11 兼容注册表状态已还原并验证。".to_owned()
            },
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RegistryState {
    key_exists: bool,
    value_exists: bool,
    value_kind: Option<u32>,
    value: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AutoRestoreOutcome {
    Restored,
    RestoredWithKeyPreserved,
    AlreadyOriginal,
    ChangedExternally,
}

const REG_DWORD: u32 = 4;

fn ensure_administrator() -> Result<(), AppError> {
    let snapshot = WindowsPlatform
        .snapshot()
        .map_err(|error| AppError::new(error.to_string()))?;
    if snapshot.elevated {
        Ok(())
    } else {
        Err(AppError::new(
            "设置或回退 Windows 11 兼容项需要管理员权限。",
        ))
    }
}

#[cfg(windows)]
fn read_compatibility_registry_state() -> Result<RegistryState, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_VALUE_TYPE,
    };

    let subkey = to_wide(REGISTRY_PATH);
    let value_name = to_wide(VALUE_NAME);
    let mut key = HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 == 2 {
        return Ok(RegistryState {
            key_exists: false,
            value_exists: false,
            value_kind: None,
            value: None,
        });
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Windows 11 兼容注册表键失败：{}",
            status.0
        )));
    }

    let mut value_kind = REG_VALUE_TYPE::default();
    let mut byte_count = 0u32;
    let query_size = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_kind),
            None,
            Some(&mut byte_count),
        )
    };
    if query_size.0 == 2 {
        unsafe { RegCloseKey(key) };
        return Ok(RegistryState {
            key_exists: true,
            value_exists: false,
            value_kind: None,
            value: None,
        });
    }
    if query_size.0 != 0 {
        unsafe { RegCloseKey(key) };
        return Err(AppError::new(format!(
            "读取 Windows 11 兼容注册表值失败：{}",
            query_size.0
        )));
    }
    if value_kind.0 != REG_DWORD || byte_count != std::mem::size_of::<u32>() as u32 {
        unsafe { RegCloseKey(key) };
        return Ok(RegistryState {
            key_exists: true,
            value_exists: true,
            value_kind: Some(value_kind.0),
            value: None,
        });
    }

    let mut bytes = [0u8; 4];
    let query = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    unsafe { RegCloseKey(key) };
    if query.0 != 0 || byte_count != bytes.len() as u32 {
        return Err(AppError::new(format!(
            "读取 Windows 11 兼容注册表数据失败：{}",
            query.0
        )));
    }
    Ok(RegistryState {
        key_exists: true,
        value_exists: true,
        value_kind: Some(REG_DWORD),
        value: Some(u32::from_le_bytes(bytes)),
    })
}

#[cfg(not(windows))]
fn read_compatibility_registry_state() -> Result<RegistryState, AppError> {
    Err(AppError::new("Windows 11 兼容项仅支持 Windows。"))
}

#[cfg(windows)]
fn write_compatibility_value(value: u32) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE,
        REG_OPEN_CREATE_OPTIONS, REG_VALUE_TYPE,
    };

    let subkey = to_wide(REGISTRY_PATH);
    let value_name = to_wide(VALUE_NAME);
    let mut key = HKEY(0);
    let open = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if open.0 != 0 {
        return Err(AppError::new(format!(
            "打开 Windows 11 兼容注册表键失败：{}",
            open.0
        )));
    }
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            0,
            REG_VALUE_TYPE(REG_DWORD),
            Some(&bytes),
        )
    };
    unsafe { RegCloseKey(key) };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "写入 Windows 11 兼容注册表值失败：{}",
            status.0
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn write_compatibility_value(_value: u32) -> Result<(), AppError> {
    Err(AppError::new("Windows 11 兼容项仅支持 Windows。"))
}

#[cfg(windows)]
fn delete_compatibility_value(delete_key_if_empty: bool) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE,
        KEY_WRITE,
    };

    let subkey = to_wide(REGISTRY_PATH);
    let value_name = to_wide(VALUE_NAME);
    let mut key = HKEY(0);
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut key,
        )
    };
    if open.0 == 2 {
        return Ok(());
    }
    if open.0 != 0 {
        return Err(AppError::new(format!(
            "打开 Windows 11 兼容注册表键进行回退失败：{}",
            open.0
        )));
    }
    let delete = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(value_name.as_ptr())) };
    unsafe { RegCloseKey(key) };
    if delete.0 != 0 && delete.0 != 2 {
        return Err(AppError::new(format!(
            "删除 Windows 11 兼容注册表值失败：{}",
            delete.0
        )));
    }
    if delete_key_if_empty {
        let status =
            unsafe { RegDeleteKeyW(HKEY_LOCAL_MACHINE, PCWSTR::from_raw(subkey.as_ptr())) };
        if status.0 != 0 && status.0 != 2 && status.0 != 5 && status.0 != 145 {
            return Err(AppError::new(format!(
                "删除新建的空兼容注册表键失败：{}",
                status.0
            )));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn delete_compatibility_value(_delete_key_if_empty: bool) -> Result<(), AppError> {
    Err(AppError::new("Windows 11 兼容项仅支持 Windows。"))
}

fn restore_registry_state(original: &RegistryState) -> Result<(), AppError> {
    if original.value_exists {
        let value = original
            .value
            .ok_or_else(|| AppError::new("回退记录缺少原 REG_DWORD 值。"))?;
        write_compatibility_value(value)
    } else {
        delete_compatibility_value(!original.key_exists)
    }
}

fn auto_restore_if_still_applied(
    original: &RegistryState,
    observed: Result<RegistryState, AppError>,
    restore: impl FnOnce(&RegistryState) -> Result<(), AppError>,
    read_back: impl FnOnce() -> Result<RegistryState, AppError>,
) -> Result<AutoRestoreOutcome, AppError> {
    let current = observed?;
    if !is_applied(&current) {
        return Ok(if matches_exact_snapshot(&current, original) {
            AutoRestoreOutcome::AlreadyOriginal
        } else {
            AutoRestoreOutcome::ChangedExternally
        });
    }

    restore(original)?;
    let restored = read_back()?;
    if !matches_restored_state(&restored, original) {
        return Err(AppError::new("自动回滚后注册表状态与原状态不匹配。"));
    }
    Ok(if !original.key_exists && restored.key_exists {
        AutoRestoreOutcome::RestoredWithKeyPreserved
    } else {
        AutoRestoreOutcome::Restored
    })
}

fn format_failed_apply_rollback(
    failure: &str,
    rollback: Result<AutoRestoreOutcome, AppError>,
    journal_path: &Path,
) -> String {
    let rollback_message = match rollback {
        Ok(AutoRestoreOutcome::Restored) => "；已按回退记录恢复并验证注册表状态".to_owned(),
        Ok(AutoRestoreOutcome::RestoredWithKeyPreserved) => {
            "；已恢复并验证注册表值；原先不存在的键仍存在，因此予以保留".to_owned()
        }
        Ok(AutoRestoreOutcome::AlreadyOriginal) => "；注册表仍与操作前一致，无需回滚".to_owned(),
        Ok(AutoRestoreOutcome::ChangedExternally) => {
            "；注册表状态已变化，为保护外部更改未执行自动回滚".to_owned()
        }
        Err(error) => format!("；未能安全完成自动回滚：{error}"),
    };
    format!(
        "{failure}{rollback_message}；回退记录：{}",
        journal_path.display()
    )
}

fn is_applied(state: &RegistryState) -> bool {
    state.value_exists && state.value_kind == Some(REG_DWORD) && state.value == Some(APPLIED_VALUE)
}

fn matches_exact_snapshot(current: &RegistryState, original: &RegistryState) -> bool {
    current.value_exists == original.value_exists
        && current.value_kind == original.value_kind
        && current.value == original.value
        && current.key_exists == original.key_exists
}

fn matches_restored_state(current: &RegistryState, original: &RegistryState) -> bool {
    current.value_exists == original.value_exists
        && current.value_kind == original.value_kind
        && current.value == original.value
        && (!original.key_exists || current.key_exists)
}

fn create_run_id() -> Result<String, AppError> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| AppError::new(format!("生成操作编号失败：{error}")))?
        .as_nanos();
    Ok(format!("{:x}-{:x}", timestamp, std::process::id()))
}

fn validate_run_id(run_id: &str) -> Result<(), AppError> {
    if run_id.is_empty()
        || run_id.len() > 80
        || !run_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return Err(AppError::new("操作编号包含无效字符。"));
    }
    Ok(())
}

fn write_journal(run_id: &str, original: &RegistryState) -> Result<PathBuf, AppError> {
    validate_run_id(run_id)?;
    let run_root = create_run_root(run_id)?;
    let path = run_root.join("Operation.json");
    let value = serde_json::json!({
        "OperationType": OPERATION_TYPE,
        "RunId": run_id,
        "RegistryPath": REGISTRY_DISPLAY_PATH,
        "ValueName": VALUE_NAME,
        "OriginalKeyExists": original.key_exists,
        "OriginalValueExists": original.value_exists,
        "OriginalValueKind": original.value_kind.map(|_| "DWord"),
        "OriginalValue": original.value,
        "AppliedValue": APPLIED_VALUE,
    });
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| AppError::new(format!("序列化兼容项回退记录失败：{error}")))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| AppError::new(format!("创建兼容项回退记录失败：{error}")))?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| AppError::new(format!("写入兼容项回退记录失败：{error}")))?;
    let mut permissions = file
        .metadata()
        .map_err(|error| AppError::new(format!("读取兼容项回退记录权限失败：{error}")))?
        .permissions();
    permissions.set_readonly(true);
    file.set_permissions(permissions)
        .map_err(|error| AppError::new(format!("保护兼容项回退记录失败：{error}")))?;
    Ok(path)
}

fn create_run_root(run_id: &str) -> Result<PathBuf, AppError> {
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取程序路径失败：{error}")))?;
    let root = executable
        .parent()
        .ok_or_else(|| AppError::new("程序目录不可用，无法保存回退记录。"))?;
    let mut path = root.to_path_buf();
    for component in ["runtimes", "quarantine", "win11Update"] {
        path.push(component);
        ensure_plain_directory(&path)?;
    }
    path.push(run_id);
    fs::create_dir(&path)
        .map_err(|error| AppError::new(format!("创建操作回退目录失败：{error}")))?;
    Ok(path)
}

fn ensure_plain_directory(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
                return Err(AppError::new(format!(
                    "回退记录目录是重解析点，拒绝写入：{}",
                    path.display()
                )));
            }
            if !metadata.is_dir() {
                return Err(AppError::new(format!(
                    "回退记录路径不是目录：{}",
                    path.display()
                )));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => fs::create_dir(path)
            .map_err(|error| AppError::new(format!("创建回退记录目录失败：{error}"))),
        Err(error) => Err(AppError::new(format!("读取回退记录目录失败：{error}"))),
    }
}

fn reject_reparse_file(path: &Path) -> Result<(), AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取兼容项回退记录失败：{error}")))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
        return Err(AppError::new("兼容项回退记录不是普通文件。"));
    }
    if metadata.len() > 64 * 1024 {
        return Err(AppError::new("兼容项回退记录超过大小限制。"));
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn journal_path(run_id: &str) -> Result<PathBuf, AppError> {
    validate_run_id(run_id)?;
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取程序路径失败：{error}")))?;
    let root = executable
        .parent()
        .ok_or_else(|| AppError::new("程序目录不可用，无法读取回退记录。"))?;
    let mut directory = root.to_path_buf();
    for component in JOURNAL_RELATIVE_PATH
        .split('\\')
        .chain(std::iter::once(run_id))
    {
        directory.push(component);
        let metadata = fs::symlink_metadata(&directory)
            .map_err(|error| AppError::new(format!("读取兼容项回退目录失败：{error}")))?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
            return Err(AppError::new("兼容项回退目录不是安全的普通目录。"));
        }
    }
    Ok(directory.join("Operation.json"))
}

fn read_journal(path: &Path) -> Result<serde_json::Value, AppError> {
    let bytes = fs::read(path)
        .map_err(|error| AppError::new(format!("读取兼容项回退记录失败：{error}")))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("兼容项回退记录格式无效：{error}")))
}

fn validate_journal_identity(
    value: &serde_json::Value,
    expected_run_id: &str,
) -> Result<(), AppError> {
    let string_field =
        |camel, pascal| journal_field(value, camel, pascal).and_then(serde_json::Value::as_str);
    if string_field("operationType", "OperationType") != Some(OPERATION_TYPE)
        || string_field("runId", "RunId") != Some(expected_run_id)
        || string_field("registryPath", "RegistryPath") != Some(REGISTRY_DISPLAY_PATH)
        || string_field("valueName", "ValueName") != Some(VALUE_NAME)
        || journal_field(value, "appliedValue", "AppliedValue").and_then(serde_json::Value::as_u64)
            != Some(u64::from(APPLIED_VALUE))
    {
        return Err(AppError::new(
            "回退记录目标或操作类型不匹配，拒绝修改注册表。",
        ));
    }
    Ok(())
}

fn journal_field<'a>(
    value: &'a serde_json::Value,
    camel_case: &str,
    pascal_case: &str,
) -> Option<&'a serde_json::Value> {
    value.get(camel_case).or_else(|| value.get(pascal_case))
}

struct LegacyUpgradeFileJournal {
    target_path: PathBuf,
    backup_path: PathBuf,
    original_hash: String,
    original_read_only: bool,
}

fn parse_legacy_upgrade_file_journal(
    value: &serde_json::Value,
    expected_run_id: &str,
    journal_path: &Path,
    allowed_target_path: &Path,
) -> Result<LegacyUpgradeFileJournal, AppError> {
    if let Some(run_id) = journal_field(value, "runId", "RunId") {
        if run_id.as_str() != Some(expected_run_id) {
            return Err(AppError::new("早期兼容文件回退记录的操作编号不匹配。"));
        }
    }

    let target_path = required_journal_path(value, "targetPath", "TargetPath")?;
    if !same_windows_path(&target_path, allowed_target_path) {
        return Err(AppError::new(
            "早期兼容文件回退记录的目标不属于允许的升级文件。",
        ));
    }

    let backup_path = required_journal_path(value, "backupPath", "BackupPath")?;
    let run_directory = journal_path
        .parent()
        .ok_or_else(|| AppError::new("早期兼容文件回退记录目录不可用。"))?;
    let expected_backup_path = run_directory.join(LEGACY_BACKUP_FILE_NAME);
    if !same_windows_path(&backup_path, &expected_backup_path) {
        return Err(AppError::new("早期兼容文件备份不在该操作的回退目录中。"));
    }

    let original_hash = journal_field(value, "originalHash", "OriginalHash")
        .and_then(serde_json::Value::as_str)
        .filter(|hash| is_sha256_digest(hash))
        .ok_or_else(|| AppError::new("早期兼容文件回退记录缺少有效的原文件 SHA-256。"))?
        .to_owned();
    if let Some(backup_hash) = journal_field(value, "backupHash", "BackupHash") {
        let Some(backup_hash) = backup_hash.as_str() else {
            return Err(AppError::new("早期兼容文件回退记录中的备份哈希格式无效。"));
        };
        if !is_sha256_digest(backup_hash) || !backup_hash.eq_ignore_ascii_case(&original_hash) {
            return Err(AppError::new("早期兼容文件回退记录中的备份哈希不匹配。"));
        }
    }
    let original_read_only = journal_field(value, "originalReadOnly", "OriginalReadOnly")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| AppError::new("早期兼容文件回退记录缺少原只读属性。"))?;

    Ok(LegacyUpgradeFileJournal {
        target_path,
        backup_path,
        original_hash,
        original_read_only,
    })
}

fn restore_legacy_upgrade_file(
    value: &serde_json::Value,
    journal_path: &Path,
    expected_run_id: &str,
    allowed_target_path: &Path,
) -> Result<PathBuf, AppError> {
    let journal = parse_legacy_upgrade_file_journal(
        value,
        expected_run_id,
        journal_path,
        allowed_target_path,
    )?;
    let target_metadata = regular_non_reparse_metadata(&journal.target_path, "升级目标文件")?;
    if target_metadata.len() != 0 {
        return Err(AppError::new(
            "升级目标文件已被工具外部修改；仅允许恢复到仍为空的目标文件。",
        ));
    }
    regular_non_reparse_metadata(&journal.backup_path, "早期兼容文件备份")?;
    let backup_hash = crate::sha256_file(&journal.backup_path)?;
    if !backup_hash.eq_ignore_ascii_case(&journal.original_hash) {
        return Err(AppError::new("早期兼容文件备份与原文件 SHA-256 不匹配。"));
    }

    let target_metadata = regular_non_reparse_metadata(&journal.target_path, "升级目标文件")?;
    if target_metadata.len() != 0 {
        return Err(AppError::new(
            "升级目标文件在校验备份期间发生变化；拒绝覆盖。",
        ));
    }
    set_file_read_only(&journal.target_path, false)?;
    if let Err(error) = fs::copy(&journal.backup_path, &journal.target_path) {
        let _ = set_file_read_only(&journal.target_path, journal.original_read_only);
        return Err(AppError::new(format!("恢复早期兼容文件失败：{error}")));
    }
    set_file_read_only(&journal.target_path, journal.original_read_only)?;
    let restored_hash = crate::sha256_file(&journal.target_path)?;
    if !restored_hash.eq_ignore_ascii_case(&journal.original_hash) {
        return Err(AppError::new(
            "早期兼容文件恢复后的 SHA-256 与原文件不匹配。",
        ));
    }
    Ok(journal.target_path)
}

fn required_journal_path(
    value: &serde_json::Value,
    camel_case: &str,
    pascal_case: &str,
) -> Result<PathBuf, AppError> {
    journal_field(value, camel_case, pascal_case)
        .and_then(serde_json::Value::as_str)
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("早期兼容文件回退记录缺少目标或备份路径。"))
}

fn same_windows_path(left: &Path, right: &Path) -> bool {
    let normalize = |path: &Path| {
        path.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    normalize(left) == normalize(right)
}

fn is_sha256_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn regular_non_reparse_metadata(path: &Path, label: &str) -> Result<fs::Metadata, AppError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取{label}失败：{error}")))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
        return Err(AppError::new(format!("{label}不是安全的普通文件。")));
    }
    Ok(metadata)
}

fn set_file_read_only(path: &Path, read_only: bool) -> Result<(), AppError> {
    let metadata = regular_non_reparse_metadata(path, "升级目标文件")?;
    let mut permissions = metadata.permissions();
    permissions.set_readonly(read_only);
    fs::set_permissions(path, permissions)
        .map_err(|error| AppError::new(format!("设置升级目标文件只读属性失败：{error}")))
}

fn registry_snapshot_from_journal(value: &serde_json::Value) -> Result<RegistryState, AppError> {
    let key_exists = journal_field(value, "originalKeyExists", "OriginalKeyExists")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| AppError::new("回退记录缺少原键状态。"))?;
    let value_exists = journal_field(value, "originalValueExists", "OriginalValueExists")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| AppError::new("回退记录缺少原值状态。"))?;
    let value_kind = match journal_field(value, "originalValueKind", "OriginalValueKind") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(kind)) if kind.eq_ignore_ascii_case("dword") => {
            Some(REG_DWORD)
        }
        Some(kind) => Some(
            u32::try_from(
                kind.as_u64()
                    .ok_or_else(|| AppError::new("回退记录的注册表类型无效。"))?,
            )
            .map_err(|_| AppError::new("回退记录的注册表类型超出范围。"))?,
        ),
    };
    let original_value = journal_field(value, "originalValue", "OriginalValue")
        .filter(|value| !value.is_null())
        .and_then(serde_json::Value::as_u64)
        .map(u32::try_from)
        .transpose()
        .map_err(|_| AppError::new("回退记录的原注册表值超出 DWORD 范围。"))?;
    if value_exists && (value_kind != Some(REG_DWORD) || original_value.is_none()) {
        return Err(AppError::new("回退记录中的原 REG_DWORD 值无效。"));
    }
    if value_exists && !key_exists {
        return Err(AppError::new("回退记录中的原值不存在对应注册表键。"));
    }
    if !value_exists && (value_kind.is_some() || original_value.is_some()) {
        return Err(AppError::new("回退记录的空原值状态包含意外数据。"));
    }
    Ok(RegistryState {
        key_exists,
        value_exists,
        value_kind,
        value: original_value,
    })
}

#[cfg(windows)]
fn open_windows_update_settings() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let operation = to_wide("open");
    let uri = to_wide("ms-settings:windowsupdate");
    unsafe {
        ShellExecuteW(
            None,
            PCWSTR::from_raw(operation.as_ptr()),
            PCWSTR::from_raw(uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
        .0 as isize
            > 32
    }
}

#[cfg(not(windows))]
fn open_windows_update_settings() -> bool {
    false
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{
        auto_restore_if_still_applied, format_failed_apply_rollback, is_applied,
        matches_exact_snapshot, matches_restored_state, parse_legacy_upgrade_file_journal,
        registry_snapshot_from_journal, restore_legacy_upgrade_file, set_file_read_only,
        validate_journal_identity, validate_run_id, AutoRestoreOutcome, RegistryState,
        APPLIED_VALUE, LEGACY_BACKUP_FILE_NAME, OPERATION_TYPE, REGISTRY_DISPLAY_PATH, REG_DWORD,
        VALUE_NAME,
    };
    use app_core::error::AppError;
    use std::cell::Cell;
    use std::fs;
    use std::path::Path;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn absent_registry_state() -> RegistryState {
        RegistryState {
            key_exists: false,
            value_exists: false,
            value_kind: None,
            value: None,
        }
    }

    fn dword_registry_state(value: u32) -> RegistryState {
        RegistryState {
            key_exists: true,
            value_exists: true,
            value_kind: Some(REG_DWORD),
            value: Some(value),
        }
    }

    fn temporary_directory() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "antidefender-win11-compat-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create isolated test directory");
        path
    }

    fn legacy_file_journal(
        run_id: &str,
        target_path: &Path,
        backup_path: &Path,
        hash: &str,
        original_read_only: bool,
    ) -> serde_json::Value {
        serde_json::json!({
            "RunId": run_id,
            "TargetPath": target_path.to_string_lossy().to_string(),
            "BackupPath": backup_path.to_string_lossy().to_string(),
            "OriginalHash": hash,
            "BackupHash": hash,
            "OriginalReadOnly": original_read_only
        })
    }

    #[test]
    fn rejects_path_traversal_in_compatibility_run_ids() {
        assert!(validate_run_id("20261022-1234").is_ok());
        assert!(validate_run_id("../outside").is_err());
        assert!(validate_run_id("with space").is_err());
    }

    #[test]
    fn validates_journal_registry_state_before_any_restore() {
        let valid = serde_json::json!({
            "originalKeyExists": true,
            "originalValueExists": true,
            "originalValueKind": REG_DWORD,
            "originalValue": 0
        });
        assert!(registry_snapshot_from_journal(&valid).is_ok());

        let invalid = serde_json::json!({
            "originalKeyExists": false,
            "originalValueExists": true,
            "originalValueKind": 1,
            "originalValue": 7
        });
        assert!(registry_snapshot_from_journal(&invalid).is_err());
    }

    #[test]
    fn reads_legacy_powershell_pascal_case_journal() {
        let legacy = serde_json::json!({
            "OperationType": OPERATION_TYPE,
            "RunId": "20261022-1234",
            "RegistryPath": REGISTRY_DISPLAY_PATH,
            "ValueName": VALUE_NAME,
            "OriginalKeyExists": true,
            "OriginalValueExists": true,
            "OriginalValueKind": "DWord",
            "OriginalValue": 0,
            "AppliedValue": APPLIED_VALUE
        });
        let state = registry_snapshot_from_journal(&legacy).unwrap();
        validate_journal_identity(&legacy, "20261022-1234").unwrap();
        assert_eq!(state.value_kind, Some(REG_DWORD));
        assert_eq!(state.value, Some(0));
    }

    #[test]
    fn reads_rust_camel_case_journal_for_backwards_compatibility() {
        let rust = serde_json::json!({
            "operationType": OPERATION_TYPE,
            "runId": "20261022-1234",
            "registryPath": REGISTRY_DISPLAY_PATH,
            "valueName": VALUE_NAME,
            "originalKeyExists": true,
            "originalValueExists": true,
            "originalValueKind": REG_DWORD,
            "originalValue": 0,
            "appliedValue": APPLIED_VALUE
        });
        let state = registry_snapshot_from_journal(&rust).unwrap();
        validate_journal_identity(&rust, "20261022-1234").unwrap();
        assert_eq!(state.value_kind, Some(REG_DWORD));
        assert_eq!(state.value, Some(0));
    }

    #[test]
    fn detects_external_registry_changes_instead_of_overwriting_them() {
        let original = RegistryState {
            key_exists: false,
            value_exists: false,
            value_kind: None,
            value: None,
        };
        let applied = RegistryState {
            key_exists: true,
            value_exists: true,
            value_kind: Some(REG_DWORD),
            value: Some(1),
        };
        let changed = RegistryState {
            value: Some(0),
            ..applied
        };
        assert!(is_applied(&RegistryState {
            key_exists: true,
            value_exists: true,
            value_kind: Some(REG_DWORD),
            value: Some(1),
        }));
        assert!(!matches_restored_state(&changed, &original));
        let created_empty_key = RegistryState {
            key_exists: true,
            value_exists: false,
            value_kind: None,
            value: None,
        };
        assert!(matches_restored_state(&created_empty_key, &original));
        assert!(!matches_exact_snapshot(&created_empty_key, &original));
    }

    #[test]
    fn automatic_rollback_preserves_a_changed_external_registry_value() {
        let original = absent_registry_state();
        let restore_called = Cell::new(false);
        let read_back_called = Cell::new(false);

        let result = auto_restore_if_still_applied(
            &original,
            Ok(dword_registry_state(0)),
            |_| {
                restore_called.set(true);
                Ok(())
            },
            || {
                read_back_called.set(true);
                Ok(original.clone())
            },
        )
        .unwrap();

        assert_eq!(result, AutoRestoreOutcome::ChangedExternally);
        assert!(!restore_called.get());
        assert!(!read_back_called.get());
        let message = format_failed_apply_rollback(
            "写入失败",
            Ok(result),
            Path::new("runtime/quarantine/win11Update/run/Operation.json"),
        );
        assert!(message.contains("为保护外部更改未执行自动回滚"));
    }

    #[test]
    fn automatic_rollback_reports_when_registry_is_still_at_its_original_state() {
        let original = dword_registry_state(0);
        let restore_called = Cell::new(false);

        let result = auto_restore_if_still_applied(
            &original,
            Ok(original.clone()),
            |_| {
                restore_called.set(true);
                Ok(())
            },
            || Ok(original.clone()),
        )
        .unwrap();

        assert_eq!(result, AutoRestoreOutcome::AlreadyOriginal);
        assert!(!restore_called.get());
    }

    #[test]
    fn automatic_rollback_never_writes_when_current_registry_state_is_unknown() {
        let original = dword_registry_state(0);
        let restore_called = Cell::new(false);
        let read_back_called = Cell::new(false);

        let error = auto_restore_if_still_applied(
            &original,
            Err(AppError::new("registry read failed")),
            |_| {
                restore_called.set(true);
                Ok(())
            },
            || {
                read_back_called.set(true);
                Ok(original.clone())
            },
        )
        .unwrap_err();

        assert!(error.to_string().contains("registry read failed"));
        assert!(!restore_called.get());
        assert!(!read_back_called.get());
    }

    #[test]
    fn automatic_rollback_restores_and_verifies_only_the_tool_value() {
        let original = dword_registry_state(0);
        let applied = dword_registry_state(APPLIED_VALUE);
        let restore_called = Cell::new(false);
        let read_back_called = Cell::new(false);

        let restored = auto_restore_if_still_applied(
            &original,
            Ok(applied),
            |snapshot| {
                assert_eq!(snapshot, &original);
                restore_called.set(true);
                Ok(())
            },
            || {
                read_back_called.set(true);
                Ok(original.clone())
            },
        )
        .unwrap();

        assert_eq!(restored, AutoRestoreOutcome::Restored);
        assert!(restore_called.get());
        assert!(read_back_called.get());
    }

    #[test]
    fn automatic_rollback_reports_a_failed_restore_verification() {
        let original = dword_registry_state(0);
        let error = auto_restore_if_still_applied(
            &original,
            Ok(dword_registry_state(APPLIED_VALUE)),
            |_| Ok(()),
            || Ok(dword_registry_state(2)),
        )
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("自动回滚后注册表状态与原状态不匹配"));
    }

    #[test]
    fn parses_legacy_file_journal_only_for_the_allowed_target_and_run_backup() {
        let root = temporary_directory();
        let run_id = "20261013-5678";
        let run_directory = root.join("runtimes/quarantine/win11Update").join(run_id);
        fs::create_dir_all(&run_directory).expect("create run directory");
        let journal_path = run_directory.join("Operation.json");
        let target_path = root.join("AppraiserRes.dll");
        let backup_path = run_directory.join(LEGACY_BACKUP_FILE_NAME);
        let journal =
            legacy_file_journal(run_id, &target_path, &backup_path, &"a".repeat(64), true);

        let parsed =
            parse_legacy_upgrade_file_journal(&journal, run_id, &journal_path, &target_path)
                .expect("valid confined legacy journal");
        assert_eq!(parsed.target_path, target_path);
        assert_eq!(parsed.backup_path, backup_path);
        assert_eq!(parsed.original_hash, "a".repeat(64));
        assert!(parsed.original_read_only);

        let external_backup = root.join("external.original");
        let external_journal = legacy_file_journal(
            run_id,
            &target_path,
            &external_backup,
            &"a".repeat(64),
            true,
        );
        assert!(parse_legacy_upgrade_file_journal(
            &external_journal,
            run_id,
            &journal_path,
            &target_path
        )
        .is_err());

        let other_target = root.join("other.dll");
        let redirected_journal =
            legacy_file_journal(run_id, &other_target, &backup_path, &"a".repeat(64), true);
        assert!(parse_legacy_upgrade_file_journal(
            &redirected_journal,
            run_id,
            &journal_path,
            &target_path
        )
        .is_err());
        fs::remove_dir_all(root).expect("remove isolated test directory");
    }

    #[test]
    fn restores_legacy_file_from_verified_backup_and_keeps_read_only_state() {
        let root = temporary_directory();
        let run_id = "20261013-5679";
        let run_directory = root.join("run");
        fs::create_dir_all(&run_directory).expect("create run directory");
        let journal_path = run_directory.join("Operation.json");
        let target_path = root.join("AppraiserRes.dll");
        let backup_path = run_directory.join(LEGACY_BACKUP_FILE_NAME);
        let original = b"isolated upgrade compatibility backup";
        fs::write(&backup_path, original).expect("write isolated backup");
        fs::write(&target_path, b"").expect("create empty isolated target");
        set_file_read_only(&target_path, true).expect("set isolated target read-only");
        let hash = crate::sha256_file(&backup_path).expect("hash isolated backup");
        let journal = legacy_file_journal(run_id, &target_path, &backup_path, &hash, true);

        let restored = restore_legacy_upgrade_file(&journal, &journal_path, run_id, &target_path)
            .expect("restore isolated legacy file");

        assert_eq!(restored, target_path);
        assert_eq!(
            fs::read(&target_path)
                .expect("read restored file")
                .as_slice(),
            &original[..]
        );
        assert!(fs::metadata(&target_path)
            .expect("read restored metadata")
            .permissions()
            .readonly());
        set_file_read_only(&target_path, false).expect("make isolated target removable");
        fs::remove_dir_all(root).expect("remove isolated test directory");
    }

    #[test]
    fn refuses_to_overwrite_a_changed_legacy_target_or_corrupt_backup() {
        let root = temporary_directory();
        let run_id = "20261013-5680";
        let run_directory = root.join("run");
        fs::create_dir_all(&run_directory).expect("create run directory");
        let journal_path = run_directory.join("Operation.json");
        let target_path = root.join("AppraiserRes.dll");
        let backup_path = run_directory.join(LEGACY_BACKUP_FILE_NAME);
        fs::write(&backup_path, b"original bytes").expect("write isolated backup");
        fs::write(&target_path, b"changed externally").expect("write changed target");
        let hash = crate::sha256_file(&backup_path).expect("hash isolated backup");
        let changed_target_journal =
            legacy_file_journal(run_id, &target_path, &backup_path, &hash, false);

        assert!(restore_legacy_upgrade_file(
            &changed_target_journal,
            &journal_path,
            run_id,
            &target_path
        )
        .is_err());
        assert_eq!(
            fs::read(&target_path)
                .expect("read unchanged external target")
                .as_slice(),
            &b"changed externally"[..]
        );

        fs::write(&target_path, b"").expect("reset target to empty");
        let corrupt_backup_journal =
            legacy_file_journal(run_id, &target_path, &backup_path, &"0".repeat(64), false);
        assert!(restore_legacy_upgrade_file(
            &corrupt_backup_journal,
            &journal_path,
            run_id,
            &target_path
        )
        .is_err());
        assert!(fs::read(&target_path)
            .expect("read empty target")
            .is_empty());
        fs::remove_dir_all(root).expect("remove isolated test directory");
    }
}
