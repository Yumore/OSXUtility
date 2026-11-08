use app_core::c_cleaner_uninstall::{
    classify_uninstall_entry, SoftwareUninstallAudit, SoftwareUninstallEntry, MAX_UNINSTALL_ENTRIES,
};
use app_core::error::AppError;
use std::collections::{HashMap, HashSet};
use std::time::UNIX_EPOCH;

const MAX_KUDU_UNINSTALL_ENTRIES: usize = 5_000;

pub fn scan_software_uninstall_inventory() -> Result<SoftwareUninstallAudit, AppError> {
    scan_uninstall_inventory(MAX_UNINSTALL_ENTRIES)
}

pub fn scan_kudu_uninstaller_inventory() -> Result<SoftwareUninstallAudit, AppError> {
    scan_uninstall_inventory(MAX_KUDU_UNINSTALL_ENTRIES)
}

fn scan_uninstall_inventory(max_entries: usize) -> Result<SoftwareUninstallAudit, AppError> {
    #[cfg(windows)]
    {
        scan_windows_uninstall_inventory(max_entries)
    }
    #[cfg(not(windows))]
    {
        let _ = max_entries;
        Err(AppError::new("Windows 已安装程序卸载清单仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn scan_windows_uninstall_inventory(
    max_entries: usize,
) -> Result<SoftwareUninstallAudit, AppError> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    const ROOTS: [(HKEY, &str, &str); 4] = [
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
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "HKCU",
            "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];

    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let prefetch_launch_times = collect_prefetch_launch_times();
    let mut entries = Vec::new();
    let mut scan_errors = Vec::new();
    let mut scan_error_count = 0usize;
    let mut seen = std::collections::HashSet::new();
    for (hive, hive_name, root_path) in ROOTS {
        let root_wide = to_wide(root_path);
        let mut root_handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                hive,
                PCWSTR::from_raw(root_wide.as_ptr()),
                0,
                KEY_READ,
                &mut root_handle,
            )
        };
        if status.0 != 0 {
            if status.0 != 2 && status.0 != 3 {
                push_error(
                    &mut scan_errors,
                    &mut scan_error_count,
                    format!(
                        "无法打开 {hive_name}\\{root_path}（Windows 错误 {}）。",
                        status.0
                    ),
                );
            }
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
                push_error(
                    &mut scan_errors,
                    &mut scan_error_count,
                    format!(
                        "枚举 {hive_name}\\{root_path} 第 {index} 项失败（Windows 错误 {}）。",
                        status.0
                    ),
                );
                continue;
            }
            let child_name = String::from_utf16_lossy(&child_name[..child_len as usize]);
            let child_wide = to_wide(&child_name);
            let mut child_handle = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    root_key.0,
                    PCWSTR::from_raw(child_wide.as_ptr()),
                    0,
                    KEY_READ,
                    &mut child_handle,
                )
            };
            if status.0 != 0 {
                push_error(
                    &mut scan_errors,
                    &mut scan_error_count,
                    format!(
                        "打开 {hive_name}\\{root_path}\\{child_name} 失败（Windows 错误 {}）。",
                        status.0
                    ),
                );
                continue;
            }
            let child_key = RegistryKey(child_handle);
            let name = match read_registry_string(child_key.0, "DisplayName") {
                Ok(Some(name)) if !name.trim().is_empty() => name,
                Ok(_) => continue,
                Err(error) => {
                    push_error(&mut scan_errors, &mut scan_error_count, error.to_string());
                    continue;
                }
            };
            let publisher = read_registry_string(child_key.0, "Publisher")
                .ok()
                .flatten()
                .unwrap_or_default();
            let version = read_registry_string(child_key.0, "DisplayVersion")
                .ok()
                .flatten()
                .unwrap_or_default();
            let install_date = read_registry_string(child_key.0, "InstallDate")
                .ok()
                .flatten()
                .unwrap_or_default();
            let estimated_size_bytes = read_registry_dword(child_key.0, "EstimatedSize")
                .ok()
                .flatten()
                .filter(|kilobytes| *kilobytes > 0)
                .map(|kilobytes| u64::from(kilobytes).saturating_mul(1024));
            let system_component = read_registry_dword(child_key.0, "SystemComponent")
                .ok()
                .flatten()
                == Some(1);
            let windows_installer = read_registry_dword(child_key.0, "WindowsInstaller")
                .ok()
                .flatten()
                == Some(1);
            let direct_install_location = read_registry_string(child_key.0, "InstallLocation")
                .ok()
                .flatten()
                .unwrap_or_default();
            let uninstall_command = read_registry_string(child_key.0, "UninstallString")
                .ok()
                .flatten()
                .unwrap_or_default();
            let quiet_uninstall_command = read_registry_string(child_key.0, "QuietUninstallString")
                .ok()
                .flatten()
                .unwrap_or_default();
            let icon = read_registry_string(child_key.0, "DisplayIcon")
                .ok()
                .flatten()
                .unwrap_or_default();
            let install_location = infer_install_location(
                &name,
                &publisher,
                &direct_install_location,
                &uninstall_command,
                &icon,
            );
            let icon_path = icon
                .split(',')
                .next()
                .unwrap_or_default()
                .trim()
                .trim_matches('"')
                .to_owned();
            let registry_path = format!("{hive_name}\\{root_path}\\{child_name}");
            let dedupe_key = (name.clone(), publisher.clone(), install_location.clone());
            if !seen.insert(dedupe_key) {
                continue;
            }
            let (category, risk_kind, risk_reason) = classify_uninstall_entry(
                &name,
                &publisher,
                &install_location,
                &registry_path,
                &system_root,
            );
            entries.push(SoftwareUninstallEntry {
                name,
                version,
                install_date,
                publisher,
                estimated_size_bytes,
                system_component,
                windows_installer,
                direct_install_location,
                install_location,
                uninstall_command,
                quiet_uninstall_command,
                icon_path,
                registry_path,
                last_used_ms: None,
                category,
                risk_kind,
                risk_reason,
            });
        }
    }
    for entry in &mut entries {
        entry.last_used_ms = prefetch_last_used_ms(entry, &prefetch_launch_times);
    }
    entries.sort_by(|left, right| {
        (left.category != "用户")
            .cmp(&(right.category != "用户"))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    let omitted_count = entries.len().saturating_sub(max_entries);
    entries.truncate(max_entries);
    Ok(SoftwareUninstallAudit {
        entries,
        scan_errors,
        scan_error_count,
        omitted_count,
    })
}

#[cfg(windows)]
fn collect_prefetch_launch_times() -> HashMap<String, u64> {
    let prefetch_directory = std::env::var("SystemRoot")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Windows"))
        .join("Prefetch");
    let Ok(entries) = std::fs::read_dir(prefetch_directory) else {
        return HashMap::new();
    };
    let mut launch_times = HashMap::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|file_type| file_type.is_file()) {
            continue;
        }
        let Some(executable_name) =
            parse_prefetch_executable_name(&entry.file_name().to_string_lossy())
        else {
            continue;
        };
        let Ok(modified) = entry.metadata().and_then(|metadata| metadata.modified()) else {
            continue;
        };
        let Ok(age) = modified.duration_since(UNIX_EPOCH) else {
            continue;
        };
        let modified_ms = age.as_millis().min(u128::from(u64::MAX)) as u64;
        launch_times
            .entry(executable_name)
            .and_modify(|latest: &mut u64| *latest = (*latest).max(modified_ms))
            .or_insert(modified_ms);
    }
    launch_times
}

#[cfg(not(windows))]
fn collect_prefetch_launch_times() -> HashMap<String, u64> {
    HashMap::new()
}

fn parse_prefetch_executable_name(filename: &str) -> Option<String> {
    let (filename, extension) = filename.rsplit_once('.')?;
    if !extension.eq_ignore_ascii_case("pf") {
        return None;
    }
    let (executable_name, _) = filename.rsplit_once('-')?;
    let executable_name = executable_name
        .rsplit_once('.')
        .filter(|(_, extension)| extension.eq_ignore_ascii_case("exe"))
        .map(|(stem, _)| stem)
        .unwrap_or(executable_name);
    (!executable_name.is_empty()).then(|| executable_name.to_lowercase())
}

fn prefetch_last_used_ms(
    application: &SoftwareUninstallEntry,
    launch_times: &HashMap<String, u64>,
) -> Option<u64> {
    if launch_times.is_empty() {
        return None;
    }
    let mut names = Vec::new();
    if let Some(icon_name) = executable_name_from_path(&application.icon_path) {
        names.push(icon_name);
    }
    if let Some(folder_name) = path_file_name(&application.install_location) {
        if folder_name.chars().count() >= 2 {
            names.push(folder_name.to_lowercase());
        }
    }
    let name = application.name.to_lowercase();
    let name_without_version = strip_trailing_version(&name);
    if name_without_version.chars().count() >= 3 {
        names.push(
            name_without_version
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect(),
        );
        if let Some(first_word) = name_without_version
            .split(|character: char| character.is_whitespace() || "-_.()".contains(character))
            .next()
            .filter(|word| word.chars().count() >= 3)
        {
            names.push(first_word.to_owned());
        }
    }
    let mut seen = HashSet::new();
    let mut latest = 0;
    for name in names.into_iter().map(|name| name.to_lowercase()) {
        if !seen.insert(name.clone()) {
            continue;
        }
        if let Some(exact) = launch_times.get(&name) {
            latest = latest.max(*exact);
        }
        for (prefetch_name, modified_ms) in launch_times {
            if (prefetch_name.starts_with(&name) || name.starts_with(prefetch_name))
                && *modified_ms > latest
            {
                latest = *modified_ms;
            }
        }
    }
    Some(latest)
}

fn executable_name_from_path(path: &str) -> Option<String> {
    let path = path.trim().trim_matches('"').split(',').next()?;
    let file_name = path_file_name(path)?;
    let (stem, extension) = file_name.rsplit_once('.')?;
    (extension.eq_ignore_ascii_case("exe") && !stem.is_empty()).then(|| stem.to_lowercase())
}

fn path_file_name(path: &str) -> Option<&str> {
    path.trim()
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
}

fn strip_trailing_version(name: &str) -> &str {
    let Some((base, suffix)) = name.rsplit_once(char::is_whitespace) else {
        return name;
    };
    if !suffix.is_empty()
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        base.trim_end()
    } else {
        name
    }
}

#[cfg(windows)]
fn read_registry_dword(
    key: windows::Win32::System::Registry::HKEY,
    value_name: &str,
) -> Result<Option<u32>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD, REG_VALUE_TYPE};

    let value_name = to_wide(value_name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_count = 0_u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取卸载清单注册表值失败（Windows 错误 {}）。",
            status.0
        )));
    }
    if value_type.0 != REG_DWORD.0 || byte_count != std::mem::size_of::<u32>() as u32 {
        return Ok(None);
    }
    let mut bytes = [0_u8; 4];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 || value_type.0 != REG_DWORD.0 || byte_count != bytes.len() as u32 {
        return Err(AppError::new(format!(
            "读取卸载清单注册表值失败（Windows 错误 {}）。",
            status.0
        )));
    }
    Ok(Some(u32::from_le_bytes(bytes)))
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
fn read_registry_string(
    key: windows::Win32::System::Registry::HKEY,
    value_name: &str,
) -> Result<Option<String>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let value_name = to_wide(value_name);
    let mut value_type = REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取卸载清单注册表值失败（Windows 错误 {}）。",
            status.0
        )));
    }
    if !matches!(value_type.0, value if value == REG_SZ.0 || value == REG_EXPAND_SZ.0)
        || byte_count == 0
        || byte_count > 1024 * 1024
    {
        return Ok(None);
    }
    let mut bytes = vec![0u8; byte_count as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取卸载清单注册表值失败（Windows 错误 {}）。",
            status.0
        )));
    }
    bytes.truncate(byte_count as usize);
    let units = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|unit| *unit != 0)
        .collect::<Vec<_>>();
    let value = String::from_utf16_lossy(&units).trim().to_owned();
    if value_type.0 == REG_EXPAND_SZ.0 {
        let expanded = expand_environment_variables(&value);
        Ok(Some(expanded))
    } else {
        Ok(Some(value))
    }
}

#[cfg(windows)]
fn expand_environment_variables(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let variable = &after[..end];
        if let Some(value) = std::env::var_os(variable) {
            output.push_str(&value.to_string_lossy());
        } else {
            output.push('%');
            output.push_str(variable);
            output.push('%');
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

#[cfg(windows)]
fn infer_install_location(
    name: &str,
    publisher: &str,
    install_location: &str,
    uninstall_command: &str,
    display_icon: &str,
) -> String {
    let direct = normalize_path(install_location);
    if !direct.is_empty() && std::path::Path::new(&direct).is_dir() {
        return direct;
    }
    for raw in [display_icon, uninstall_command] {
        let candidate = normalize_path(&extract_command_executable(raw));
        if candidate.is_empty() {
            continue;
        }
        let candidate_path = std::path::Path::new(&candidate);
        if candidate_path.is_dir() && looks_like_install_root(candidate_path) {
            return candidate;
        }
        if let Some(parent) = candidate_path.parent().filter(|parent| parent.is_dir()) {
            if looks_like_install_root(parent) {
                return parent.to_string_lossy().into_owned();
            }
        }
    }
    let mut roots = Vec::new();
    roots.push(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_owned()));
    roots.push(
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_owned()),
    );
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        roots.push(
            std::path::PathBuf::from(local_app_data)
                .join("Programs")
                .to_string_lossy()
                .into_owned(),
        );
    }
    let keywords = [name.trim(), publisher.trim()]
        .into_iter()
        .filter(|keyword| keyword.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let folder = entry.file_name().to_string_lossy().to_lowercase();
            if keywords
                .iter()
                .any(|keyword| keyword.contains(&folder) || folder.contains(keyword))
            {
                return entry.path().to_string_lossy().into_owned();
            }
        }
    }
    direct
}

#[cfg(windows)]
fn extract_command_executable(command: &str) -> String {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        if let Some(end) = quoted.find('"') {
            return quoted[..end].to_owned();
        }
    }
    command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[cfg(windows)]
fn looks_like_install_root(path: &std::path::Path) -> bool {
    let normalized = normalize_path(&path.to_string_lossy());
    let lower = normalized.to_lowercase();
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let system_root = normalize_path(&system_root).to_lowercase();
    let blocked_paths = [
        system_root.clone(),
        format!("{system_root}\\system32"),
        format!("{system_root}\\installer"),
    ];
    if blocked_paths.contains(&lower) {
        return false;
    }
    ![
        "uninstall.exe",
        "unins000.exe",
        "unins001.exe",
        "setup.exe",
        "update.exe",
    ]
    .contains(
        &path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_lowercase()
            .as_str(),
    )
}

#[cfg(windows)]
fn normalize_path(value: &str) -> String {
    let value = value
        .split(" |")
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches(['"', '\'']);
    let expanded = expand_environment_variables(value).replace('/', "\\");
    if expanded.is_empty() {
        return String::new();
    }
    std::path::Path::new(&expanded)
        .to_string_lossy()
        .into_owned()
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

fn push_error(errors: &mut Vec<String>, error_count: &mut usize, error: String) {
    *error_count += 1;
    if errors.len() < 100 {
        errors.push(error);
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_prefetch_executable_name, prefetch_last_used_ms};
    use app_core::c_cleaner_uninstall::{SoftwareUninstallEntry, UninstallRiskKind};
    use std::collections::HashMap;

    fn application() -> SoftwareUninstallEntry {
        SoftwareUninstallEntry {
            name: "Example Photo Editor 2.1".to_owned(),
            version: "2.1".to_owned(),
            install_date: String::new(),
            publisher: "Example".to_owned(),
            estimated_size_bytes: None,
            system_component: false,
            windows_installer: false,
            direct_install_location: r"C:\Apps\PhotoEditor".to_owned(),
            install_location: r"C:\Apps\PhotoEditor".to_owned(),
            uninstall_command: String::new(),
            quiet_uninstall_command: String::new(),
            icon_path: r"C:\Apps\PhotoEditor\PhotoEditor.exe".to_owned(),
            registry_path: String::new(),
            last_used_ms: None,
            category: "用户".to_owned(),
            risk_kind: UninstallRiskKind::None,
            risk_reason: String::new(),
        }
    }

    #[test]
    fn parses_prefetch_executable_names_case_insensitively() {
        assert_eq!(
            parse_prefetch_executable_name("PHOTOEDITOR.EXE-A1B2C3D4.pf"),
            Some("photoeditor".to_owned())
        );
        assert_eq!(
            parse_prefetch_executable_name("PhotoEditor-A1B2C3D4.PF"),
            Some("photoeditor".to_owned())
        );
        assert_eq!(parse_prefetch_executable_name("bad-prefetch.txt"), None);
        assert_eq!(parse_prefetch_executable_name("-A1B2C3D4.pf"), None);
    }

    #[test]
    fn matches_prefetch_by_exact_and_prefix_names_and_preserves_unknown_state() {
        let mut launch_times = HashMap::from([
            ("photoeditor".to_owned(), 100),
            ("photoeditorptb".to_owned(), 200),
            ("examplephotoeditor".to_owned(), 150),
        ]);
        assert_eq!(
            prefetch_last_used_ms(&application(), &launch_times),
            Some(200)
        );
        assert_eq!(prefetch_last_used_ms(&application(), &HashMap::new()), None);
        launch_times.clear();
    }
}
