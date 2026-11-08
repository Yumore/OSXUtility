use app_core::windows_version::{WindowsVersionInfo, WindowsVersionProvider, WindowsVersionStatus};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsVersion;

impl WindowsVersionProvider for WindowsVersion {
    fn collect(&self) -> WindowsVersionStatus {
        #[cfg(windows)]
        {
            match collect_windows_version() {
                Ok(version) => WindowsVersionStatus::Available(version),
                Err(reason) => WindowsVersionStatus::Unavailable { reason },
            }
        }

        #[cfg(not(windows))]
        {
            WindowsVersionStatus::Unavailable {
                reason: "Windows 版本采集目前仅支持 Windows。".to_owned(),
            }
        }
    }
}

#[cfg(windows)]
fn collect_windows_version() -> Result<WindowsVersionInfo, String> {
    const KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let product_name = read_registry_string(KEY, "ProductName", false)?
        .ok_or_else(|| "注册表缺少 ProductName".to_owned())?;
    let current_build = read_registry_string(KEY, "CurrentBuildNumber", false)?
        .ok_or_else(|| "注册表缺少 CurrentBuildNumber".to_owned())?;
    let build_number = current_build
        .parse::<u32>()
        .map_err(|_| format!("无法解析 Windows build 编号：{current_build}"))?;
    let display_version = read_registry_string(KEY, "DisplayVersion", true)?;
    let release_id = read_registry_string(KEY, "ReleaseId", true)?;
    let update_build_revision = match read_registry_dword(KEY, "UBR") {
        Ok(value) => Some(value),
        Err(code) if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 => None,
        Err(code) => return Err(format!("读取 Windows UBR 注册表值失败，错误码 {code}")),
    };

    let is_server = product_name.to_ascii_lowercase().contains("server");
    let is_windows_10_or_later = build_number >= 10_240;
    let is_windows_11_or_later = !is_server && build_number >= 22_000;
    let version_label = if !is_server && is_windows_11_or_later {
        "Windows 11".to_owned()
    } else if !is_server && is_windows_10_or_later {
        "Windows 10".to_owned()
    } else {
        product_name.clone()
    };

    Ok(WindowsVersionInfo {
        product_name,
        version_label,
        display_version,
        release_id,
        build_number,
        update_build_revision,
        is_server,
        is_windows_10_or_later,
        is_windows_11_or_later,
    })
}

#[cfg(windows)]
fn read_registry_string(
    key: &str,
    value_name: &str,
    optional: bool,
) -> Result<Option<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

    let key_wide = to_wide(key);
    let value_wide = to_wide(value_name);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 && optional {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!("读取注册表 {value_name} 失败，错误码 {}", status.0));
    }
    let mut data = vec![0u16; byte_count.div_ceil(2) as usize];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(format!("读取注册表 {value_name} 失败，错误码 {}", status.0));
    }
    let end = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    Ok(Some(String::from_utf16_lossy(&data[..end])))
}

#[cfg(windows)]
fn read_registry_dword(key: &str, value_name: &str) -> Result<u32, u32> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};

    let key_wide = to_wide(key);
    let value_wide = to_wide(value_name);
    let mut data = 0u32;
    let mut byte_count = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key_wide.as_ptr()),
            PCWSTR::from_raw(value_wide.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(status.0);
    }
    Ok(data)
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
