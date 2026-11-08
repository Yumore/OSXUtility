use app_core::error::AppError;
use app_core::installed_applications::InstalledApplication;
use app_core::software_move::{
    total_megabytes, SoftwareDirectoryEntry, SoftwareDirectoryScanner, SoftwareMoveAudit,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsSoftwareDirectoryScanner;

pub fn validate_software_move_target(
    target: &str,
    system_drive_root: &str,
) -> Result<String, AppError> {
    #[cfg(windows)]
    {
        validate_target_drive(target, system_drive_root)
    }
    #[cfg(not(windows))]
    {
        let _ = (target, system_drive_root);
        Err(AppError::new("软件目录扫描目前仅支持 Windows。"))
    }
}

impl SoftwareDirectoryScanner for WindowsSoftwareDirectoryScanner {
    fn scan(
        &self,
        system_drive_root: &str,
        target_drive: &str,
        applications: &[InstalledApplication],
        minimum_megabytes: u64,
    ) -> Result<SoftwareMoveAudit, AppError> {
        #[cfg(windows)]
        {
            scan_windows_software_directories(
                system_drive_root,
                target_drive,
                applications,
                minimum_megabytes,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (
                system_drive_root,
                target_drive,
                applications,
                minimum_megabytes,
            );
            Err(AppError::new("软件目录扫描目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn scan_windows_software_directories(
    system_drive_root: &str,
    target_drive: &str,
    applications: &[InstalledApplication],
    minimum_megabytes: u64,
) -> Result<SoftwareMoveAudit, AppError> {
    use std::collections::{BTreeMap, HashMap};

    let target_root = validate_target_drive(target_drive, system_drive_root)?;
    let roots = default_scan_roots();
    let exclusions = [
        "Microsoft*",
        "Windows*",
        "Common Files",
        "WindowsApps",
        "Windows Defender*",
        "Windows Kits",
        "Windows Mail",
        "Windows Media Player",
        "Windows NT",
        "Windows Portable Devices",
        "Windows Sidebar",
        "WindowsPowerShell",
        "Internet Explorer",
        "ModifiableWindowsApps",
        "Uninstall Information",
        "MSBuild",
        "dotnet",
        "Reference Assemblies",
        "MSECache",
        "DriverStore",
        "Intel*",
        "NVIDIA*",
        "AMD*",
        "Realtek*",
    ];
    let broad_roots = [
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
    ]
    .into_iter()
    .filter_map(std::env::var_os)
    .filter_map(|path| normalize_path(&path.to_string_lossy()))
    .map(|path| path.to_lowercase())
    .collect::<std::collections::HashSet<_>>();

    let mut directory_sources = BTreeMap::<String, (String, String)>::new();
    let mut registered_by_directory = HashMap::<String, Vec<&InstalledApplication>>::new();
    let system_root =
        normalize_path(system_drive_root).ok_or_else(|| AppError::new("系统盘路径无效。"))?;
    let windows_root = std::env::var("windir")
        .ok()
        .and_then(|path| normalize_path(&path));
    for application in applications {
        if application.install_location.trim().is_empty() {
            continue;
        }
        let raw = application.install_location.trim().trim_matches('"');
        let expanded = expand_environment(raw);
        if !std::path::Path::new(&expanded).is_absolute() {
            continue;
        }
        let Some(path) = normalize_path(&expanded) else {
            continue;
        };
        if !std::path::Path::new(&path).is_dir()
            || !path_within_root(&path, &system_root)
            || windows_root
                .as_deref()
                .is_some_and(|root| path_within_root(&path, root))
            || path.eq_ignore_ascii_case(system_root.trim_end_matches(['\\', '/']))
            || broad_roots.contains(&path.to_lowercase())
        {
            continue;
        }
        let Some((directory, parent)) = registered_directory_and_parent(&path, &roots) else {
            continue;
        };
        if is_excluded_name(file_name(&directory), &exclusions) {
            continue;
        }
        let key = directory.to_lowercase();
        directory_sources
            .entry(key.clone())
            .or_insert((directory, parent));
        registered_by_directory
            .entry(key)
            .or_default()
            .push(application);
    }

    let mut scan_errors = Vec::new();
    for root in &roots {
        let directory = std::path::Path::new(root);
        if !directory.is_dir() {
            continue;
        }
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!("读取目录 {root} 失败：{error}"));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!("读取目录项失败（{root}）：{error}"));
                    continue;
                }
            };
            let path = entry.path();
            let Some(path_text) = normalize_path(&path.to_string_lossy()) else {
                continue;
            };
            if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
                || is_excluded_name(entry.file_name().to_string_lossy().as_ref(), &exclusions)
                || directory_sources.contains_key(&path_text.to_lowercase())
            {
                continue;
            }
            match is_reparse_point(&path_text) {
                Ok(true) => continue,
                Err(reason) => {
                    scan_errors.push(format!("检查目录 {path_text} 失败：{reason}"));
                    continue;
                }
                Ok(false) => {}
            }
            if has_executable(&path_text) {
                directory_sources.insert(path_text.to_lowercase(), (path_text, root.clone()));
            }
        }
    }

    let minimum_bytes = minimum_megabytes.saturating_mul(1_048_576);
    let mut entries = Vec::new();
    for (key, (path, parent)) in directory_sources {
        let registered = registered_by_directory.remove(&key).unwrap_or_default();
        if let Some(entry) = build_directory_entry(
            &path,
            &parent,
            &registered,
            &target_root,
            minimum_bytes,
            &mut scan_errors,
        ) {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.byte_count));
    Ok(SoftwareMoveAudit {
        scanned_roots: roots,
        total_megabytes: total_megabytes(&entries),
        entries,
        scan_errors,
    })
}

#[cfg(windows)]
fn registered_directory_and_parent(path: &str, roots: &[String]) -> Option<(String, String)> {
    for root in roots {
        if !path_within_root(path, root) {
            continue;
        }
        let relative = path[root.len()..].trim_start_matches(['\\', '/']);
        let first = relative
            .split(['\\', '/'])
            .next()
            .filter(|part| !part.is_empty())?;
        return Some((join_windows_path(root, first), root.clone()));
    }

    // Registered applications can live outside the three default roots, for
    // example in WinGet's per-user package cache. Keep that full path as the
    // candidate, using its real parent as the destination category source.
    let parent = std::path::Path::new(path)
        .parent()
        .map(|value| value.to_string_lossy().into_owned())?;
    Some((path.to_owned(), parent))
}

#[cfg(all(test, windows))]
mod tests {
    use super::registered_directory_and_parent;

    #[test]
    fn registered_paths_outside_default_roots_remain_candidates() {
        let roots = vec![
            r"C:\Program Files".to_owned(),
            r"C:\Program Files (x86)".to_owned(),
        ];
        assert_eq!(
            registered_directory_and_parent(
                r"C:\Users\Alice\AppData\Local\Microsoft\WinGet\Packages\Example",
                &roots,
            ),
            Some((
                r"C:\Users\Alice\AppData\Local\Microsoft\WinGet\Packages\Example".to_owned(),
                r"C:\Users\Alice\AppData\Local\Microsoft\WinGet\Packages".to_owned(),
            ))
        );
    }

    #[test]
    fn registered_paths_inside_default_roots_collapse_to_top_level_directory() {
        let roots = vec![r"C:\Program Files".to_owned()];
        assert_eq!(
            registered_directory_and_parent(r"C:\Program Files\Vendor\App", &roots),
            Some((
                r"C:\Program Files\Vendor".to_owned(),
                r"C:\Program Files".to_owned(),
            ))
        );
    }

    #[test]
    fn registered_path_equal_to_a_root_is_skipped() {
        let roots = vec![r"C:\Program Files".to_owned()];
        assert_eq!(
            registered_directory_and_parent(r"C:\Program Files", &roots),
            None
        );
    }
}

#[cfg(windows)]
fn validate_target_drive(target: &str, system_root: &str) -> Result<String, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let trimmed = target.trim().trim_matches('"');
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return Err(AppError::new(format!("软件搬家目标必须是固定盘：{target}")));
    }
    let target_root = format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
    let wide = to_wide(&target_root);
    if unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) } != 3 {
        return Err(AppError::new(format!(
            "软件搬家目标必须是已就绪固定盘：{target}"
        )));
    }
    if target_root[..1].eq_ignore_ascii_case(&system_root[..1]) {
        return Err(AppError::new("软件搬家推荐目标不能是系统盘。"));
    }
    Ok(target_root)
}

#[cfg(windows)]
fn default_scan_roots() -> Vec<String> {
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    [
        Some(format!("{system_drive}\\Program Files")),
        Some(format!("{system_drive}\\Program Files (x86)")),
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|path| format!("{path}\\Programs")),
    ]
    .into_iter()
    .flatten()
    .filter_map(|path| normalize_path(&path))
    .collect()
}

#[cfg(windows)]
fn build_directory_entry(
    path: &str,
    parent: &str,
    registered: &[&InstalledApplication],
    target_root: &str,
    minimum_bytes: u64,
    scan_errors: &mut Vec<String>,
) -> Option<SoftwareDirectoryEntry> {
    let directory = std::path::Path::new(path);
    let metadata = match std::fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) => {
            scan_errors.push(format!("读取软件目录 {path} 失败：{error}"));
            return None;
        }
    };
    let is_link = is_reparse_point(path).unwrap_or(metadata.file_type().is_symlink());
    if is_link && registered.is_empty() {
        return None;
    }
    let byte_count = if is_link {
        0
    } else {
        directory_size_skipping_reparse_points(path, scan_errors)
    };
    if registered.is_empty() && byte_count < minimum_bytes {
        return None;
    }
    let suggestion = if is_link {
        "Already redirected (skip)"
    } else if byte_count >= 1_073_741_824 {
        "Move first (over 1 GB)"
    } else if byte_count >= 268_435_456 {
        "Consider moving (over 256 MB)"
    } else {
        "Small, may stay"
    }
    .to_owned();
    let source_root_name = file_name(parent);
    let destination_folder = if source_root_name.eq_ignore_ascii_case("Program Files (x86)") {
        "Program Files (x86)"
    } else if source_root_name.eq_ignore_ascii_case("Program Files") {
        "Program Files"
    } else {
        "Programs"
    };
    let recommended_destination = Some(join_windows_path(
        &join_windows_path(target_root, destination_folder),
        file_name(path),
    ));
    let mut registered_applications = registered
        .iter()
        .map(|app| app.name.clone())
        .collect::<Vec<_>>();
    registered_applications.sort_by_key(|name| name.to_lowercase());
    registered_applications.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    let mut registered_locations = registered
        .iter()
        .map(|app| app.install_location.clone())
        .collect::<Vec<_>>();
    registered_locations.sort_by_key(|location| location.to_lowercase());
    registered_locations.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    Some(SoftwareDirectoryEntry {
        name: registered
            .first()
            .map(|app| app.name.clone())
            .unwrap_or_else(|| file_name(path).to_owned()),
        path: path.to_owned(),
        parent: parent.to_owned(),
        byte_count,
        is_link,
        suggestion,
        recommended_destination,
        registered_applications,
        registered_locations,
    })
}

#[cfg(windows)]
fn directory_size_skipping_reparse_points(root: &str, scan_errors: &mut Vec<String>) -> u64 {
    let mut total = 0u64;
    let mut pending = vec![std::path::PathBuf::from(root)];
    while let Some(directory) = pending.pop() {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!(
                    "读取软件目录 {} 失败：{error}",
                    directory.display()
                ));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!("读取软件文件项失败：{error}"));
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!(
                        "读取软件文件元数据失败（{}）：{error}",
                        path.display()
                    ));
                    continue;
                }
            };
            if is_reparse_point(&path.to_string_lossy())
                .unwrap_or(metadata.file_type().is_symlink())
            {
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

#[cfg(windows)]
fn has_executable(path: &str) -> bool {
    [
        std::path::PathBuf::from(path),
        std::path::PathBuf::from(path).join("bin"),
    ]
    .into_iter()
    .any(|directory| {
        std::fs::read_dir(directory)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
            })
    })
}

#[cfg(windows)]
fn is_reparse_point(path: &str) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = to_wide(path);
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err("无法读取文件属性。".to_owned());
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
pub(super) fn is_reparse_point_for_migration(path: &std::path::Path) -> bool {
    is_reparse_point(&path.to_string_lossy()).unwrap_or_else(|_| {
        std::fs::symlink_metadata(path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
    })
}

#[cfg(windows)]
fn is_excluded_name(name: &str, patterns: &[&str]) -> bool {
    patterns.iter().any(|pattern| wildcard_match(pattern, name))
}

#[cfg(windows)]
fn wildcard_match(pattern: &str, value: &str) -> bool {
    let pattern = pattern.to_lowercase();
    let value = value.to_lowercase();
    if let Some(prefix) = pattern.strip_suffix('*') {
        value.starts_with(prefix)
    } else {
        value == pattern
    }
}

#[cfg(windows)]
fn path_within_root(candidate: &str, root: &str) -> bool {
    let candidate = candidate.trim_end_matches(['\\', '/']).to_lowercase();
    let root = root.trim_end_matches(['\\', '/']).to_lowercase();
    candidate == root || candidate.starts_with(&(root + "\\"))
}

#[cfg(windows)]
fn normalize_path(path: &str) -> Option<String> {
    use std::path::{Component, Path, PathBuf};
    let path = Path::new(path);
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
    Some(normalized.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn expand_environment(path: &str) -> String {
    std::env::vars().fold(path.to_owned(), |value, (key, replacement)| {
        value.replace(&format!("%{key}%"), &replacement)
    })
}

#[cfg(windows)]
fn file_name(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
}

#[cfg(windows)]
fn join_windows_path(root: &str, child: &str) -> String {
    format!(
        "{}\\{}",
        root.trim_end_matches(['\\', '/']),
        child.trim_matches(['\\', '/'])
    )
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
