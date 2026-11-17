use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::stale_uninstall_registry::{
    StaleUninstallAudit, StaleUninstallMaintainer, StaleUninstallRemovalRequest,
    StaleUninstallRemovalResult, StaleUninstallScanner, prepare_stale_uninstall_removal,
};
#[cfg(windows)]
use app_core::stale_uninstall_registry::{StaleUninstallEntry, is_stale_install_location};
#[cfg(windows)]
use std::collections::BTreeMap;
#[cfg(windows)]
use windows::Win32::System::Registry::HKEY;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsStaleUninstallScanner;

impl StaleUninstallScanner for WindowsStaleUninstallScanner {
    fn scan(&self) -> StaleUninstallAudit {
        #[cfg(windows)]
        {
            scan_windows_uninstall_entries(None)
        }
        #[cfg(not(windows))]
        {
            StaleUninstallAudit {
                scan_errors: vec!["卸载注册表检查目前仅支持 Windows。".into()],
                ..StaleUninstallAudit::default()
            }
        }
    }

    fn scan_with_cancellation(&self, cancellation: &CancellationToken) -> StaleUninstallAudit {
        #[cfg(windows)]
        {
            scan_windows_uninstall_entries(Some(cancellation))
        }
        #[cfg(not(windows))]
        {
            let mut audit = self.scan();
            if cancellation.is_cancelled() {
                audit.entries.clear();
                audit.cancelled = true;
            }
            audit
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsStaleUninstallMaintenance;

impl StaleUninstallMaintainer for WindowsStaleUninstallMaintenance {
    fn remove_selected(
        &self,
        request: &StaleUninstallRemovalRequest,
        cancellation: &CancellationToken,
    ) -> Result<StaleUninstallRemovalResult, AppError> {
        let entries = prepare_stale_uninstall_removal(request)?;
        if cancellation.is_cancelled() {
            return Ok(StaleUninstallRemovalResult {
                cancelled: true,
                ..StaleUninstallRemovalResult::default()
            });
        }
        #[cfg(windows)]
        {
            remove_windows_stale_uninstall_entries(&entries, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = entries;
            Err(AppError::new("卸载注册表项清理目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn scan_windows_uninstall_entries(cancellation: Option<&CancellationToken>) -> StaleUninstallAudit {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{PCWSTR, PWSTR};

    const ROOTS: [(HKEY, &str, &str); 3] = [
        (
            HKEY_LOCAL_MACHINE,
            "HKLM",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "HKLM",
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "HKCU",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];
    let mut audit = StaleUninstallAudit::default();
    for (hive, hive_name, subkey) in ROOTS {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            audit.entries.clear();
            audit.cancelled = true;
            return audit;
        }
        let root_name = to_wide(subkey);
        let mut root_handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                hive,
                PCWSTR::from_raw(root_name.as_ptr()),
                0,
                KEY_READ,
                &mut root_handle,
            )
        };
        if status.0 == ERROR_FILE_NOT_FOUND.0 {
            continue;
        }
        if status.0 != 0 {
            audit.scan_errors.push(format!(
                "打开卸载注册表目录 {hive_name}\\{subkey} 失败（错误码 {}）。",
                status.0
            ));
            continue;
        }
        let root_key = RegistryKey(root_handle);
        let mut index = 0u32;
        loop {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                audit.entries.clear();
                audit.cancelled = true;
                return audit;
            }
            let mut child_name = vec![0u16; 4096];
            let mut child_len = child_name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    root_key.0,
                    index,
                    PWSTR::from_raw(child_name.as_mut_ptr()),
                    &mut child_len,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                )
            };
            if status.0 == ERROR_NO_MORE_ITEMS.0 {
                break;
            }
            index = index.saturating_add(1);
            if status.0 != 0 {
                audit.scan_errors.push(format!(
                    "枚举卸载注册表目录 {hive_name}\\{subkey} 第 {index} 项失败（错误码 {}）。",
                    status.0
                ));
                continue;
            }
            let child_name = match String::from_utf16(&child_name[..child_len as usize]) {
                Ok(child_name) => child_name,
                Err(_) => {
                    audit.scan_errors.push(format!(
                        "枚举卸载注册表目录 {hive_name}\\{subkey} 第 {index} 项名称不是有效 UTF-16。"
                    ));
                    continue;
                }
            };
            let wide_child = to_wide(&child_name);
            let mut child_handle = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    root_key.0,
                    PCWSTR::from_raw(wide_child.as_ptr()),
                    0,
                    KEY_READ,
                    &mut child_handle,
                )
            };
            if status.0 != 0 {
                audit.scan_errors.push(format!(
                    "打开卸载项 {hive_name}\\{subkey}\\{child_name} 失败（错误码 {}）。",
                    status.0
                ));
                continue;
            }
            let child_key = RegistryKey(child_handle);
            let value_name = to_wide("InstallLocation");
            let mut bytes = 0u32;
            let status = unsafe {
                RegGetValueW(
                    child_key.0,
                    PCWSTR::null(),
                    PCWSTR::from_raw(value_name.as_ptr()),
                    RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                    None,
                    None,
                    Some(&mut bytes),
                )
            };
            if status.0 == ERROR_FILE_NOT_FOUND.0 {
                continue;
            }
            if status.0 != 0 {
                audit.scan_errors.push(format!(
                    "读取卸载项 {hive_name}\\{subkey}\\{child_name} 的 InstallLocation 失败（错误码 {}）。",
                    status.0
                ));
                continue;
            }
            if bytes > 1_048_576 {
                audit.scan_errors.push(format!(
                    "卸载项 {hive_name}\\{subkey}\\{child_name} 的 InstallLocation 超过安全长度。"
                ));
                continue;
            }
            let mut value = vec![0u16; bytes.div_ceil(2) as usize];
            let status = unsafe {
                RegGetValueW(
                    child_key.0,
                    PCWSTR::null(),
                    PCWSTR::from_raw(value_name.as_ptr()),
                    RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                    None,
                    Some(value.as_mut_ptr().cast()),
                    Some(&mut bytes),
                )
            };
            if status.0 != 0 {
                audit.scan_errors.push(format!(
                    "读取卸载项 {hive_name}\\{subkey}\\{child_name} 的 InstallLocation 数据失败（错误码 {}）。",
                    status.0
                ));
                continue;
            }
            let end = value
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(value.len());
            let install_location = match String::from_utf16(&value[..end]) {
                Ok(install_location) => install_location.trim().to_owned(),
                Err(_) => {
                    audit.scan_errors.push(format!(
                        "卸载项 {hive_name}\\{subkey}\\{child_name} 的 InstallLocation 不是有效 UTF-16。"
                    ));
                    continue;
                }
            };
            if !is_stale_install_location(
                &install_location,
                std::path::Path::new(&install_location).exists(),
            ) {
                continue;
            }
            let display_name = read_string_value(child_key.0, "DisplayName").unwrap_or_default();
            audit.entries.push(StaleUninstallEntry {
                registry_path: format!("{hive_name}\\{subkey}\\{child_name}"),
                display_name,
                install_location,
            });
        }
    }
    audit.entries.sort_by(|left, right| {
        left.registry_path
            .to_lowercase()
            .cmp(&right.registry_path.to_lowercase())
    });
    audit
}

#[cfg(windows)]
fn remove_windows_stale_uninstall_entries(
    entries: &[StaleUninstallEntry],
    cancellation: &CancellationToken,
) -> Result<StaleUninstallRemovalResult, AppError> {
    let current = WindowsStaleUninstallScanner.scan_with_cancellation(cancellation);
    if current.cancelled || cancellation.is_cancelled() {
        return Ok(StaleUninstallRemovalResult {
            cancelled: true,
            ..StaleUninstallRemovalResult::default()
        });
    }
    if !current.scan_errors.is_empty() {
        return Err(AppError::new(
            "重新检查卸载注册表项未完整完成；未删除任何项目。",
        ));
    }
    let current_by_path = current
        .entries
        .into_iter()
        .map(|entry| (entry.registry_path.clone(), entry))
        .collect::<BTreeMap<_, _>>();
    let mut result = StaleUninstallRemovalResult::default();
    for expected in entries {
        if cancellation.is_cancelled() {
            result.cancelled = true;
            break;
        }
        if current_by_path.get(&expected.registry_path) != Some(expected) {
            result
                .skipped_registry_paths
                .push(expected.registry_path.clone());
            continue;
        }
        match delete_stale_uninstall_registry_key(&expected.registry_path) {
            Ok(true) => result
                .deleted_registry_paths
                .push(expected.registry_path.clone()),
            Ok(false) => result
                .skipped_registry_paths
                .push(expected.registry_path.clone()),
            Err(error) => result
                .failures
                .push(format!("{}：{error}", expected.registry_path)),
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn delete_stale_uninstall_registry_key(registry_path: &str) -> Result<bool, String> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RegDeleteKeyW, RegDeleteTreeW,
    };
    use windows::core::PCWSTR;

    const PREFIXES: [(&str, &str, HKEY); 3] = [
        (
            "HKLM\\",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            HKEY_LOCAL_MACHINE,
        ),
        (
            "HKLM\\",
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            HKEY_LOCAL_MACHINE,
        ),
        (
            "HKCU\\",
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
            HKEY_CURRENT_USER,
        ),
    ];
    let target = PREFIXES.iter().find_map(|(prefix, root, hive)| {
        let tail = registry_path.strip_prefix(prefix)?.strip_prefix(root)?;
        let child = tail.strip_prefix('\\')?;
        Some((*root, *hive, child))
    });
    let Some((root, hive, child)) = target else {
        return Err("注册表路径不在允许的卸载项范围内。".to_owned());
    };
    if child.is_empty()
        || child.contains('\\')
        || child.contains('/')
        || child.contains('\0')
        || child == "."
        || child == ".."
    {
        return Err("注册表路径必须只指向一个卸载子项。".to_owned());
    }
    let relative = format!("{root}\\{child}");
    let wide = to_wide(&relative);
    let status = unsafe { RegDeleteTreeW(hive, PCWSTR::from_raw(wide.as_ptr())) };
    if status.0 == ERROR_FILE_NOT_FOUND.0 || status.0 == ERROR_PATH_NOT_FOUND.0 {
        return Ok(false);
    }
    if status.0 != 0 {
        return Err(format!("清除卸载注册表子项失败（错误码 {}）。", status.0));
    }
    let status = unsafe { RegDeleteKeyW(hive, PCWSTR::from_raw(wide.as_ptr())) };
    if status.0 == ERROR_FILE_NOT_FOUND.0 || status.0 == ERROR_PATH_NOT_FOUND.0 {
        return Ok(false);
    }
    if status.0 != 0 {
        return Err(format!("删除卸载注册表项失败（错误码 {}）。", status.0));
    }
    Ok(true)
}

#[cfg(windows)]
fn read_string_value(key: HKEY, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;
    let value_name = to_wide(name);
    let accepted = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(value_name.as_ptr()),
            accepted,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 != 0 || bytes > 1_048_576 {
        return None;
    }
    let mut value = vec![0u16; bytes.div_ceil(2) as usize];
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(value_name.as_ptr()),
            accepted,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        return None;
    }
    let end = value
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(value.len());
    Some(String::from_utf16_lossy(&value[..end]))
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
struct RegistryKey(HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}
