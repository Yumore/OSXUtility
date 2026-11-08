use app_core::cancellation::CancellationToken;
use app_core::cleanup_audit::CleanupCandidate;
use app_core::duplicate_file_scan::{
    DuplicateFileGroup, DuplicateFileScanAudit, DuplicateFileScanner,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDuplicateFileScanner;

impl DuplicateFileScanner for WindowsDuplicateFileScanner {
    fn scan(
        &self,
        drive_roots: &[String],
        cancellation: &CancellationToken,
    ) -> DuplicateFileScanAudit {
        #[cfg(windows)]
        {
            scan_windows_duplicates(drive_roots, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (drive_roots, cancellation);
            DuplicateFileScanAudit {
                groups: vec![],
                scan_errors: vec![],
                cancelled: false,
                configuration_error: Some("重复文件扫描目前仅支持 Windows。".into()),
            }
        }
    }
}

#[cfg(windows)]
fn scan_windows_duplicates(
    drive_roots: &[String],
    cancellation: &CancellationToken,
) -> DuplicateFileScanAudit {
    if drive_roots.is_empty() {
        return failure("请至少选择一个扫描磁盘。");
    }
    let mut candidates_by_size: HashMap<u64, Vec<CleanupCandidate>> = HashMap::new();
    let mut scan_errors = Vec::new();
    for root in drive_roots {
        let audit = collect_windows_duplicate_candidates_one_root(root, cancellation);
        if audit.cancelled {
            return DuplicateFileScanAudit {
                groups: vec![],
                scan_errors,
                cancelled: true,
                configuration_error: None,
            };
        }
        scan_errors.extend(audit.scan_errors);
        if audit.configuration_error.is_some() {
            return DuplicateFileScanAudit {
                groups: vec![],
                scan_errors,
                cancelled: false,
                configuration_error: audit.configuration_error,
            };
        }
        for (size, files) in audit.candidates_by_size {
            candidates_by_size.entry(size).or_default().extend(files);
        }
    }
    // Hash only files whose size occurs at least twice across the selected
    // volumes. This finds cross-volume duplicates without hashing every file.
    candidates_by_size.retain(|_, files| files.len() > 1);
    let mut groups_by_content: HashMap<(u64, String), Vec<CleanupCandidate>> = HashMap::new();
    for (size, mut files) in candidates_by_size {
        files.sort_by_key(|file| file.path.to_lowercase());
        for file in files {
            if cancellation.is_cancelled() {
                return DuplicateFileScanAudit {
                    groups: vec![],
                    scan_errors,
                    cancelled: true,
                    configuration_error: None,
                };
            }
            if !file_is_stable(&file) {
                scan_errors.push(format!("文件在哈希前已发生变化或不可访问：{}", file.path));
                continue;
            }
            match super::sha256::sha256_file_cancellable(
                std::path::Path::new(&file.path),
                Some(cancellation),
            ) {
                Ok(Some(digest)) if file_is_stable(&file) => {
                    groups_by_content
                        .entry((size, digest))
                        .or_default()
                        .push(file);
                }
                Ok(Some(_)) => scan_errors.push(format!(
                    "文件在计算指纹期间发生变化或不可访问：{}",
                    file.path
                )),
                Ok(None) => {
                    return DuplicateFileScanAudit {
                        groups: vec![],
                        scan_errors,
                        cancelled: true,
                        configuration_error: None,
                    };
                }
                Err(error) => scan_errors.push(format!("哈希校验失败 {}：{error}", file.path)),
            }
        }
    }
    let mut groups = groups_by_content
        .into_iter()
        .filter_map(|((byte_count, sha256), mut files)| {
            if files.len() < 2 {
                return None;
            }
            files.sort_by_key(|file| file.path.to_lowercase());
            let retained = files.remove(0);
            Some(DuplicateFileGroup {
                byte_count,
                sha256,
                retained,
                duplicates: files,
            })
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right.byte_count.cmp(&left.byte_count).then_with(|| {
            left.retained
                .path
                .to_lowercase()
                .cmp(&right.retained.path.to_lowercase())
        })
    });
    DuplicateFileScanAudit {
        groups,
        scan_errors,
        cancelled: false,
        configuration_error: None,
    }
}

#[cfg(windows)]
struct DuplicateCandidateAudit {
    candidates_by_size: HashMap<u64, Vec<CleanupCandidate>>,
    scan_errors: Vec<String>,
    cancelled: bool,
    configuration_error: Option<String>,
}

#[cfg(windows)]
fn collect_windows_duplicate_candidates_one_root(
    system_drive_root: &str,
    cancellation: &CancellationToken,
) -> DuplicateCandidateAudit {
    let Some(root) = normalize_drive_root(system_drive_root) else {
        return candidate_failure("重复文件扫描根目录必须是本地盘符根目录。");
    };
    if !root.is_dir() {
        return candidate_failure("重复文件扫描根目录不可用。");
    }
    if let Err(error) = super::portable_migration::ensure_no_reparse_ancestors(&root) {
        return DuplicateCandidateAudit {
            candidates_by_size: HashMap::new(),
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
    ]
    .into_iter()
    .chain(
        ["ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(std::path::PathBuf::from),
    )
    .collect::<Vec<_>>();
    let mut pending = vec![root.clone()];
    let mut by_size: HashMap<u64, Vec<CleanupCandidate>> = HashMap::new();
    let mut scan_errors = Vec::new();
    let mut cancelled = false;
    while let Some(directory) = pending.pop() {
        if cancellation.is_cancelled() {
            cancelled = true;
            break;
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
                cancelled = true;
                break;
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
                    scan_errors.push(format!("读取文件元数据失败（{}）：{error}", path.display()));
                    continue;
                }
            };
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file() || metadata.len() == 0 {
                continue;
            }
            let path_text = path.to_string_lossy().into_owned();
            let modified = metadata
                .modified()
                .unwrap_or(std::time::UNIX_EPOCH)
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            by_size
                .entry(metadata.len())
                .or_default()
                .push(CleanupCandidate {
                    category: "CCleanerDuplicate".into(),
                    root_path: root.to_string_lossy().into_owned(),
                    relative_path: path
                        .strip_prefix(&root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .trim_start_matches(['\\', '/'])
                        .into(),
                    path: path_text,
                    byte_count: metadata.len(),
                    last_modified_unix_seconds: modified,
                });
        }
        if cancelled {
            break;
        }
    }
    if cancelled {
        return DuplicateCandidateAudit {
            candidates_by_size: HashMap::new(),
            scan_errors,
            cancelled: true,
            configuration_error: None,
        };
    }
    DuplicateCandidateAudit {
        candidates_by_size: by_size,
        scan_errors,
        cancelled: false,
        configuration_error: None,
    }
}

#[cfg(windows)]
fn candidate_failure(message: &str) -> DuplicateCandidateAudit {
    DuplicateCandidateAudit {
        candidates_by_size: HashMap::new(),
        scan_errors: vec![],
        cancelled: false,
        configuration_error: Some(message.into()),
    }
}

#[cfg(windows)]
fn file_is_stable(file: &CleanupCandidate) -> bool {
    let metadata = std::fs::symlink_metadata(&file.path);
    let stable = metadata.as_ref().is_ok_and(|metadata| {
        let modified = metadata
            .modified()
            .unwrap_or(std::time::UNIX_EPOCH)
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        metadata.is_file()
            && metadata.len() == file.byte_count
            && modified == file.last_modified_unix_seconds
    });
    reparse_attributes(std::path::Path::new(&file.path)) == Ok(false) && stable
}

#[cfg(windows)]
fn failure(message: &str) -> DuplicateFileScanAudit {
    DuplicateFileScanAudit {
        groups: vec![],
        scan_errors: vec![],
        cancelled: false,
        configuration_error: Some(message.into()),
    }
}
#[cfg(windows)]
fn normalize_drive_root(value: &str) -> Option<std::path::PathBuf> {
    use std::path::{Component, Path, PathBuf, Prefix};
    let path = Path::new(value);
    let components = path.components().collect::<Vec<_>>();
    (path.is_absolute() && components.len() == 2 && matches!(components.first(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))) && matches!(components[1], Component::RootDir)).then(|| PathBuf::from(path.to_string_lossy().trim_end_matches(['\\','/']).to_owned() + "\\"))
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
    let attrs = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attrs == u32::MAX {
        Err("GetFileAttributesW failed".into())
    } else {
        Ok(attrs & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
    }
}
