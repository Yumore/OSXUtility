use app_core::{
    error::AppError,
    win11_debloat_backup::{Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot},
    win11_debloat_regfile::Win11DebloatRegistryCapturePlan,
};

const MAX_SNAPSHOT_NODES: usize = 50_000;
const MAX_SNAPSHOT_VALUES: usize = 50_000;
const MAX_REGISTRY_VALUE_BYTES: usize = 1024 * 1024;
const MAX_CAPTURED_VALUE_BYTES: usize = 4 * 1024 * 1024;
const MAX_REGISTRY_VALUE_NAME_UNITS: usize = 16_384;

#[derive(Default)]
struct CaptureProgress {
    nodes: usize,
    values: usize,
    bytes: usize,
}

#[cfg(windows)]
pub fn capture_win11_debloat_registry_snapshots(
    plans: &[Win11DebloatRegistryCapturePlan],
) -> Result<Vec<Win11DebloatRegistryKeySnapshot>, AppError> {
    let mut progress = CaptureProgress::default();
    let snapshots = plans
        .iter()
        .map(|plan| {
            capture_key(
                &plan.key_path,
                plan.capture_all_values,
                &plan.value_names,
                plan.include_subkeys,
                0,
                &mut progress,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let json_bytes = serde_json::to_vec(&snapshots)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 快照失败：{error}")))?;
    if json_bytes.len() > app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES {
        return Err(AppError::new("Win11Debloat 注册表快照超过 32 MiB 限制。"));
    }
    Ok(snapshots)
}

#[cfg(windows)]
pub fn capture_ccleaner_registry_snapshot(
    path: &str,
) -> Result<Win11DebloatRegistryKeySnapshot, AppError> {
    let (hive, key) = path
        .split_once('\\')
        .ok_or_else(|| AppError::new("C Cleaner Plus 注册表路径无效。"))?;
    let normalized = match hive.to_ascii_uppercase().as_str() {
        "HKLM" => "HKEY_LOCAL_MACHINE",
        "HKCU" => "HKEY_CURRENT_USER",
        _ => return Err(AppError::new("C Cleaner Plus 注册表根键不受支持。")),
    };
    let canonical = format!("{normalized}\\{key}");
    let (_, subkey) = split_registry_path(&canonical)?;
    let plan = Win11DebloatRegistryCapturePlan {
        key_path: canonical.clone(),
        capture_all_values: true,
        value_names: Default::default(),
        include_subkeys: true,
    };
    let mut snapshots = capture_win11_debloat_registry_snapshots(&[plan])?;
    let snapshot = snapshots
        .pop()
        .ok_or_else(|| AppError::new("未能生成 C Cleaner Plus 注册表快照。"))?;
    if !snapshot.exists || snapshot.path != canonical {
        return Err(AppError::new(format!(
            "注册表键在扫描后发生变化：{hive}\\{subkey}。"
        )));
    }
    Ok(snapshot)
}

pub fn is_safe_ccleaner_registry_target(path: &str) -> bool {
    let Some((hive, key)) = path.split_once('\\') else {
        return false;
    };
    let key_lower = key.to_ascii_lowercase();
    let (allowed, suffix) = if hive.eq_ignore_ascii_case("HKLM") {
        let roots = [
            r"software\microsoft\windows\currentversion\uninstall\",
            r"software\wow6432node\microsoft\windows\currentversion\uninstall\",
            r"software\",
        ];
        let allowed = roots.iter().find(|root| key_lower.starts_with(**root));
        (allowed.is_some(), allowed.map(|root| &key[root.len()..]))
    } else if hive.eq_ignore_ascii_case("HKCU") {
        let roots = [
            r"software\microsoft\windows\currentversion\uninstall\",
            r"software\wow6432node\microsoft\windows\currentversion\uninstall\",
            r"software\",
        ];
        let allowed = roots.iter().find(|root| key_lower.starts_with(**root));
        (allowed.is_some(), allowed.map(|root| &key[root.len()..]))
    } else {
        (false, None)
    };
    if !allowed {
        return false;
    }
    let Some(suffix) = suffix else {
        return false;
    };
    let segments = suffix.split('\\').collect::<Vec<_>>();
    segments.len() == 1
        && !matches!(
            segments[0].to_ascii_lowercase().as_str(),
            "microsoft" | "windows" | "policies" | "classes" | "wow6432node" | "system"
        )
        && segments.iter().all(|part| {
            !part.is_empty()
                && *part != "."
                && *part != ".."
                && !part
                    .chars()
                    .any(|ch| ch.is_control() || matches!(ch, '/' | ':' | '\0'))
        })
        && key.len() <= 2048
}

#[cfg(not(windows))]
pub fn capture_ccleaner_registry_snapshot(
    _path: &str,
) -> Result<Win11DebloatRegistryKeySnapshot, AppError> {
    Err(AppError::new("C Cleaner Plus 注册表快照仅支持 Windows。"))
}

#[cfg(not(windows))]
pub fn capture_win11_debloat_registry_snapshots(
    _plans: &[Win11DebloatRegistryCapturePlan],
) -> Result<Vec<Win11DebloatRegistryKeySnapshot>, AppError> {
    Err(AppError::new("Win11Debloat 注册表快照目前仅支持 Windows。"))
}

#[cfg(windows)]
fn capture_key(
    path: &str,
    capture_all_values: bool,
    value_names: &std::collections::BTreeSet<String>,
    include_subkeys: bool,
    depth: usize,
    progress: &mut CaptureProgress,
) -> Result<Win11DebloatRegistryKeySnapshot, AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{
            RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
            HKEY_USERS, KEY_READ,
        },
    };

    progress.nodes += 1;
    if progress.nodes > MAX_SNAPSHOT_NODES || depth > 64 {
        return Err(AppError::new(
            "Win11Debloat 注册表快照超过节点或递归层级限制。",
        ));
    }
    progress.add_bytes(path.len())?;
    let (root_name, subkey_path) = split_registry_path(path)?;
    let root = match root_name.to_ascii_uppercase().as_str() {
        "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        "HKEY_USERS" => HKEY_USERS,
        _ => return Err(AppError::new("Win11Debloat 注册表根键不受支持。")),
    };
    let wide_path = subkey_path.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 == 2 {
        return Ok(Win11DebloatRegistryKeySnapshot {
            path: path.to_owned(),
            exists: false,
            values: Vec::new(),
            sub_keys: Vec::new(),
        });
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Win11Debloat 注册表键失败：{path}（Win32 {}）。",
            status.0
        )));
    }
    let _key_guard = RegistryKeyGuard(key);
    let values = capture_values(key, capture_all_values, value_names, progress)?;
    let sub_keys = if include_subkeys {
        enumerate_subkeys(key)?
            .into_iter()
            .map(|name| {
                let child_path = format!("{path}\\{name}");
                let snapshot = capture_key(
                    &child_path,
                    true,
                    &Default::default(),
                    true,
                    depth + 1,
                    progress,
                )?;
                if !snapshot.exists {
                    return Err(AppError::new(format!(
                        "捕获 Win11Debloat 子键时注册表内容已变化：{child_path}。"
                    )));
                }
                Ok(snapshot)
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok(Win11DebloatRegistryKeySnapshot {
        path: path.to_owned(),
        exists: true,
        values,
        sub_keys,
    })
}

#[cfg(windows)]
fn capture_values(
    key: windows::Win32::System::Registry::HKEY,
    capture_all_values: bool,
    value_names: &std::collections::BTreeSet<String>,
    progress: &mut CaptureProgress,
) -> Result<Vec<Win11DebloatRegistryValueSnapshot>, AppError> {
    let names = if capture_all_values {
        enumerate_value_names(key)?
    } else {
        value_names.iter().cloned().collect()
    };
    names
        .into_iter()
        .map(|name| {
            progress.values += 1;
            if progress.values > MAX_SNAPSHOT_VALUES {
                return Err(AppError::new("Win11Debloat 注册表快照包含过多的注册表值。"));
            }
            progress.add_bytes(name.len())?;
            read_value(key, &name, progress)
        })
        .collect()
}

#[cfg(windows)]
fn enumerate_value_names(
    key: windows::Win32::System::Registry::HKEY,
) -> Result<Vec<String>, AppError> {
    use windows::{core::PWSTR, Win32::System::Registry::RegEnumValueW};
    let mut values = Vec::new();
    for index in 0..MAX_SNAPSHOT_NODES as u32 {
        let mut name = vec![0u16; MAX_REGISTRY_VALUE_NAME_UNITS];
        let mut name_len = name.len() as u32;
        let status = unsafe {
            RegEnumValueW(
                key,
                index,
                PWSTR::from_raw(name.as_mut_ptr()),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status.0 == 259 {
            return Ok(values);
        }
        if status.0 != 0 {
            return Err(AppError::new(format!(
                "枚举 Win11Debloat 注册表值失败（Win32 {}）。",
                status.0
            )));
        }
        values.push(String::from_utf16_lossy(&name[..name_len as usize]));
    }
    Err(AppError::new("Win11Debloat 注册表键包含过多的值名称。"))
}

#[cfg(windows)]
fn enumerate_subkeys(key: windows::Win32::System::Registry::HKEY) -> Result<Vec<String>, AppError> {
    use windows::{core::PWSTR, Win32::System::Registry::RegEnumKeyExW};
    let mut names = Vec::new();
    for index in 0..MAX_SNAPSHOT_NODES as u32 {
        let mut name = vec![0u16; MAX_REGISTRY_VALUE_NAME_UNITS];
        let mut name_len = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index,
                PWSTR::from_raw(name.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 == 259 {
            return Ok(names);
        }
        if status.0 != 0 {
            return Err(AppError::new(format!(
                "枚举 Win11Debloat 注册表子键失败（Win32 {}）。",
                status.0
            )));
        }
        names.push(String::from_utf16_lossy(&name[..name_len as usize]));
    }
    Err(AppError::new("Win11Debloat 注册表键包含过多的子键。"))
}

#[cfg(windows)]
fn read_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
    progress: &mut CaptureProgress,
) -> Result<Win11DebloatRegistryValueSnapshot, AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegQueryValueExW, REG_VALUE_TYPE},
    };
    let wide_name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if status.0 == 2 {
        return Ok(Win11DebloatRegistryValueSnapshot {
            name: name.to_owned(),
            exists: false,
            kind: None,
            data: None,
        });
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Win11Debloat 注册表值长度失败（Win32 {}）。",
            status.0
        )));
    }
    if size as usize > MAX_REGISTRY_VALUE_BYTES {
        return Err(AppError::new(format!(
            "Win11Debloat 注册表值超过 1 MiB 限制：{name}。"
        )));
    }
    let mut bytes = vec![0u8; (size as usize).max(1)];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status.0 != 0 || size as usize > bytes.len() {
        return Err(AppError::new(format!(
            "读取 Win11Debloat 注册表值失败或值在捕获期间发生变化（Win32 {}）。",
            status.0
        )));
    }
    progress.add_bytes(size as usize)?;
    bytes.truncate(size as usize);
    let (kind_name, data) = decode_registry_value(kind.0, &bytes)?;
    Ok(Win11DebloatRegistryValueSnapshot {
        name: name.to_owned(),
        exists: true,
        kind: Some(kind_name.to_owned()),
        data: Some(data),
    })
}

impl CaptureProgress {
    fn add_bytes(&mut self, amount: usize) -> Result<(), AppError> {
        self.bytes = self
            .bytes
            .checked_add(amount)
            .ok_or_else(|| AppError::new("Win11Debloat 快照大小超出限制。"))?;
        if self.bytes > MAX_CAPTURED_VALUE_BYTES {
            return Err(AppError::new(
                "Win11Debloat 注册表快照原始数据超过 4 MiB 限制。",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod ccleaner_target_tests {
    use super::is_safe_ccleaner_registry_target;

    #[test]
    fn ccleaner_registry_targets_are_limited_to_single_app_keys() {
        assert!(is_safe_ccleaner_registry_target(
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\CCleaner"
        ));
        assert!(is_safe_ccleaner_registry_target(r"HKCU\Software\Piriform"));
        assert!(is_safe_ccleaner_registry_target(r"HKLM\SOFTWARE\CCleaner"));
        assert!(!is_safe_ccleaner_registry_target(r"HKLM\SOFTWARE"));
        assert!(!is_safe_ccleaner_registry_target(
            r"HKLM\SOFTWARE\Microsoft"
        ));
        assert!(!is_safe_ccleaner_registry_target(
            r"HKLM\SYSTEM\CurrentControlSet\Services\Example"
        ));
        assert!(!is_safe_ccleaner_registry_target(
            r"HKCU\Software\..\Windows"
        ));
        assert!(!is_safe_ccleaner_registry_target(
            r"HKCU\Software\App\Nested"
        ));
    }
}

#[cfg(any(windows, test))]
fn split_registry_path(path: &str) -> Result<(&str, &str), AppError> {
    let (root, key) = path
        .split_once('\\')
        .ok_or_else(|| AppError::new("Win11Debloat 注册表路径无效。"))?;
    if key.is_empty()
        || path.len() > 2048
        || path.contains('\0')
        || path.contains('/')
        || path.chars().any(char::is_control)
        || key
            .split('\\')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(AppError::new(format!(
            "Win11Debloat 注册表路径不受支持：{path}。"
        )));
    }
    Ok((root, key))
}

fn decode_registry_value(
    kind: u32,
    bytes: &[u8],
) -> Result<(&'static str, serde_json::Value), AppError> {
    match kind {
        1 | 2 => Ok((
            if kind == 1 { "String" } else { "ExpandString" },
            serde_json::Value::String(decode_wide_string(bytes)?),
        )),
        3 => Ok((
            "Binary",
            serde_json::Value::Array(
                bytes
                    .iter()
                    .map(|byte| serde_json::Value::from(*byte))
                    .collect(),
            ),
        )),
        4 if bytes.len() == 4 => Ok((
            "DWord",
            serde_json::Value::from(u32::from_le_bytes(
                bytes.try_into().expect("length checked"),
            )),
        )),
        7 => {
            let text = decode_wide_units(bytes)?;
            let strings = text
                .split(|unit| *unit == 0)
                .filter(|part| !part.is_empty())
                .map(|part| {
                    String::from_utf16(part)
                        .map(serde_json::Value::String)
                        .map_err(|_| {
                            AppError::new("Win11Debloat REG_MULTI_SZ 数据不是有效 UTF-16。")
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(("MultiString", serde_json::Value::Array(strings)))
        }
        11 if bytes.len() == 8 => Ok((
            "QWord",
            serde_json::Value::from(u64::from_le_bytes(
                bytes.try_into().expect("length checked"),
            )),
        )),
        _ => Err(AppError::new(format!(
            "Win11Debloat 注册表值类型或长度不受支持：{kind}。"
        ))),
    }
}

fn decode_wide_string(bytes: &[u8]) -> Result<String, AppError> {
    let units = decode_wide_units(bytes)?;
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16(&units[..end])
        .map_err(|_| AppError::new("Win11Debloat 注册表字符串不是有效 UTF-16。"))
}

fn decode_wide_units(bytes: &[u8]) -> Result<Vec<u16>, AppError> {
    if bytes.len() % 2 != 0 {
        return Err(AppError::new("Win11Debloat 注册表 UTF-16 数据长度无效。"));
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::{
        decode_registry_value, split_registry_path, CaptureProgress, MAX_CAPTURED_VALUE_BYTES,
    };

    #[test]
    fn decodes_supported_registry_value_types() {
        assert_eq!(
            decode_registry_value(1, &[b'a', 0, 0, 0]).expect("string"),
            ("String", serde_json::json!("a"))
        );
        assert_eq!(
            decode_registry_value(4, &42u32.to_le_bytes()).expect("dword"),
            ("DWord", serde_json::json!(42))
        );
        assert_eq!(
            decode_registry_value(3, &[1, 255]).expect("binary"),
            ("Binary", serde_json::json!([1, 255]))
        );
        assert_eq!(
            decode_registry_value(7, &[b'a', 0, 0, 0, b'b', 0, 0, 0, 0, 0, 0, 0])
                .expect("multi-string"),
            ("MultiString", serde_json::json!(["a", "b"]))
        );
    }

    #[test]
    fn rejects_unsupported_or_malformed_registry_value_types() {
        assert!(decode_registry_value(0, &[1]).is_err());
        assert!(decode_registry_value(4, &[1, 2]).is_err());
        assert!(decode_registry_value(11, &[1, 2]).is_err());
        assert!(decode_registry_value(1, &[0xff, 0xd8]).is_err());
        assert!(decode_registry_value(7, &[0xff, 0xd8, 0, 0]).is_err());
    }

    #[test]
    fn rejects_unsafe_registry_paths_and_capture_overflow() {
        assert!(split_registry_path(r"HKEY_CURRENT_USER\Software\Safe").is_ok());
        assert!(split_registry_path(r"HKEY_CURRENT_USER\..\Escape").is_err());
        assert!(split_registry_path(r"HKEY_CURRENT_USER/Software").is_err());
        assert!(split_registry_path("HKEY_CURRENT_USER\\Software\\line\nbreak").is_err());

        let mut progress = CaptureProgress::default();
        assert!(progress.add_bytes(MAX_CAPTURED_VALUE_BYTES).is_ok());
        assert!(progress.add_bytes(1).is_err());
    }
}
