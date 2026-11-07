use app_core::kudu_app_privacy::{
    merge_duplicate_records, normalize_identity, parse_filetime_unix_ms, record_usage,
    KuduAppPrivacyProvider, KuduAppPrivacyReport, KuduPrivacyCapability,
    KuduPrivacyCapabilityStatus, KuduPrivacyCapabilitySummary, KuduPrivacyConsent,
    KuduPrivacyRecord, KuduPrivacyRecordKind,
};
use std::time::{SystemTime, UNIX_EPOCH};

const CONSENT_STORE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore";
const MAX_RECORDS_PER_CAPABILITY: usize = 1_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduAppPrivacy;

impl KuduAppPrivacyProvider for WindowsKuduAppPrivacy {
    fn scan(&self) -> Result<KuduAppPrivacyReport, String> {
        #[cfg(windows)]
        {
            scan_app_privacy()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 应用隐私记录仅支持 Windows。".to_owned())
        }
    }

    fn open_settings(&self, capability: KuduPrivacyCapability) -> Result<(), String> {
        #[cfg(windows)]
        {
            use windows::core::PCWSTR;
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            let verb = "open"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect::<Vec<_>>();
            let uri = wide(capability.settings_uri());
            let result = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR(verb.as_ptr()),
                    PCWSTR(uri.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result.0 as isize > 32 {
                Ok(())
            } else {
                Err(format!(
                    "无法打开 Windows {}隐私设置（ShellExecuteW 返回值 {}）。",
                    capability.label(),
                    result.0 as isize
                ))
            }
        }
        #[cfg(not(windows))]
        {
            let _ = capability;
            Err("Kudu 应用隐私设置仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn scan_app_privacy() -> Result<KuduAppPrivacyReport, String> {
    let now_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;
    let mut capabilities = Vec::with_capacity(KuduPrivacyCapability::ALL.len());
    let mut records = Vec::new();
    for capability in KuduPrivacyCapability::ALL {
        capabilities.push(scan_capability(capability, now_unix_ms, &mut records));
    }
    Ok(KuduAppPrivacyReport {
        scanned_at_unix_ms: now_unix_ms,
        account: current_account(),
        capabilities,
        records: merge_duplicate_records(records),
    })
}

#[cfg(windows)]
fn scan_capability(
    capability: KuduPrivacyCapability,
    now_unix_ms: u64,
    records: &mut Vec<KuduPrivacyRecord>,
) -> KuduPrivacyCapabilitySummary {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    let mut summary = KuduPrivacyCapabilitySummary {
        capability,
        status: KuduPrivacyCapabilityStatus::Available,
        user_consent: KuduPrivacyConsent::Unknown,
        desktop_consent: KuduPrivacyConsent::Unknown,
        device_consent: KuduPrivacyConsent::Unknown,
        truncated: false,
    };
    let path = format!("{CONSENT_STORE}\\{}", capability.key());
    match open_registry_key(HKEY_CURRENT_USER, &path) {
        Ok(None) => summary.status = KuduPrivacyCapabilityStatus::Missing,
        Err(_) => summary.status = KuduPrivacyCapabilityStatus::Unavailable,
        Ok(Some(root)) => {
            summary.user_consent = read_string_value(root.0, "Value")
                .map(|value| KuduPrivacyConsent::parse(Some(&value)))
                .unwrap_or_default();
            match enum_subkey_names(root.0) {
                Ok(children) => {
                    summary.truncated = children.len() > MAX_RECORDS_PER_CAPABILITY;
                    let mut count = 0usize;
                    for child_name in children.into_iter().take(MAX_RECORDS_PER_CAPABILITY) {
                        match open_registry_child(root.0, &child_name) {
                            Ok(None) | Err(_) => {
                                summary.status = KuduPrivacyCapabilityStatus::Partial
                            }
                            Ok(Some(child)) if child_name.eq_ignore_ascii_case("NonPackaged") => {
                                summary.desktop_consent = read_string_value(child.0, "Value")
                                    .map(|value| KuduPrivacyConsent::parse(Some(&value)))
                                    .unwrap_or_default();
                                match enum_subkey_names(child.0) {
                                    Ok(apps) => {
                                        summary.truncated |=
                                            apps.len() > MAX_RECORDS_PER_CAPABILITY;
                                        for identity in
                                            apps.into_iter().take(MAX_RECORDS_PER_CAPABILITY)
                                        {
                                            if count >= MAX_RECORDS_PER_CAPABILITY {
                                                summary.truncated = true;
                                                break;
                                            }
                                            match open_registry_child(child.0, &identity) {
                                                Ok(Some(key)) => {
                                                    match build_record(
                                                        capability,
                                                        KuduPrivacyRecordKind::Desktop,
                                                        &identity,
                                                        key.0,
                                                        now_unix_ms,
                                                    ) {
                                                        Some(record) => {
                                                            records.push(record);
                                                            count += 1;
                                                        }
                                                        None => {
                                                            summary.status =
                                                                KuduPrivacyCapabilityStatus::Partial
                                                        }
                                                    }
                                                }
                                                Ok(None) | Err(_) => {
                                                    summary.status =
                                                        KuduPrivacyCapabilityStatus::Partial
                                                }
                                            }
                                        }
                                    }
                                    Err(_) => summary.status = KuduPrivacyCapabilityStatus::Partial,
                                }
                            }
                            Ok(Some(key)) => {
                                if count >= MAX_RECORDS_PER_CAPABILITY {
                                    summary.truncated = true;
                                    continue;
                                }
                                match build_record(
                                    capability,
                                    KuduPrivacyRecordKind::Packaged,
                                    &child_name,
                                    key.0,
                                    now_unix_ms,
                                ) {
                                    Some(record) => {
                                        records.push(record);
                                        count += 1;
                                    }
                                    None => summary.status = KuduPrivacyCapabilityStatus::Partial,
                                }
                            }
                        }
                    }
                }
                Err(_) => summary.status = KuduPrivacyCapabilityStatus::Partial,
            }
        }
    }

    match open_registry_key(HKEY_LOCAL_MACHINE, &path) {
        Ok(Some(device)) => {
            summary.device_consent = read_string_value(device.0, "Value")
                .map(|value| KuduPrivacyConsent::parse(Some(&value)))
                .unwrap_or_default();
        }
        Ok(None) => {}
        Err(_) if summary.status != KuduPrivacyCapabilityStatus::Unavailable => {
            summary.status = KuduPrivacyCapabilityStatus::Partial;
        }
        Err(_) => {}
    }
    summary
}

#[cfg(windows)]
fn build_record(
    capability: KuduPrivacyCapability,
    kind: KuduPrivacyRecordKind,
    raw_identity: &str,
    key: windows::Win32::System::Registry::HKEY,
    now_unix_ms: u64,
) -> Option<KuduPrivacyRecord> {
    let (identity, name) = normalize_identity(kind, raw_identity)?;
    let raw_start = read_qword_value(key, "LastUsedTimeStart");
    let raw_end = read_qword_value(key, "LastUsedTimeStop");
    let last_access_unix_ms = parse_filetime_unix_ms(raw_start, now_unix_ms);
    let last_end_unix_ms = parse_filetime_unix_ms(raw_end, now_unix_ms);
    Some(KuduPrivacyRecord {
        id: format!("{}:{kind:?}:{}", capability.key(), identity.to_lowercase()),
        capability,
        kind,
        name,
        identity,
        consent: read_string_value(key, "Value")
            .as_deref()
            .map(|value| KuduPrivacyConsent::parse(Some(value)))
            .unwrap_or_default(),
        last_access_unix_ms,
        last_end_unix_ms,
        usage: record_usage(last_access_unix_ms, last_end_unix_ms, raw_end),
    })
}

#[cfg(windows)]
fn current_account() -> String {
    match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(domain), Ok(user)) if !domain.is_empty() && !user.is_empty() => {
            format!("{domain}\\{user}")
        }
        (_, Ok(user)) => user,
        _ => String::new(),
    }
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
fn open_registry_key(
    hive: windows::Win32::System::Registry::HKEY,
    path: &str,
) -> Result<Option<RegistryKey>, u32> {
    let path = wide(path);
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        windows::Win32::System::Registry::RegOpenKeyExW(
            hive,
            windows::core::PCWSTR::from_raw(path.as_ptr()),
            0,
            windows::Win32::System::Registry::KEY_READ,
            &mut key,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        Ok(None)
    } else if status.0 != 0 {
        Err(status.0 as u32)
    } else {
        Ok(Some(RegistryKey(key)))
    }
}

#[cfg(windows)]
fn open_registry_child(
    parent: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<Option<RegistryKey>, u32> {
    let name = wide(name);
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        windows::Win32::System::Registry::RegOpenKeyExW(
            parent,
            windows::core::PCWSTR::from_raw(name.as_ptr()),
            0,
            windows::Win32::System::Registry::KEY_READ,
            &mut key,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        Ok(None)
    } else if status.0 != 0 {
        Err(status.0 as u32)
    } else {
        Ok(Some(RegistryKey(key)))
    }
}

#[cfg(windows)]
fn enum_subkey_names(key: windows::Win32::System::Registry::HKEY) -> Result<Vec<String>, u32> {
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    let mut names = Vec::new();
    let mut index = 0_u32;
    let mut buffer = vec![0_u16; 32 * 1024];
    loop {
        let mut length = buffer.len() as u32;
        let status = unsafe {
            windows::Win32::System::Registry::RegEnumKeyExW(
                key,
                index,
                windows::core::PWSTR::from_raw(buffer.as_mut_ptr()),
                &mut length,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        if status.0 != 0 {
            return Err(status.0 as u32);
        }
        names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        if names.len() > MAX_RECORDS_PER_CAPABILITY {
            break;
        }
        index = index.saturating_add(1);
    }
    Ok(names)
}

#[cfg(windows)]
fn read_string_value(key: windows::Win32::System::Registry::HKEY, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};
    let (value_type, bytes) = read_registry_value(key, name)?;
    if value_type != REG_SZ.0 && value_type != REG_EXPAND_SZ.0 {
        return None;
    }
    let units = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|unit| *unit != 0)
        .collect::<Vec<_>>();
    Some(String::from_utf16_lossy(&units))
}

#[cfg(windows)]
fn read_qword_value(key: windows::Win32::System::Registry::HKEY, name: &str) -> Option<u64> {
    use windows::Win32::System::Registry::{REG_DWORD, REG_QWORD};
    let (value_type, bytes) = read_registry_value(key, name)?;
    match value_type {
        value if value == REG_QWORD.0 && bytes.len() == 8 => {
            Some(u64::from_le_bytes(bytes.try_into().ok()?))
        }
        value if value == REG_DWORD.0 && bytes.len() == 4 => {
            Some(u64::from(u32::from_le_bytes(bytes.try_into().ok()?)))
        }
        _ => None,
    }
}

#[cfg(windows)]
fn read_registry_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Option<(u32, Vec<u8>)> {
    let name = wide(name);
    let mut value_type = windows::Win32::System::Registry::REG_VALUE_TYPE(0);
    let mut size = 0_u32;
    let status = unsafe {
        windows::Win32::System::Registry::RegQueryValueExW(
            key,
            windows::core::PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if status.0 != 0 || size > 64 * 1024 {
        return None;
    }
    let mut bytes = vec![0_u8; size as usize];
    let status = unsafe {
        windows::Win32::System::Registry::RegQueryValueExW(
            key,
            windows::core::PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status.0 != 0 || size as usize > bytes.len() {
        return None;
    }
    bytes.truncate(size as usize);
    Some((value_type.0, bytes))
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}
