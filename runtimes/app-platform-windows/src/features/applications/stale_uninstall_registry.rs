use app_core::stale_uninstall_registry::{
    is_stale_install_location, StaleUninstallAudit, StaleUninstallEntry, StaleUninstallScanner,
};
use windows::Win32::System::Registry::HKEY;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsStaleUninstallScanner;

impl StaleUninstallScanner for WindowsStaleUninstallScanner {
    fn scan(&self) -> StaleUninstallAudit {
        #[cfg(windows)]
        {
            scan_windows_uninstall_entries()
        }
        #[cfg(not(windows))]
        {
            StaleUninstallAudit {
                scan_errors: vec!["卸载注册表检查目前仅支持 Windows。".into()],
                ..StaleUninstallAudit::default()
            }
        }
    }
}

#[cfg(windows)]
fn scan_windows_uninstall_entries() -> StaleUninstallAudit {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
        KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
    };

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
            let child_name = String::from_utf16_lossy(&child_name[..child_len as usize]);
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
            let install_location = String::from_utf16_lossy(&value[..end]).trim().to_owned();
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
fn read_string_value(key: HKEY, name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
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
