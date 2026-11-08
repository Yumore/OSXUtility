use app_core::cancellation::CancellationToken;
use app_core::cleanup_audit::CleanupCandidate;
use app_core::empty_directory_cleanup::{
    EmptyDirectoryAudit, EmptyDirectoryRemovalResult, EmptyDirectoryRemover, EmptyDirectoryScanner,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsEmptyDirectoryManager;

impl EmptyDirectoryScanner for WindowsEmptyDirectoryManager {
    fn scan(
        &self,
        drive_roots: &[String],
        cancellation: &CancellationToken,
    ) -> EmptyDirectoryAudit {
        #[cfg(windows)]
        {
            scan_windows_empty_directories(drive_roots, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (drive_roots, cancellation);
            failure("空目录扫描目前仅支持 Windows。")
        }
    }
}

impl EmptyDirectoryRemover for WindowsEmptyDirectoryManager {
    fn remove_empty_directories(
        &self,
        candidates: &[CleanupCandidate],
    ) -> EmptyDirectoryRemovalResult {
        #[cfg(windows)]
        {
            remove_windows_empty_directories(candidates)
        }
        #[cfg(not(windows))]
        {
            let _ = candidates;
            EmptyDirectoryRemovalResult {
                failures: vec!["空目录清理目前仅支持 Windows。".into()],
                ..EmptyDirectoryRemovalResult::default()
            }
        }
    }
}

#[cfg(windows)]
fn scan_windows_empty_directories(
    drive_roots: &[String],
    cancellation: &CancellationToken,
) -> EmptyDirectoryAudit {
    if drive_roots.is_empty() {
        return failure("请至少选择一个扫描磁盘。");
    }
    let mut combined = EmptyDirectoryAudit {
        candidates: Vec::new(),
        scan_errors: Vec::new(),
        cancelled: false,
        configuration_error: None,
    };
    for drive_root in drive_roots {
        let audit = scan_one_root(drive_root, cancellation);
        if audit.cancelled {
            combined.candidates.clear();
            combined.cancelled = true;
            return combined;
        }
        combined.candidates.extend(audit.candidates);
        combined.scan_errors.extend(audit.scan_errors);
        if let Some(error) = audit.configuration_error {
            combined.configuration_error = Some(error);
            combined.candidates.clear();
            return combined;
        }
    }
    combined.candidates.sort_by(|left, right| {
        directory_depth(&right.path)
            .cmp(&directory_depth(&left.path))
            .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
    });
    combined
}

#[cfg(windows)]
fn scan_one_root(root_text: &str, cancellation: &CancellationToken) -> EmptyDirectoryAudit {
    let Some(root) = normalize_drive_root(root_text) else {
        return failure("空目录扫描根目录必须是本地盘符根目录。");
    };
    if !root.is_dir() {
        return failure("空目录扫描根目录不可用。");
    }
    if let Err(error) = super::portable_migration::ensure_no_reparse_ancestors(&root) {
        return EmptyDirectoryAudit {
            candidates: Vec::new(),
            scan_errors: vec![error],
            cancelled: false,
            configuration_error: Some("扫描根目录包含重解析路径。".into()),
        };
    }

    let exclusions = vec![
        root.join("Windows\\WinSxS"),
        root.join("Windows\\Installer"),
        root.join("Program Files"),
        root.join("Program Files (x86)"),
    ];
    let mut pending = vec![root.clone()];
    let mut directories = Vec::new();
    let mut scan_errors = Vec::new();
    while let Some(directory) = pending.pop() {
        if cancellation.is_cancelled() {
            return cancelled(scan_errors);
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!("读取目录 {} 失败：{error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_cancelled() {
                return cancelled(scan_errors);
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!(
                        "读取目录项失败（{}）：{error}",
                        directory.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            if excluded(&path, &exclusions) {
                continue;
            }
            match reparse_attributes(&path) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    scan_errors.push(format!("读取属性失败 {}：{error}", path.display()));
                    continue;
                }
            }
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!("读取元数据失败 {}：{error}", path.display()));
                    continue;
                }
            };
            if metadata.is_dir() {
                directories.push((path.clone(), metadata));
                pending.push(path);
            }
        }
    }

    directories.sort_by(|(left, _), (right, _)| {
        directory_depth(&right.to_string_lossy()).cmp(&directory_depth(&left.to_string_lossy()))
    });
    let mut empty_paths = BTreeSet::new();
    let mut candidates = Vec::new();
    for (directory, metadata) in directories {
        if cancellation.is_cancelled() {
            return cancelled(scan_errors);
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!("复核目录 {} 失败：{error}", directory.display()));
                continue;
            }
        };
        let mut empty = true;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!(
                        "复核目录项失败（{}）：{error}",
                        directory.display()
                    ));
                    empty = false;
                    break;
                }
            };
            let path = entry.path();
            if reparse_attributes(&path) != Ok(false) {
                empty = false;
                break;
            }
            let child_metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!("复核目录项失败 {}：{error}", path.display()));
                    empty = false;
                    break;
                }
            };
            if !child_metadata.is_dir()
                || !empty_paths.contains(&path.to_string_lossy().to_lowercase())
            {
                empty = false;
                break;
            }
        }
        if empty {
            let path_text = directory.to_string_lossy().into_owned();
            empty_paths.insert(path_text.to_lowercase());
            let modified = metadata
                .modified()
                .unwrap_or(std::time::UNIX_EPOCH)
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            candidates.push(CleanupCandidate {
                category: "CCleanerEmptyDirectory".into(),
                root_path: root.to_string_lossy().into_owned(),
                relative_path: directory
                    .strip_prefix(&root)
                    .unwrap_or(&directory)
                    .to_string_lossy()
                    .trim_start_matches(['\\', '/'])
                    .into(),
                path: path_text,
                byte_count: 0,
                last_modified_unix_seconds: modified,
            });
        }
    }
    EmptyDirectoryAudit {
        candidates,
        scan_errors,
        cancelled: false,
        configuration_error: None,
    }
}

#[cfg(windows)]
fn remove_windows_empty_directories(
    candidates: &[CleanupCandidate],
) -> EmptyDirectoryRemovalResult {
    let mut result = EmptyDirectoryRemovalResult::default();
    let mut ordered = candidates.to_vec();
    ordered.sort_by_key(|candidate| std::cmp::Reverse(directory_depth(&candidate.path)));
    for candidate in ordered {
        let Some(root) = normalize_drive_root(&candidate.root_path) else {
            result
                .failures
                .push(format!("拒绝无效目录根：{}", candidate.root_path));
            continue;
        };
        let relative = std::path::Path::new(&candidate.relative_path);
        let relative_is_safe = !candidate.relative_path.is_empty()
            && !relative.is_absolute()
            && !relative.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::ParentDir | std::path::Component::Prefix(_)
                )
            });
        let expected = root.join(relative).to_string_lossy().into_owned();
        if candidate.category != "CCleanerEmptyDirectory"
            || !is_local_drive_root(&candidate.root_path)
            || !relative_is_safe
            || !candidate.path.eq_ignore_ascii_case(&expected)
            || !path_within(&candidate.path, &candidate.root_path)
        {
            result
                .failures
                .push(format!("拒绝无效目录候选：{}", candidate.path));
            continue;
        }
        let path = std::path::Path::new(&candidate.path);
        if super::portable_migration::ensure_no_reparse_ancestors(path).is_err()
            || reparse_attributes(path) != Ok(false)
        {
            result.skipped_paths.push(candidate.path);
            continue;
        }
        let entries = match std::fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                result.skipped_paths.push(candidate.path);
                continue;
            }
            Err(error) => {
                result
                    .failures
                    .push(format!("读取目录失败 {}：{error}", candidate.path));
                continue;
            }
        };
        match entries.into_iter().next() {
            None => match std::fs::remove_dir(path) {
                Ok(()) => result.removed_paths.push(candidate.path),
                Err(error) => result
                    .failures
                    .push(format!("移除空目录失败 {}：{error}", candidate.path)),
            },
            Some(Ok(_)) => result.skipped_paths.push(candidate.path),
            Some(Err(error)) => result
                .failures
                .push(format!("复核目录失败 {}：{error}", candidate.path)),
        }
    }
    result
}

#[cfg(windows)]
fn normalize_drive_root(value: &str) -> Option<std::path::PathBuf> {
    use std::path::{Component, Path, PathBuf, Prefix};
    let path = Path::new(value);
    let components = path.components().collect::<Vec<_>>();
    (path.is_absolute()
        && components.len() == 2
        && matches!(components.first(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        && matches!(components[1], Component::RootDir))
    .then(|| {
        PathBuf::from(
            path.to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_owned()
                + "\\",
        )
    })
}

#[cfg(windows)]
fn excluded(path: &std::path::Path, exclusions: &[std::path::PathBuf]) -> bool {
    let value = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    exclusions.iter().any(|item| {
        let item = item
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        value == item || value.starts_with(&(item + "\\"))
    })
}

#[cfg(windows)]
fn reparse_attributes(path: &std::path::Path) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        Err("GetFileAttributesW failed".into())
    } else {
        Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
    }
}

#[cfg(windows)]
fn is_local_drive_root(value: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
    let Some(root) = normalize_drive_root(value) else {
        return false;
    };
    let wide = root
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let drive_type = unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) };
    drive_type == DRIVE_FIXED || drive_type == DRIVE_REMOVABLE
}

#[cfg(windows)]
fn path_within(path: &str, root: &str) -> bool {
    let path = path.trim_end_matches(['\\', '/']);
    let root = root.trim_end_matches(['\\', '/']);
    path.eq_ignore_ascii_case(root)
        || path
            .get(..root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
            && path[root.len()..].starts_with(['\\', '/'])
}

#[cfg(windows)]
fn directory_depth(path: &str) -> usize {
    path.matches(['\\', '/']).count()
}

fn failure(message: &str) -> EmptyDirectoryAudit {
    EmptyDirectoryAudit {
        candidates: Vec::new(),
        scan_errors: Vec::new(),
        cancelled: false,
        configuration_error: Some(message.into()),
    }
}

#[cfg(windows)]
fn cancelled(scan_errors: Vec<String>) -> EmptyDirectoryAudit {
    EmptyDirectoryAudit {
        candidates: Vec::new(),
        scan_errors,
        cancelled: true,
        configuration_error: None,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::WindowsEmptyDirectoryManager;
    use app_core::cleanup_audit::CleanupCandidate;
    use app_core::empty_directory_cleanup::EmptyDirectoryRemover;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn remover_deletes_only_directly_empty_directories() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let temp_root = std::env::temp_dir();
        let root = temp_root
            .components()
            .take(2)
            .collect::<std::path::PathBuf>()
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_owned()
            + "\\";
        let parent = std::env::temp_dir().join(format!(
            "AntiDefender-empty-directory-test-{}-{nonce}",
            std::process::id()
        ));
        let empty = parent.join("empty");
        let nonempty = parent.join("nonempty");
        std::fs::create_dir_all(&empty).expect("create empty directory fixture");
        std::fs::create_dir_all(&nonempty).expect("create nonempty directory fixture");
        std::fs::write(nonempty.join("keep.txt"), b"keep").expect("write nonempty fixture");
        let candidate = |path: &std::path::Path| CleanupCandidate {
            category: "CCleanerEmptyDirectory".into(),
            root_path: root.clone(),
            relative_path: path
                .strip_prefix(&root)
                .expect("fixture is under system drive")
                .to_string_lossy()
                .into_owned(),
            path: path.to_string_lossy().into_owned(),
            byte_count: 0,
            last_modified_unix_seconds: 0,
        };

        let result = WindowsEmptyDirectoryManager
            .remove_empty_directories(&[candidate(&empty), candidate(&nonempty)]);
        assert_eq!(result.removed_paths, [empty.to_string_lossy().into_owned()]);
        assert_eq!(
            result.skipped_paths,
            [nonempty.to_string_lossy().into_owned()]
        );
        assert!(nonempty.join("keep.txt").is_file());
        std::fs::remove_dir_all(parent).expect("remove temporary test tree");
    }
}
