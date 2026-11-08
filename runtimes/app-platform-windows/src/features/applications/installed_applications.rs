use app_core::installed_applications::{
    ApplicationClassification, InstalledApplication, InstalledApplicationsAudit,
    InstalledApplicationsProvider, PortableMigrationCandidate,
};
use windows::Win32::System::Registry::HKEY;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsInstalledApplications;

impl InstalledApplicationsProvider for WindowsInstalledApplications {
    fn collect(
        &self,
        system_drive_root: &str,
        destination_drive_root: Option<&str>,
    ) -> InstalledApplicationsAudit {
        self.collect_with_config_directory(system_drive_root, destination_drive_root, None)
    }

    fn collect_with_config_directory(
        &self,
        system_drive_root: &str,
        destination_drive_root: Option<&str>,
        config_directory: Option<&std::path::Path>,
    ) -> InstalledApplicationsAudit {
        #[cfg(windows)]
        {
            collect_windows_applications(
                system_drive_root,
                destination_drive_root,
                config_directory,
            )
        }

        #[cfg(not(windows))]
        {
            let _ = (system_drive_root, config_directory);
            let _ = destination_drive_root;
            InstalledApplicationsAudit {
                applications: Vec::new(),
                portable_candidates: Vec::new(),
                manual_reinstall_required_count: 0,
                unacknowledged_installed_count: 0,
                pending_portable_candidates_count: 0,
                ready_for_cleanup: false,
                configuration_error: None,
            }
        }
    }
}

#[cfg(windows)]
fn collect_windows_applications(
    system_drive_root: &str,
    destination_drive_root: Option<&str>,
    config_directory: Option<&std::path::Path>,
) -> InstalledApplicationsAudit {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    const UNINSTALL_ROOTS: [(HKEY, &str); 4] = [
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            "SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        ),
    ];

    let (acknowledged_names, candidate_configuration, configuration_error) =
        load_migration_configuration(config_directory);
    let mut applications = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (hive, path) in UNINSTALL_ROOTS {
        let root_path = to_wide(path);
        let mut root_handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                hive,
                PCWSTR::from_raw(root_path.as_ptr()),
                0,
                KEY_READ,
                &mut root_handle,
            )
        };
        if status.0 != 0 {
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
            index += 1;
            if status.0 != 0 {
                continue;
            }

            let child_name = String::from_utf16_lossy(&child_name[..child_len as usize]);
            let child_path = to_wide(&child_name);
            let mut child_handle = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    root_key.0,
                    PCWSTR::from_raw(child_path.as_ptr()),
                    0,
                    KEY_READ,
                    &mut child_handle,
                )
            };
            if status.0 != 0 {
                continue;
            }
            let child_key = RegistryKey(child_handle);
            let Ok(Some(name)) = read_registry_string(child_key.0, "DisplayName") else {
                continue;
            };
            if name.trim().is_empty() || read_system_component(child_key.0) {
                continue;
            }

            let install_location = read_registry_string(child_key.0, "InstallLocation")
                .ok()
                .flatten()
                .unwrap_or_default();
            let key = format!(
                "{}|{}",
                name.to_lowercase(),
                install_location.to_lowercase()
            );
            if !seen.insert(key) {
                continue;
            }
            let on_system_drive = !install_location.trim().is_empty()
                && is_path_within_root(&install_location, system_drive_root);
            let classification = if on_system_drive {
                ApplicationClassification::ManualReinstallRequired
            } else if install_location.trim().is_empty() {
                ApplicationClassification::UnknownInstallLocation
            } else {
                ApplicationClassification::InstalledOutsideSystemDrive
            };
            let acknowledged = classification == ApplicationClassification::ManualReinstallRequired
                && acknowledged_names
                    .iter()
                    .any(|acknowledged| acknowledged.eq_ignore_ascii_case(&name));
            applications.push(InstalledApplication {
                name,
                publisher: read_registry_string(child_key.0, "Publisher")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                version: read_registry_string(child_key.0, "DisplayVersion")
                    .ok()
                    .flatten()
                    .unwrap_or_default(),
                install_location,
                classification,
                acknowledged,
            });
        }
        drop(root_key);
    }

    applications.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| {
                left.install_location
                    .to_lowercase()
                    .cmp(&right.install_location.to_lowercase())
            })
    });
    let manual_reinstall_required_count = applications
        .iter()
        .filter(|application| {
            application.classification == ApplicationClassification::ManualReinstallRequired
        })
        .count();
    let unacknowledged_installed_count = applications
        .iter()
        .filter(|application| {
            application.classification == ApplicationClassification::ManualReinstallRequired
                && !application.acknowledged
        })
        .count();
    let portable_candidates = collect_portable_candidates(
        &candidate_configuration,
        system_drive_root,
        destination_drive_root,
    );
    let pending_portable_candidates_count = portable_candidates
        .iter()
        .filter(|item| item.eligible)
        .count();
    InstalledApplicationsAudit {
        applications,
        portable_candidates,
        manual_reinstall_required_count,
        unacknowledged_installed_count,
        pending_portable_candidates_count,
        ready_for_cleanup: unacknowledged_installed_count == 0
            && pending_portable_candidates_count == 0,
        configuration_error,
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct PortableCandidateConfiguration {
    name: String,
    source_path: String,
    target_path: String,
}

#[cfg(windows)]
fn load_migration_configuration(
    config_directory: Option<&std::path::Path>,
) -> (
    Vec<String>,
    Vec<PortableCandidateConfiguration>,
    Option<String>,
) {
    const EMBEDDED_CONFIGURATION: &str = include_str!("../../../../../configs/MigrationAllowlist.json");

    if let Some(directory) = config_directory {
        let path = directory.join("MigrationAllowlist.json");
        if !path.is_file() {
            return (
                Vec::new(),
                Vec::new(),
                Some(format!(
                    "显式配置目录缺少 MigrationAllowlist.json：{}",
                    directory.display()
                )),
            );
        }
        return match std::fs::read_to_string(&path)
            .map_err(|error| format!("读取 {} 失败：{error}", path.display()))
            .and_then(|text| parse_migration_configuration(&text))
        {
            Ok((names, candidates)) => (names, candidates, None),
            Err(reason) => (Vec::new(), Vec::new(), Some(reason)),
        };
    }

    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        for directory in executable
            .parent()
            .into_iter()
            .flat_map(std::path::Path::ancestors)
        {
            candidates.push(directory.join("configs").join("MigrationAllowlist.json"));
            candidates.push(directory.join("config").join("MigrationAllowlist.json"));
        }
    }
    if let Ok(current_directory) = std::env::current_dir() {
        candidates.push(
            current_directory
                .join("configs")
                .join("MigrationAllowlist.json"),
        );
        candidates.push(
            current_directory
                .join("config")
                .join("MigrationAllowlist.json"),
        );
    }
    candidates.dedup();

    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        return match std::fs::read_to_string(&candidate)
            .map_err(|error| format!("读取 {} 失败：{error}", candidate.display()))
            .and_then(|text| parse_migration_configuration(&text))
        {
            Ok((names, candidates)) => (names, candidates, None),
            Err(reason) => (Vec::new(), Vec::new(), Some(reason)),
        };
    }

    match parse_migration_configuration(EMBEDDED_CONFIGURATION) {
        Ok((names, candidates)) => (names, candidates, None),
        Err(reason) => (
            Vec::new(),
            Vec::new(),
            Some(format!("内置允许列表解析失败：{reason}")),
        ),
    }
}

#[cfg(windows)]
pub(crate) fn is_configured_migration_with_config_directory(
    name: &str,
    source_path: &str,
    target_path: &str,
    config_directory: Option<&std::path::Path>,
) -> Result<bool, String> {
    let (_, candidates, error) = load_migration_configuration(config_directory);
    if let Some(error) = error {
        return if config_directory.is_some() {
            Err(error)
        } else {
            Ok(false)
        };
    }
    let expected_source = normalized_path(&expand_environment(source_path));
    let expected_target = normalized_path(&expand_environment(target_path));
    Ok(candidates.into_iter().any(|candidate| {
        candidate.name == name
            && normalized_path(&expand_environment(&candidate.source_path)) == expected_source
            && normalized_path(&expand_environment(&candidate.target_path)) == expected_target
    }))
}

#[cfg(windows)]
fn parse_migration_configuration(
    json: &str,
) -> Result<(Vec<String>, Vec<PortableCandidateConfiguration>), String> {
    let document: serde_json::Value = serde_json::from_str(json)
        .map_err(|error| format!("MigrationAllowlist.json 格式错误：{error}"))?;
    let acknowledgements = document
        .get("manualReinstallAcknowledgements")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .map(str::to_owned)
        .collect();
    let candidates = document
        .get("candidates")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| PortableCandidateConfiguration {
            name: entry
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            source_path: entry
                .get("sourcePath")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            target_path: entry
                .get("targetPath")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        })
        .collect();
    Ok((acknowledgements, candidates))
}

#[cfg(windows)]
fn collect_portable_candidates(
    configuration: &[PortableCandidateConfiguration],
    system_drive_root: &str,
    destination_drive_root: Option<&str>,
) -> Vec<PortableMigrationCandidate> {
    let mut seen_sources = std::collections::HashSet::new();
    configuration
        .iter()
        .map(|entry| {
            let mut candidate = PortableMigrationCandidate {
                name: entry.name.clone(),
                source_path: entry.source_path.clone(),
                target_path: entry.target_path.clone(),
                eligible: false,
                reason: "Candidate failed safety checks.".to_owned(),
                byte_count: 0,
            };
            let result = (|| -> Result<(String, String, u64), String> {
                if entry.name.trim().is_empty()
                    || entry.source_path.trim().is_empty()
                    || entry.target_path.trim().is_empty()
                {
                    return Err("Candidate requires name, sourcePath, and targetPath.".to_owned());
                }
                let source = normalized_path(&expand_environment(&entry.source_path))
                    .ok_or_else(|| format!("Invalid source path: {}", entry.source_path))?;
                let target = normalized_path(&expand_environment(&entry.target_path))
                    .ok_or_else(|| format!("Invalid target path: {}", entry.target_path))?;
                if !std::path::Path::new(&source).is_dir() {
                    return Err(format!(
                        "Source path must be an existing directory: {source}"
                    ));
                }
                if !is_path_within_root(&source, system_drive_root) {
                    return Err("Source path must be located on the system drive.".to_owned());
                }
                let Some(destination) = destination_drive_root else {
                    return Err("目标盘不可用。".to_owned());
                };
                if !is_path_within_root(&target, destination) {
                    return Err("Target path must be located on D:.".to_owned());
                }
                if is_protected_path(&source) {
                    return Err("Source path is protected and cannot be migrated.".to_owned());
                }
                if !seen_sources.insert(source.clone()) {
                    return Err(
                        "The same source path appears more than once in the allowlist.".to_owned(),
                    );
                }
                if std::path::Path::new(&target).exists() {
                    return Err("Target path already exists.".to_owned());
                }
                let bytes = directory_byte_count_without_reparse_points(&source)?;
                Ok((source, target, bytes))
            })();
            match result {
                Ok((source, target, bytes)) => {
                    candidate.source_path = source;
                    candidate.target_path = target;
                    candidate.eligible = true;
                    candidate.reason = "Candidate passed safety checks.".to_owned();
                    candidate.byte_count = bytes;
                }
                Err(reason) => candidate.reason = reason,
            }
            candidate
        })
        .collect()
}

#[cfg(windows)]
fn expand_environment(value: &str) -> String {
    std::env::vars().fold(value.to_owned(), |expanded, (key, replacement)| {
        expanded.replace(&format!("%{key}%"), &replacement)
    })
}

#[cfg(windows)]
fn is_protected_path(path: &str) -> bool {
    ["windir", "ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|root| root.to_string_lossy().into_owned())
        .chain(
            std::env::var("SystemDrive")
                .ok()
                .map(|drive| format!("{drive}\\Windows")),
        )
        .any(|root| is_path_within_root(path, &root))
}

#[cfg(windows)]
fn directory_byte_count_without_reparse_points(root: &str) -> Result<u64, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let root_wide = to_wide(root);
    let root_attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(root_wide.as_ptr())) };
    if root_attributes == u32::MAX {
        return Err(format!("Cannot inspect source directory: {root}"));
    }
    if root_attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err("Source tree contains a reparse point and cannot be migrated.".to_owned());
    }
    let mut total = 0u64;
    let mut pending = vec![std::path::PathBuf::from(root)];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory).map_err(|error| {
            format!(
                "Cannot enumerate source directory {}: {error}",
                directory.display()
            )
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("Cannot read source entry: {error}"))?;
            let path = entry.path();
            let wide = to_wide(&path.to_string_lossy());
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                return Err(format!("Cannot inspect source entry: {}", path.display()));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(
                    "Source tree contains a reparse point and cannot be migrated.".to_owned(),
                );
            }
            let metadata = std::fs::metadata(&path).map_err(|error| {
                format!("Cannot inspect source entry {}: {error}", path.display())
            })?;
            if metadata.is_dir() {
                pending.push(path);
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

#[cfg(windows)]
fn read_registry_string(key: HKEY, value_name: &str) -> Result<Option<String>, u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};

    let name = to_wide(value_name);
    let accepted_types = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(name.as_ptr()),
            accepted_types,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(status.0);
    }
    if bytes > 1_048_576 {
        return Err(87);
    }
    let mut value = vec![0u16; bytes.div_ceil(2) as usize];
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(name.as_ptr()),
            accepted_types,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        return Err(status.0);
    }
    let end = value
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(value.len());
    Ok(Some(String::from_utf16_lossy(&value[..end])))
}

#[cfg(windows)]
fn read_system_component(key: HKEY) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_DWORD};

    let name = to_wide("SystemComponent");
    let mut component = 0u32;
    let mut bytes = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut component as *mut u32).cast()),
            Some(&mut bytes),
        )
    };
    if status.0 == 0 {
        return component == 1;
    }
    read_registry_string(key, "SystemComponent")
        .ok()
        .flatten()
        .is_some_and(|value| value == "1")
}

#[cfg(windows)]
fn is_path_within_root(candidate: &str, root: &str) -> bool {
    let Some(candidate) = normalized_path(candidate) else {
        return false;
    };
    let Some(root) = normalized_path(root) else {
        return false;
    };
    let candidate = candidate.to_lowercase();
    let root = root.to_lowercase();
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(windows)]
fn normalized_path(path: &str) -> Option<String> {
    use std::path::{Component, Path, PathBuf};
    let expanded = path.trim().replace('/', "\\");
    if expanded.is_empty() {
        return None;
    }
    let path = Path::new(&expanded);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(
        normalized
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_owned(),
    )
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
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

#[cfg(all(test, windows))]
mod tests {
    use super::parse_migration_configuration;

    #[test]
    fn migration_allowlist_parses_acknowledgements_and_candidates() {
        let (acknowledgements, candidates) = parse_migration_configuration(
            r#"{"schemaVersion":1,"manualReinstallAcknowledgements":["Example App"],"candidates":[{"name":"Portable","sourcePath":"%SystemDrive%\\Portable","targetPath":"D:\\Portable"}]}"#,
        )
        .expect("valid configuration parses");
        assert_eq!(acknowledgements, ["Example App"]);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].name, "Portable");
        assert_eq!(candidates[0].source_path, "%SystemDrive%\\Portable");
        assert_eq!(candidates[0].target_path, "D:\\Portable");
    }

    #[test]
    fn malformed_migration_allowlist_is_reported() {
        let error = parse_migration_configuration("{").expect_err("invalid JSON is rejected");
        assert!(error.contains("MigrationAllowlist.json 格式错误"));
    }
}
