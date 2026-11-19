#[cfg(test)]
use app_core::kudu_privacy_shield::KUDU_PRIVACY_SETTINGS;
use app_core::kudu_privacy_shield::{
    all_windows_privacy_settings, build_kudu_privacy_setting, build_kudu_privacy_state,
    build_unknown_kudu_privacy_setting, run_kudu_privacy_operation, KuduPrivacyApplicability,
    KuduPrivacyApplyResult, KuduPrivacyOperation, KuduPrivacyRegistryRevert,
    KuduPrivacyScanProgress, KuduPrivacySetting, KuduPrivacySettingAction,
    KuduPrivacyShieldProvider, KuduPrivacyShieldState,
};
use app_core::kudu_recovery::{KuduRecoveryProvider, KuduRecoveryTarget};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SERVICE_CACHE_FILE: &str = "service-start-types.json";
const MAX_SERVICE_CACHE_BYTES: u64 = 64 * 1024;

/// Windows implementation for the unified Windows privacy settings provider.
/// The data directory must be the Kudu user-data directory used by the host.
pub struct WindowsKuduPrivacyShield {
    recovery: Arc<dyn KuduRecoveryProvider>,
    user_data_directory: PathBuf,
}

impl WindowsKuduPrivacyShield {
    pub fn new(
        recovery: Arc<dyn KuduRecoveryProvider>,
        user_data_directory: PathBuf,
    ) -> Result<Self, String> {
        if !user_data_directory.is_absolute() {
            return Err("Kudu 服务启动类型缓存目录必须是绝对路径。".to_owned());
        }
        Ok(Self {
            recovery,
            user_data_directory,
        })
    }

    /// Format a legacy Unix-millisecond timestamp using the local Windows timezone.
    pub fn format_local_unix_timestamp(unix_ms: u64) -> Option<String> {
        format_local_unix_timestamp(unix_ms)
    }

    fn scan_one(
        &self,
        definition: &app_core::kudu_privacy_shield::KuduPrivacySettingDefinition,
    ) -> KuduPrivacySetting {
        // Preserve the frozen handler's check result independently from
        // applicability, which controls whether the setting can be reverted.
        let enabled = match definition.action {
            KuduPrivacySettingAction::RegistryDword {
                key,
                name,
                enabled_value,
                ..
            } => Ok(registry_setting_enabled(
                read_registry_dword(key, name),
                enabled_value,
            )),
            KuduPrivacySettingAction::RegistryString {
                key,
                name,
                enabled_value,
                ..
            } => registry_string_setting_enabled(read_registry_string(key, name), enabled_value),
            KuduPrivacySettingAction::TaskEnabled { path } => {
                Ok(task_setting_enabled(read_task_enabled(path)))
            }
            KuduPrivacySettingAction::ServiceStart { name, .. } => {
                service_setting_enabled(read_registry_dword(&service_registry_key(name), "Start"))
            }
        };
        let applicable = match definition.applicability {
            KuduPrivacyApplicability::Always => Ok(true),
            KuduPrivacyApplicability::TaskExists => match definition.action {
                KuduPrivacySettingAction::TaskEnabled { path } => task_exists(path),
                _ => Ok(false),
            },
            KuduPrivacyApplicability::ServiceExists => match definition.action {
                KuduPrivacySettingAction::ServiceStart { name, .. } => service_exists(name),
                _ => Ok(false),
            },
            KuduPrivacyApplicability::BrowserAppPath(key) => Ok(registry_key_exists(key)),
        };
        build_scanned_setting(definition, enabled, applicable)
    }

    fn operate(
        &self,
        definition: &app_core::kudu_privacy_shield::KuduPrivacySettingDefinition,
        operation: KuduPrivacyOperation,
    ) -> Result<(), String> {
        match definition.action {
            KuduPrivacySettingAction::RegistryDword {
                key,
                name,
                enabled_value,
                revert,
            } => {
                let after = match operation {
                    KuduPrivacyOperation::Apply => Some(enabled_value),
                    KuduPrivacyOperation::Revert => match revert {
                        KuduPrivacyRegistryRevert::DeleteValue => None,
                        KuduPrivacyRegistryRevert::SetDword(value) => Some(value),
                        KuduPrivacyRegistryRevert::SetString(_) => {
                            return Err("DWORD 隐私设置的撤销类型无效。".to_owned())
                        }
                    },
                };
                let before = read_registry_dword(key, name)?;
                if operation == KuduPrivacyOperation::Revert
                    && revert == KuduPrivacyRegistryRevert::DeleteValue
                    && before.is_none()
                {
                    return Ok(());
                }
                let mut apply = || write_registry_dword(key, name, after);
                self.recovery
                    .record_dword_change("privacy", name, key, name, before, after, &mut apply)
            }
            KuduPrivacySettingAction::RegistryString {
                key,
                name,
                enabled_value,
                revert,
            } => {
                let after = match operation {
                    KuduPrivacyOperation::Apply => Some(enabled_value.to_owned()),
                    KuduPrivacyOperation::Revert => match revert {
                        KuduPrivacyRegistryRevert::DeleteValue => None,
                        KuduPrivacyRegistryRevert::SetString(value) => Some(value.to_owned()),
                        KuduPrivacyRegistryRevert::SetDword(_) => {
                            return Err("REG_SZ 隐私设置的撤销类型无效。".to_owned())
                        }
                    },
                };
                let before = read_registry_string(key, name)?;
                if operation == KuduPrivacyOperation::Revert
                    && revert == KuduPrivacyRegistryRevert::DeleteValue
                    && before.is_none()
                {
                    return Ok(());
                }
                let after_for_apply = after.clone();
                let mut apply = || write_registry_string(key, name, after_for_apply.as_deref());
                self.recovery
                    .record_string_change("privacy", name, key, name, before, after, &mut apply)
            }
            KuduPrivacySettingAction::TaskEnabled { path } => {
                let before = read_task_enabled(path)?;
                let after = operation == KuduPrivacyOperation::Revert;
                let target = KuduRecoveryTarget::TaskEnabled {
                    name: path.to_owned(),
                };
                let mut apply = || set_task_enabled(path, after);
                self.recovery.record_change(
                    "privacy",
                    path,
                    target,
                    json!(before),
                    json!(after),
                    &mut apply,
                )
            }
            KuduPrivacySettingAction::ServiceStart { name, revert_start } => {
                let key = service_registry_key(name);
                let before = read_registry_dword(&key, "Start")?
                    .ok_or_else(|| format!("服务 {name} 的 Start 启动类型不存在。"))?;
                let after = match operation {
                    KuduPrivacyOperation::Apply => {
                        if revert_start.is_none() {
                            let mut cache = load_service_start_types(&self.user_data_directory)?;
                            if before != 4 && !cache.contains_key(name) {
                                cache.insert(name.to_owned(), before);
                                save_service_start_types(&self.user_data_directory, &cache)?;
                            }
                        }
                        4
                    }
                    KuduPrivacyOperation::Revert => match revert_start {
                        Some(value) => value,
                        None => load_service_start_types(&self.user_data_directory)?
                            .get(name)
                            .copied()
                            .unwrap_or(3),
                    },
                };
                let mut apply = || write_registry_dword(&key, "Start", Some(after));
                self.recovery.record_dword_change(
                    "privacy",
                    name,
                    &key,
                    "Start",
                    Some(before),
                    Some(after),
                    &mut apply,
                )?;
                if operation == KuduPrivacyOperation::Revert && revert_start.is_none() {
                    clear_service_start_type_cache(&self.user_data_directory, name)?;
                }
                Ok(())
            }
        }
    }
}

impl KuduPrivacyShieldProvider for WindowsKuduPrivacyShield {
    fn scan(
        &self,
        on_progress: &mut dyn FnMut(KuduPrivacyScanProgress),
    ) -> Result<KuduPrivacyShieldState, String> {
        #[cfg(not(windows))]
        {
            let _ = on_progress;
            return Err("Kudu 隐私防护设置仅支持 Windows。".to_owned());
        }
        #[cfg(windows)]
        {
            let definitions = all_windows_privacy_settings().collect::<Vec<_>>();
            let total = definitions.len();
            let mut settings = Vec::with_capacity(total);
            for (index, definition) in definitions.into_iter().enumerate() {
                on_progress(KuduPrivacyScanProgress {
                    current: index + 1,
                    total,
                    current_label: definition.label,
                    category: definition.category,
                });
                settings.push(self.scan_one(definition));
            }
            Ok(build_kudu_privacy_state(settings))
        }
    }

    fn apply(&self, ids: &[String]) -> KuduPrivacyApplyResult {
        #[cfg(not(windows))]
        {
            let _ = ids;
            return unsupported_result();
        }
        #[cfg(windows)]
        run_kudu_privacy_operation(ids, KuduPrivacyOperation::Apply, |definition, operation| {
            self.operate(definition, operation)
        })
    }

    fn revert(&self, ids: &[String]) -> KuduPrivacyApplyResult {
        #[cfg(not(windows))]
        {
            let _ = ids;
            return unsupported_result();
        }
        #[cfg(windows)]
        run_kudu_privacy_operation(
            ids,
            KuduPrivacyOperation::Revert,
            |definition, operation| self.operate(definition, operation),
        )
    }
}

#[cfg(not(windows))]
fn unsupported_result() -> KuduPrivacyApplyResult {
    let mut result = KuduPrivacyApplyResult::default();
    result.failed = 1;
    result
        .errors
        .push(app_core::kudu_privacy_shield::KuduPrivacyApplyError {
            id: String::new(),
            label: "隐私防护设置".to_owned(),
            reason: "Kudu 隐私防护设置仅支持 Windows。".to_owned(),
        });
    result
}

fn service_registry_key(name: &str) -> String {
    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}")
}

fn service_cache_path(directory: &Path) -> PathBuf {
    directory.join(SERVICE_CACHE_FILE)
}

fn load_service_start_types(directory: &Path) -> Result<BTreeMap<String, u32>, String> {
    let path = service_cache_path(directory);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("读取服务启动类型缓存失败：{error}")),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_SERVICE_CACHE_BYTES
    {
        return Err("服务启动类型缓存不是受信任的小型常规文件。".to_owned());
    }
    let bytes =
        std::fs::read(&path).map_err(|error| format!("读取服务启动类型缓存失败：{error}"))?;
    let raw: BTreeMap<String, u32> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析服务启动类型缓存失败：{error}"))?;
    Ok(raw
        .into_iter()
        .filter(|(name, start)| known_service_name(name) && *start <= 4)
        .collect())
}

fn save_service_start_types(
    directory: &Path,
    values: &BTreeMap<String, u32>,
) -> Result<(), String> {
    if values.len() > 16
        || values
            .iter()
            .any(|(name, start)| !known_service_name(name) || *start > 4)
    {
        return Err("服务启动类型缓存包含不支持的记录。".to_owned());
    }
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("创建服务启动类型缓存目录失败：{error}"))?;
    let directory_metadata = std::fs::symlink_metadata(directory)
        .map_err(|error| format!("读取服务启动类型缓存目录失败：{error}"))?;
    if directory_metadata.file_type().is_symlink() || !directory_metadata.is_dir() {
        return Err("服务启动类型缓存目录不是受信任的常规目录。".to_owned());
    }
    let path = service_cache_path(directory);
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("服务启动类型缓存文件不是受信任的常规文件。".to_owned());
        }
    }
    let bytes = serde_json::to_vec_pretty(values)
        .map_err(|error| format!("编码服务启动类型缓存失败：{error}"))?;
    if bytes.len() as u64 > MAX_SERVICE_CACHE_BYTES {
        return Err("服务启动类型缓存超过大小限制。".to_owned());
    }
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random)
        .map_err(|error| format!("生成服务启动类型缓存临时文件名失败：{error}"))?;
    let suffix = random
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let temporary = path.with_extension(format!("{suffix}.tmp"));
    let write_result = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| format!("创建服务启动类型缓存临时文件失败：{error}"))?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| format!("写入服务启动类型缓存临时文件失败：{error}"))?;
        std::fs::rename(&temporary, &path)
            .map_err(|error| format!("替换服务启动类型缓存失败：{error}"))
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    write_result
}

fn clear_service_start_type_cache(directory: &Path, name: &str) -> Result<(), String> {
    clear_service_start_type_cache_with(directory, name, save_service_start_types)
}

fn clear_service_start_type_cache_with<F>(
    directory: &Path,
    name: &str,
    save: F,
) -> Result<(), String>
where
    F: FnOnce(&Path, &BTreeMap<String, u32>) -> Result<(), String>,
{
    let mut cache = load_service_start_types(directory)?;
    if cache.remove(name).is_some() {
        save(directory, &cache).map_err(|error| {
            format!("服务启动类型已恢复，但无法清理恢复缓存；原缓存仍保留供安全重试：{error}")
        })?;
    }
    Ok(())
}

fn known_service_name(name: &str) -> bool {
    matches!(
        name,
        "AiHost" | "DiagTrack" | "dmwappushservice" | "MapsBroker"
    )
}

fn registry_setting_enabled(value: Result<Option<u32>, String>, expected: u32) -> bool {
    matches!(value, Ok(Some(value)) if value == expected)
}

fn registry_string_setting_enabled(
    value: Result<Option<String>, String>,
    expected: &str,
) -> Result<bool, String> {
    value.map(|value| value.as_deref() == Some(expected))
}

fn task_setting_enabled(value: Result<bool, String>) -> bool {
    // Frozen checks negate isTaskActive(): disabled tasks and query errors both
    // produce the protected value, while active tasks are unprotected.
    !matches!(value, Ok(true))
}

fn service_setting_enabled(value: Result<Option<u32>, String>) -> Result<bool, String> {
    value.map(|start| match start {
        Some(start) => start == 4,
        None => true,
    })
}

fn build_scanned_setting(
    definition: &app_core::kudu_privacy_shield::KuduPrivacySettingDefinition,
    enabled: Result<bool, String>,
    applicable: Result<bool, String>,
) -> KuduPrivacySetting {
    match (enabled, applicable) {
        (Ok(enabled), Ok(applicable)) => {
            build_kudu_privacy_setting(definition, enabled, applicable)
        }
        (Err(error), _) => {
            build_unknown_kudu_privacy_setting(definition, format!("读取设置状态失败：{error}"))
        }
        (_, Err(error)) => {
            build_unknown_kudu_privacy_setting(definition, format!("检查适用状态失败：{error}"))
        }
    }
}

#[cfg(windows)]
fn service_exists(name: &str) -> Result<bool, String> {
    read_registry_dword(&service_registry_key(name), "Start").map(|value| value.is_some())
}
#[cfg(not(windows))]
fn service_exists(_name: &str) -> Result<bool, String> {
    Ok(false)
}

#[cfg(windows)]
fn format_local_unix_timestamp(unix_ms: u64) -> Option<String> {
    use std::mem::MaybeUninit;

    #[repr(C)]
    struct FileTime {
        low_date_time: u32,
        high_date_time: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToSystemTime(file_time: *const FileTime, system_time: *mut SystemTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(
            timezone: *const std::ffi::c_void,
            universal_time: *const SystemTime,
            local_time: *mut SystemTime,
        ) -> i32;
    }

    let ticks = u128::from(unix_ms)
        .checked_mul(10_000)?
        .checked_add(116_444_736_000_000_000)?;
    let ticks = u64::try_from(ticks).ok()?;
    let file_time = FileTime {
        low_date_time: ticks as u32,
        high_date_time: (ticks >> 32) as u32,
    };
    let mut utc = MaybeUninit::<SystemTime>::uninit();
    let converted = unsafe { FileTimeToSystemTime(&file_time, utc.as_mut_ptr()) };
    if converted == 0 {
        return None;
    }
    let utc = unsafe { utc.assume_init() };
    let mut local = MaybeUninit::<SystemTime>::uninit();
    let converted =
        unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, local.as_mut_ptr()) };
    if converted == 0 {
        return None;
    }
    let local = unsafe { local.assume_init() };
    Some(format!(
        "{:04}年{:02}月{:02}日 {:02}:{:02}:{:02}",
        local.year, local.month, local.day, local.hour, local.minute, local.second
    ))
}

#[cfg(not(windows))]
fn format_local_unix_timestamp(_unix_ms: u64) -> Option<String> {
    None
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn registry_root(key: &str) -> Result<(windows::Win32::System::Registry::HKEY, &str), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    if let Some(subkey) = key.strip_prefix("HKCU\\") {
        Ok((HKEY_CURRENT_USER, subkey))
    } else if let Some(subkey) = key.strip_prefix("HKLM\\") {
        Ok((HKEY_LOCAL_MACHINE, subkey))
    } else {
        Err("隐私设置注册表根键不受支持。".to_owned())
    }
}

#[cfg(windows)]
fn open_registry_key(
    key: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<Option<RegistryKey>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegOpenKeyExW, HKEY};
    let (root, subkey) = registry_root(key)?;
    let subkey = wide(subkey);
    let mut opened = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            access,
            &mut opened,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        Ok(None)
    } else if status.0 != 0 {
        Err(format!("打开隐私设置注册表项失败：Win32 {}。", status.0))
    } else {
        Ok(Some(RegistryKey(opened)))
    }
}

#[cfg(windows)]
fn registry_key_exists(key: &str) -> bool {
    use windows::Win32::System::Registry::KEY_READ;
    open_registry_key(key, KEY_READ).ok().flatten().is_some()
}

#[cfg(not(windows))]
fn registry_key_exists(_key: &str) -> bool {
    false
}

#[cfg(windows)]
fn read_registry_dword(key: &str, name: &str) -> Result<Option<u32>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, KEY_QUERY_VALUE, REG_DWORD, REG_VALUE_TYPE,
    };
    let Some(opened) = open_registry_key(key, KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    let value_name = wide(name);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut length = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            opened.0,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut length),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!("读取隐私设置 DWORD 失败：Win32 {}。", status.0));
    }
    if value_type != REG_DWORD || length != std::mem::size_of::<u32>() as u32 {
        return Err("隐私设置注册表值不是 DWORD，已拒绝覆盖。".to_owned());
    }
    let mut value = 0u32;
    let bytes = unsafe { std::slice::from_raw_parts_mut((&mut value as *mut u32).cast::<u8>(), 4) };
    let status = unsafe {
        RegQueryValueExW(
            opened.0,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status.0 != 0 || length != 4 || value_type != REG_DWORD {
        return Err(format!("重新读取隐私设置 DWORD 失败：Win32 {}。", status.0));
    }
    Ok(Some(value))
}

#[cfg(not(windows))]
fn read_registry_dword(_key: &str, _name: &str) -> Result<Option<u32>, String> {
    Ok(None)
}

#[cfg(windows)]
fn write_registry_dword(key: &str, name: &str, value: Option<u32>) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE,
    };
    let (root, subkey) = registry_root(key)?;
    let subkey = wide(subkey);
    let value_name = wide(name);
    if let Some(value) = value {
        let mut opened = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR::from_raw(subkey.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut opened,
                None,
            )
        };
        if status.0 != 0 {
            return Err(format!("创建隐私设置注册表项失败：Win32 {}。", status.0));
        }
        let _guard = RegistryKey(opened);
        let bytes = value.to_le_bytes();
        let status = unsafe {
            RegSetValueExW(
                opened,
                PCWSTR::from_raw(value_name.as_ptr()),
                0,
                REG_DWORD,
                Some(&bytes),
            )
        };
        if status.0 == 0 {
            Ok(())
        } else {
            Err(format!("写入隐私设置 DWORD 失败：Win32 {}。", status.0))
        }
    } else {
        let mut opened = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut opened,
            )
        };
        if status.0 == 2 || status.0 == 3 {
            return Ok(());
        }
        if status.0 != 0 {
            return Err(format!("打开隐私设置注册表项失败：Win32 {}。", status.0));
        }
        let _guard = RegistryKey(opened);
        let status = unsafe { RegDeleteValueW(opened, PCWSTR::from_raw(value_name.as_ptr())) };
        if status.0 == 0 || status.0 == 2 {
            Ok(())
        } else {
            Err(format!("删除隐私设置注册表值失败：Win32 {}。", status.0))
        }
    }
}

#[cfg(not(windows))]
fn write_registry_dword(_key: &str, _name: &str, _value: Option<u32>) -> Result<(), String> {
    Err("仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn read_registry_string(key: &str, name: &str) -> Result<Option<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE,
    };

    let Some(opened) = open_registry_key(key, KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    let value_name = wide(name);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut length = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            opened.0,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut length),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!("读取隐私设置 REG_SZ 失败：Win32 {}。", status.0));
    }
    if value_type != REG_SZ || length < 2 || length > 8_194 || length % 2 != 0 {
        return Err("隐私设置注册表值不是有效且有界的 REG_SZ，已拒绝覆盖。".to_owned());
    }
    let mut bytes = vec![0u8; length as usize];
    let status = unsafe {
        RegQueryValueExW(
            opened.0,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status.0 != 0 || value_type != REG_SZ || length as usize != bytes.len() {
        return Err(format!(
            "重新读取隐私设置 REG_SZ 失败：Win32 {}。",
            status.0
        ));
    }
    let mut units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    if units.pop() != Some(0) || units.contains(&0) {
        return Err("隐私设置 REG_SZ 不是单一空终止字符串。".to_owned());
    }
    String::from_utf16(&units)
        .map(Some)
        .map_err(|_| "隐私设置 REG_SZ 含无效 UTF-16。".to_owned())
}

#[cfg(not(windows))]
fn read_registry_string(_key: &str, _name: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(windows)]
fn write_registry_string(key: &str, name: &str, value: Option<&str>) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let (root, subkey) = registry_root(key)?;
    let subkey = wide(subkey);
    let value_name = wide(name);
    let Some(value) = value else {
        let mut opened = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut opened,
            )
        };
        if status.0 == 2 || status.0 == 3 {
            return Ok(());
        }
        if status.0 != 0 {
            return Err(format!("打开隐私设置注册表项失败：Win32 {}。", status.0));
        }
        let _guard = RegistryKey(opened);
        let status = unsafe { RegDeleteValueW(opened, PCWSTR::from_raw(value_name.as_ptr())) };
        return if status.0 == 0 || status.0 == 2 {
            Ok(())
        } else {
            Err(format!("删除隐私设置注册表值失败：Win32 {}。", status.0))
        };
    };
    if value.encode_utf16().count() > 4_096 || value.contains('\0') {
        return Err("隐私设置 REG_SZ 超出允许长度或含空字符。".to_owned());
    }
    let mut units = value.encode_utf16().collect::<Vec<_>>();
    units.push(0);
    let bytes = units
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect::<Vec<_>>();
    let mut opened = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut opened,
            None,
        )
    };
    if status.0 != 0 {
        return Err(format!("创建隐私设置注册表项失败：Win32 {}。", status.0));
    }
    let _guard = RegistryKey(opened);
    let status = unsafe {
        RegSetValueExW(
            opened,
            PCWSTR::from_raw(value_name.as_ptr()),
            0,
            REG_SZ,
            Some(&bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("写入隐私设置 REG_SZ 失败：Win32 {}。", status.0))
    }
}

#[cfg(not(windows))]
fn write_registry_string(_key: &str, _name: &str, _value: Option<&str>) -> Result<(), String> {
    Err("仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn task_exists(path: &str) -> Result<bool, String> {
    super::kudu_task_scheduler::task_exists(path)
}
#[cfg(not(windows))]
fn task_exists(_path: &str) -> Result<bool, String> {
    Err("仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn read_task_enabled(path: &str) -> Result<bool, String> {
    super::kudu_task_scheduler::read_task_enabled(path)
}
#[cfg(not(windows))]
fn read_task_enabled(_path: &str) -> Result<bool, String> {
    Err("仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn set_task_enabled(path: &str, enabled: bool) -> Result<(), String> {
    super::kudu_task_scheduler::set_task_enabled(path, enabled)
}
#[cfg(not(windows))]
fn set_task_enabled(_path: &str, _enabled: bool) -> Result<(), String> {
    Err("仅支持 Windows。".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_cache_round_trips_only_the_four_frozen_targets() {
        let directory =
            std::env::temp_dir().join(format!("kudu-privacy-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let mut cache = BTreeMap::new();
        cache.insert("DiagTrack".to_owned(), 2);
        assert!(save_service_start_types(&directory, &cache).is_ok());
        assert_eq!(load_service_start_types(&directory).unwrap(), cache);
        let replacement = BTreeMap::from([("DiagTrack".to_owned(), 3)]);
        assert!(save_service_start_types(&directory, &replacement).is_ok());
        assert_eq!(load_service_start_types(&directory).unwrap(), replacement);
        let _ = std::fs::remove_dir_all(directory);
        let mut invalid = BTreeMap::new();
        invalid.insert("ArbitraryService".to_owned(), 2);
        assert!(save_service_start_types(Path::new("C:\\invalid"), &invalid).is_err());
    }

    #[test]
    fn service_cache_path_matches_the_legacy_user_data_filename() {
        assert_eq!(
            service_cache_path(Path::new("C:\\Users\\Example\\AppData\\Roaming\\Kudu")),
            Path::new("C:\\Users\\Example\\AppData\\Roaming\\Kudu\\service-start-types.json")
        );
    }

    #[test]
    fn legacy_missing_and_unknown_check_values_keep_their_check_semantics() {
        assert!(!registry_setting_enabled(Ok(None), 0));
        assert!(!registry_setting_enabled(
            Err("access denied".to_owned()),
            0
        ));
        assert!(task_setting_enabled(Err("task unavailable".to_owned())));
        assert_eq!(service_setting_enabled(Ok(None)), Ok(true));
        assert_eq!(
            service_setting_enabled(Err("service unavailable".to_owned())),
            Err("service unavailable".to_owned())
        );
        assert!(registry_setting_enabled(Ok(Some(0)), 0));
        assert!(task_setting_enabled(Ok(false)));
        assert!(!task_setting_enabled(Ok(true)));
        assert_eq!(service_setting_enabled(Ok(Some(3))), Ok(false));
        assert_eq!(service_setting_enabled(Ok(Some(4))), Ok(true));
    }

    #[test]
    fn missing_task_uses_legacy_negated_catch_value_but_remains_inapplicable() {
        let definition = KUDU_PRIVACY_SETTINGS
            .iter()
            .find(|definition| {
                matches!(
                    definition.action,
                    KuduPrivacySettingAction::TaskEnabled { .. }
                )
            })
            .expect("frozen task definition");
        let setting = build_scanned_setting(
            definition,
            Ok(task_setting_enabled(Err("task query failed".to_owned()))),
            Ok(false),
        );
        assert!(setting.enabled);
        assert!(!setting.reversible);
        assert_eq!(setting.scan_error, None);
    }

    #[test]
    fn service_scan_errors_stay_unknown_and_missing_services_keep_frozen_check_value() {
        let definition = KUDU_PRIVACY_SETTINGS
            .iter()
            .find(|definition| {
                matches!(
                    definition.action,
                    KuduPrivacySettingAction::ServiceStart { .. }
                )
            })
            .expect("frozen service definition");
        let unknown = build_scanned_setting(
            definition,
            service_setting_enabled(Err("access denied".to_owned())),
            Err("access denied".to_owned()),
        );
        assert!(!unknown.enabled);
        assert!(!unknown.reversible);
        assert_eq!(
            unknown.scan_error.as_deref(),
            Some("读取设置状态失败：access denied")
        );

        let missing =
            build_scanned_setting(definition, service_setting_enabled(Ok(None)), Ok(false));
        assert!(missing.enabled);
        assert!(!missing.reversible);
        assert_eq!(missing.scan_error, None);

        let applicability_unknown = build_scanned_setting(
            definition,
            Ok(false),
            Err("access denied while checking service applicability".to_owned()),
        );
        assert_eq!(
            applicability_unknown.scan_error.as_deref(),
            Some("检查适用状态失败：access denied while checking service applicability")
        );
    }

    #[test]
    fn failed_cache_cleanup_reports_error_and_leaves_recovery_value_on_disk() {
        let directory = std::env::temp_dir().join(format!(
            "kudu-privacy-cache-cleanup-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let original = BTreeMap::from([("DiagTrack".to_owned(), 2)]);
        assert!(save_service_start_types(&directory, &original).is_ok());
        let error =
            clear_service_start_type_cache_with(&directory, "DiagTrack", |_directory, _updated| {
                Err("simulated write failure".to_owned())
            })
            .expect_err("cache cleanup failure must reach the operation result");
        assert!(error.contains("服务启动类型已恢复"));
        assert_eq!(load_service_start_types(&directory).unwrap(), original);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[cfg(windows)]
    #[test]
    fn local_timestamp_formats_legacy_unix_milliseconds() {
        let rendered = format_local_unix_timestamp(1_700_000_000_000).unwrap();
        assert!(rendered.contains('年'));
        assert!(!rendered.contains("1700000000000"));
    }
}
