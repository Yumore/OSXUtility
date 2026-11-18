use app_core::cancellation::CancellationToken;
use app_core::cleanup_audit::CleanupCandidate;
use app_core::large_file_scan::{
    should_skip_large_file, validate_large_file_scan_request, LargeFileScanAudit,
    LargeFileScanProgress, LargeFileScanRequest, LargeFileScanner,
};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::{Condvar, Mutex};

#[cfg(windows)]
const MAX_PENDING_SCAN_DIRECTORIES: usize = 4_096;
#[cfg(windows)]
const MAX_SCAN_ERRORS: usize = 100;
#[cfg(windows)]
const MORE_SCAN_ERRORS_OMITTED: &str = "更多扫描错误因数量上限而省略。";
#[cfg(windows)]
const DIRECTORY_LIMIT_CONFIGURATION_ERROR: &str =
    "扫描目录数量超过安全上限（4096），本次扫描结果已丢弃。";

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsLargeFileScanner;

impl WindowsLargeFileScanner {
    pub fn scan_with_worker_counts(
        &self,
        drive_roots: &[String],
        request: &LargeFileScanRequest,
        cancellation: &CancellationToken,
        worker_counts: &[usize],
        on_progress: &dyn Fn(LargeFileScanProgress),
    ) -> LargeFileScanAudit {
        #[cfg(windows)]
        {
            if drive_roots.is_empty() {
                return LargeFileScanAudit {
                    candidates: Vec::new(),
                    scan_errors: Vec::new(),
                    cancelled: false,
                    configuration_error: Some("请至少选择一个扫描磁盘。".to_owned()),
                };
            }
            let mut combined = LargeFileScanAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                cancelled: false,
                configuration_error: None,
            };
            let mut entries_scanned = 0u64;
            let worker_counts = drive_roots
                .iter()
                .enumerate()
                .map(|(index, _)| worker_counts.get(index).copied().unwrap_or(4).clamp(1, 24))
                .collect::<Vec<_>>();
            let total_workers = worker_counts
                .iter()
                .copied()
                .fold(0usize, usize::saturating_add);
            let fallback_worker_count = worker_counts
                .iter()
                .copied()
                .max()
                .unwrap_or(4)
                .max(total_workers)
                .clamp(1, 24);
            let mut fallback_roots = Vec::new();
            for root in drive_roots {
                let entries_before_root = entries_scanned;
                let root_entries_scanned = std::cell::Cell::new(0u64);
                let audit = scan_windows_large_files(
                    root,
                    request,
                    cancellation,
                    &mut fallback_roots,
                    &|count| {
                        root_entries_scanned.set(count);
                        on_progress(LargeFileScanProgress {
                            entries_scanned: entries_before_root.saturating_add(count),
                        });
                    },
                );
                entries_scanned = entries_before_root.saturating_add(root_entries_scanned.get());
                if audit.cancelled {
                    combined.cancelled = true;
                    combined.candidates.clear();
                    return combined;
                }
                for error in audit.scan_errors {
                    record_scan_error(&mut combined.scan_errors, error);
                }
                if let Some(error) = audit.configuration_error {
                    combined.configuration_error.get_or_insert(error);
                    combined.candidates.clear();
                    return combined;
                }
                combined.candidates.extend(audit.candidates);
                combined.candidates.sort_by(|left, right| {
                    right
                        .byte_count
                        .cmp(&left.byte_count)
                        .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
                });
                combined.candidates.truncate(request.result_limit);
            }
            if !fallback_roots.is_empty() {
                let fallback_audit = scan_large_file_trees_with_progress(
                    &fallback_roots,
                    request,
                    cancellation,
                    fallback_worker_count,
                    entries_scanned,
                    &|count| {
                        on_progress(LargeFileScanProgress {
                            entries_scanned: count,
                        });
                    },
                );
                if fallback_audit.cancelled {
                    combined.cancelled = true;
                    combined.candidates.clear();
                    return combined;
                }
                for error in fallback_audit.scan_errors {
                    record_scan_error(&mut combined.scan_errors, error);
                }
                if let Some(error) = fallback_audit.configuration_error {
                    combined.configuration_error.get_or_insert(error);
                    combined.candidates.clear();
                    return combined;
                }
                combined.candidates.extend(fallback_audit.candidates);
                combined.candidates.sort_by(|left, right| {
                    right
                        .byte_count
                        .cmp(&left.byte_count)
                        .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
                });
                combined.candidates.truncate(request.result_limit);
            }
            combined
        }
        #[cfg(not(windows))]
        {
            let _ = (
                drive_roots,
                request,
                cancellation,
                worker_counts,
                on_progress,
            );
            LargeFileScanAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                cancelled: false,
                configuration_error: Some("大文件扫描目前仅支持 Windows。".to_owned()),
            }
        }
    }
}

impl LargeFileScanner for WindowsLargeFileScanner {
    fn scan(
        &self,
        drive_roots: &[String],
        request: &LargeFileScanRequest,
        cancellation: &CancellationToken,
    ) -> LargeFileScanAudit {
        let worker_counts = vec![4; drive_roots.len()];
        self.scan_with_worker_counts(drive_roots, request, cancellation, &worker_counts, &|_| {})
    }

    fn scan_with_progress(
        &self,
        drive_roots: &[String],
        request: &LargeFileScanRequest,
        cancellation: &CancellationToken,
        on_progress: &dyn Fn(LargeFileScanProgress),
    ) -> LargeFileScanAudit {
        let worker_counts = vec![4; drive_roots.len()];
        self.scan_with_worker_counts(
            drive_roots,
            request,
            cancellation,
            &worker_counts,
            on_progress,
        )
    }
}

#[cfg(windows)]
fn scan_windows_large_files(
    system_drive_root: &str,
    request: &LargeFileScanRequest,
    cancellation: &CancellationToken,
    fallback_roots: &mut Vec<LargeFileFallbackRoot>,
    on_entries_scanned: &dyn Fn(u64),
) -> LargeFileScanAudit {
    if let Err(error) = validate_large_file_scan_request(request) {
        return LargeFileScanAudit {
            candidates: Vec::new(),
            scan_errors: Vec::new(),
            cancelled: false,
            configuration_error: Some(error),
        };
    }
    let Some(root) = normalize_drive_root(system_drive_root) else {
        return LargeFileScanAudit {
            candidates: Vec::new(),
            scan_errors: Vec::new(),
            cancelled: false,
            configuration_error: Some("大文件扫描根目录必须是本地盘符根目录。".to_owned()),
        };
    };
    if !root.is_dir() {
        return LargeFileScanAudit {
            candidates: Vec::new(),
            scan_errors: vec![format!("扫描盘符不存在：{}", root.display())],
            cancelled: false,
            configuration_error: Some("大文件扫描范围不可用。".to_owned()),
        };
    }
    if let Err(error) = super::portable_migration::ensure_no_reparse_ancestors(&root) {
        return LargeFileScanAudit {
            candidates: Vec::new(),
            scan_errors: vec![error],
            cancelled: false,
            configuration_error: Some("大文件扫描根目录包含重解析路径。".to_owned()),
        };
    }

    let exclusions = large_file_exclusions(&root);
    let fast_request = app_fast_ntfs::ScanRequest {
        roots: vec![root.clone()],
        excludes: exclusions.clone(),
        minimum_size_bytes: request.minimum_size_bytes,
        result_limit: request.result_limit,
        skip_optional_images: request.skip_optional_images,
    };
    let is_cancelled = || cancellation.is_cancelled();
    let fast_entries_scanned = std::cell::Cell::new(0u64);
    match app_fast_ntfs::scan_roots_with_progress(&fast_request, &is_cancelled, &|count| {
        fast_entries_scanned.set(count);
        on_entries_scanned(count);
    }) {
        Ok(app_fast_ntfs::ScanOutcome::Complete(candidates)) => {
            return audit_from_fast_ntfs_candidates(&root, candidates, &exclusions, cancellation);
        }
        Ok(app_fast_ntfs::ScanOutcome::Cancelled) => {
            return LargeFileScanAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                cancelled: true,
                configuration_error: None,
            };
        }
        Err(error) => {
            if cancellation.is_cancelled() {
                return LargeFileScanAudit {
                    candidates: Vec::new(),
                    scan_errors: Vec::new(),
                    cancelled: true,
                    configuration_error: None,
                };
            }
            fallback_roots.push(LargeFileFallbackRoot {
                root,
                exclusions,
                warning: Some(format!("NTFS MFT 快速扫描不可用，已回退目录遍历：{error}")),
            });
            LargeFileScanAudit {
                candidates: Vec::new(),
                scan_errors: Vec::new(),
                cancelled: false,
                configuration_error: None,
            }
        }
    }
}

#[cfg(windows)]
fn audit_from_fast_ntfs_candidates(
    root: &std::path::Path,
    fast_candidates: Vec<app_fast_ntfs::LargeFileCandidate>,
    exclusions: &[std::path::PathBuf],
    cancellation: &CancellationToken,
) -> LargeFileScanAudit {
    let mut audit = LargeFileScanAudit {
        candidates: Vec::with_capacity(fast_candidates.len()),
        scan_errors: Vec::new(),
        cancelled: false,
        configuration_error: None,
    };
    for candidate in fast_candidates {
        if cancellation.is_cancelled() {
            audit.candidates.clear();
            audit.cancelled = true;
            return audit;
        }
        let path = candidate.path;
        if is_excluded_path(&path, exclusions) {
            continue;
        }
        if let Err(error) = super::portable_migration::ensure_no_reparse_ancestors(&path) {
            record_scan_error(&mut audit.scan_errors, error);
            continue;
        }
        match reparse_attributes(&path) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => {
                record_scan_error(&mut audit.scan_errors, error);
                continue;
            }
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && metadata.len() == candidate.size_bytes => {
                metadata
            }
            Ok(_) => {
                record_scan_error(
                    &mut audit.scan_errors,
                    format!("MFT 结果在复核时已变化，已跳过：{}", path.display()),
                );
                continue;
            }
            Err(error) => {
                record_scan_error(
                    &mut audit.scan_errors,
                    format!("MFT 结果在复核时不可读取：{}：{error}", path.display()),
                );
                continue;
            }
        };
        let modified = metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
        let modified_seconds = modified
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let relative_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .trim_start_matches(['\\', '/'])
            .to_owned();
        audit.candidates.push(CleanupCandidate {
            category: "CCleanerLargeFile".to_owned(),
            root_path: root.to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            relative_path,
            byte_count: candidate.size_bytes,
            last_modified_unix_seconds: modified_seconds,
        });
    }
    audit
}

#[cfg(windows)]
fn scan_large_file_tree(
    root: &std::path::Path,
    request: &LargeFileScanRequest,
    cancellation: &CancellationToken,
    exclusions: &[std::path::PathBuf],
) -> LargeFileScanAudit {
    let fallback_root = LargeFileFallbackRoot {
        root: root.to_path_buf(),
        exclusions: exclusions.to_vec(),
        warning: None,
    };
    scan_large_file_trees_with_progress(&[fallback_root], request, cancellation, 4, 0, &|_| {})
}

#[cfg(windows)]
fn scan_large_file_trees_with_progress(
    fallback_roots: &[LargeFileFallbackRoot],
    request: &LargeFileScanRequest,
    cancellation: &CancellationToken,
    worker_count: usize,
    entries_before_scan: u64,
    on_entries_scanned: &dyn Fn(u64),
) -> LargeFileScanAudit {
    let mut scan_errors = Vec::new();
    let mut ranked = BinaryHeap::<Reverse<(u64, String, String, u64, usize)>>::new();
    let mut entries_scanned = 0u64;
    let worker_count = worker_count.clamp(1, 24);
    let work_queue = Mutex::new(FallbackWorkQueue {
        pending: fallback_roots
            .iter()
            .enumerate()
            .map(|(root_index, fallback_root)| FallbackDirectory {
                root_index,
                path: fallback_root.root.clone(),
            })
            .collect(),
        pending_by_root: vec![1; fallback_roots.len()],
        active_workers: 0,
    });
    let work_ready = Condvar::new();
    let cancellation_seen = AtomicBool::new(false);
    let directory_limit_seen = AtomicBool::new(false);
    let (sender, receiver) = std::sync::mpsc::sync_channel(64);

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let sender = sender.clone();
            let work_queue = &work_queue;
            let work_ready = &work_ready;
            let cancellation_seen = &cancellation_seen;
            let directory_limit_seen = &directory_limit_seen;
            let fallback_roots = fallback_roots;
            scope.spawn(move || {
                let mut worker_errors = Vec::new();
                let mut worker_ranked =
                    BinaryHeap::<Reverse<(u64, String, String, u64, usize)>>::new();
                let mut entries_since_progress = 0u64;

                loop {
                    let directory = {
                        let mut queue = work_queue
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        loop {
                            if cancellation.is_cancelled() {
                                cancellation_seen.store(true, Ordering::Release);
                                break None;
                            }
                            if directory_limit_seen.load(Ordering::Acquire) {
                                break None;
                            }
                            if let Some(directory) = queue.pending.pop() {
                                queue.pending_by_root[directory.root_index] = queue.pending_by_root
                                    [directory.root_index]
                                    .saturating_sub(1);
                                queue.active_workers += 1;
                                break Some(directory);
                            }
                            if queue.active_workers == 0 {
                                break None;
                            }
                            queue = work_ready
                                .wait(queue)
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                        }
                    };
                    let Some(directory) = directory else {
                        break;
                    };
                    let fallback_root = &fallback_roots[directory.root_index];

                    match std::fs::read_dir(&directory.path) {
                        Ok(entries) => {
                            for entry in entries {
                                if cancellation.is_cancelled()
                                    || directory_limit_seen.load(Ordering::Acquire)
                                {
                                    if cancellation.is_cancelled() {
                                        cancellation_seen.store(true, Ordering::Release);
                                    }
                                    break;
                                }
                                let entry = match entry {
                                    Ok(entry) => entry,
                                    Err(error) => {
                                        record_scan_error(
                                            &mut worker_errors,
                                            format!(
                                                "读取目录项失败（{}）：{error}",
                                                directory.path.display()
                                            ),
                                        );
                                        continue;
                                    }
                                };
                                entries_since_progress =
                                    entries_since_progress.saturating_add(1);
                                if entries_since_progress >= 256 {
                                    let _ = sender.send(FallbackScanMessage::Progress(
                                        entries_since_progress,
                                    ));
                                    entries_since_progress = 0;
                                }
                                let path = entry.path();
                                if is_excluded_path(&path, &fallback_root.exclusions) {
                                    continue;
                                }
                                match reparse_attributes(&path) {
                                    Ok(true) => continue,
                                    Ok(false) => {}
                                    Err(error) => {
                                        record_scan_error(
                                            &mut worker_errors,
                                            format!(
                                                "读取文件属性失败（{}）：{error}",
                                                path.display()
                                            ),
                                        );
                                        continue;
                                    }
                                }
                                let metadata = match std::fs::symlink_metadata(&path) {
                                    Ok(metadata) => metadata,
                                    Err(error) => {
                                        record_scan_error(
                                            &mut worker_errors,
                                            format!(
                                                "读取文件元数据失败（{}）：{error}",
                                                path.display()
                                            ),
                                        );
                                        continue;
                                    }
                                };
                                if metadata.is_dir() {
                                    let mut queue = work_queue
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    let root_index = directory.root_index;
                                    if queue.pending_by_root[root_index]
                                        >= MAX_PENDING_SCAN_DIRECTORIES
                                    {
                                        record_scan_error(
                                            &mut worker_errors,
                                            format!(
                                                "待扫描目录超过安全上限（{MAX_PENDING_SCAN_DIRECTORIES}），已停止本次扫描。"
                                            ),
                                        );
                                        directory_limit_seen.store(true, Ordering::Release);
                                        work_ready.notify_all();
                                        break;
                                    }
                                    queue.pending_by_root[root_index] += 1;
                                    queue.pending.push(FallbackDirectory {
                                        root_index,
                                        path,
                                    });
                                    work_ready.notify_one();
                                    continue;
                                }
                                if !metadata.is_file()
                                    || metadata.len() < request.minimum_size_bytes
                                    || should_skip_large_file(
                                        &path.to_string_lossy(),
                                        request.skip_optional_images,
                                    )
                                {
                                    continue;
                                }
                                let path_text = path.to_string_lossy().into_owned();
                                let modified =
                                    metadata.modified().unwrap_or(std::time::UNIX_EPOCH);
                                let modified_seconds = modified
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs();
                                worker_ranked.push(Reverse((
                                    metadata.len(),
                                    path_text.to_lowercase(),
                                    path_text,
                                    modified_seconds,
                                    directory.root_index,
                                )));
                                if worker_ranked.len() > request.result_limit {
                                    worker_ranked.pop();
                                }
                            }
                        }
                        Err(error) => record_scan_error(
                            &mut worker_errors,
                            format!("读取目录 {} 失败：{error}", directory.path.display()),
                        ),
                    }

                    let mut queue = work_queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    queue.active_workers = queue.active_workers.saturating_sub(1);
                    work_ready.notify_all();
                }

                if entries_since_progress > 0 {
                    let _ = sender.send(FallbackScanMessage::Progress(entries_since_progress));
                }
                let _ = sender.send(FallbackScanMessage::Done(FallbackWorkerResult {
                    scan_errors: worker_errors,
                    ranked: worker_ranked,
                }));
            });
        }
        drop(sender);

        let mut completed_workers = 0;
        while completed_workers < worker_count {
            match receiver.recv() {
                Ok(FallbackScanMessage::Progress(count)) => {
                    entries_scanned = entries_scanned.saturating_add(count);
                    on_entries_scanned(entries_before_scan.saturating_add(entries_scanned));
                }
                Ok(FallbackScanMessage::Done(result)) => {
                    for error in result.scan_errors {
                        record_scan_error(&mut scan_errors, error);
                    }
                    for candidate in result.ranked {
                        ranked.push(candidate);
                        if ranked.len() > request.result_limit {
                            ranked.pop();
                        }
                    }
                    completed_workers += 1;
                }
                Err(_) => break,
            }
        }
    });

    let cancelled = cancellation_seen.load(Ordering::Acquire) || cancellation.is_cancelled();
    let directory_limit_exceeded = directory_limit_seen.load(Ordering::Acquire);
    if !cancelled && !directory_limit_exceeded {
        for fallback_root in fallback_roots {
            if let Some(warning) = &fallback_root.warning {
                record_scan_error(&mut scan_errors, warning.clone());
            }
        }
    }
    if entries_scanned > 0 {
        on_entries_scanned(entries_before_scan.saturating_add(entries_scanned));
    }
    let candidates = if cancelled || directory_limit_exceeded {
        Vec::new()
    } else {
        let mut candidates = ranked
            .into_iter()
            .map(
                |Reverse((byte_count, _, path, last_modified_unix_seconds, root_index))| {
                    let candidate_path = std::path::PathBuf::from(&path);
                    let root = &fallback_roots[root_index];
                    let relative_path = candidate_path
                        .strip_prefix(&root.root)
                        .unwrap_or(&candidate_path)
                        .to_string_lossy()
                        .trim_start_matches(['\\', '/'])
                        .to_owned();
                    CleanupCandidate {
                        category: "CCleanerLargeFile".to_owned(),
                        root_path: root.root.to_string_lossy().into_owned(),
                        path,
                        relative_path,
                        byte_count,
                        last_modified_unix_seconds,
                    }
                },
            )
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| {
            right
                .byte_count
                .cmp(&left.byte_count)
                .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
        });
        candidates
    };
    LargeFileScanAudit {
        candidates,
        scan_errors,
        cancelled,
        configuration_error: directory_limit_exceeded
            .then(|| DIRECTORY_LIMIT_CONFIGURATION_ERROR.to_owned()),
    }
}

#[cfg(windows)]
struct LargeFileFallbackRoot {
    root: std::path::PathBuf,
    exclusions: Vec<std::path::PathBuf>,
    warning: Option<String>,
}

#[cfg(windows)]
struct FallbackDirectory {
    root_index: usize,
    path: std::path::PathBuf,
}

#[cfg(windows)]
struct FallbackWorkQueue {
    pending: Vec<FallbackDirectory>,
    pending_by_root: Vec<usize>,
    active_workers: usize,
}

#[cfg(windows)]
enum FallbackScanMessage {
    Progress(u64),
    Done(FallbackWorkerResult),
}

#[cfg(windows)]
struct FallbackWorkerResult {
    scan_errors: Vec<String>,
    ranked: BinaryHeap<Reverse<(u64, String, String, u64, usize)>>,
}

#[cfg(windows)]
fn record_scan_error(scan_errors: &mut Vec<String>, error: String) {
    if scan_errors.len() < MAX_SCAN_ERRORS {
        scan_errors.push(error);
    } else if scan_errors.len() == MAX_SCAN_ERRORS {
        scan_errors.push(MORE_SCAN_ERRORS_OMITTED.to_owned());
    }
}

#[cfg(windows)]
fn normalize_drive_root(value: &str) -> Option<std::path::PathBuf> {
    use std::path::{Component, Path, PathBuf, Prefix};

    let path = Path::new(value);
    let components = path.components().collect::<Vec<_>>();
    let has_local_disk_prefix = matches!(
        components.first(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_))
    );
    if !path.is_absolute()
        || components.len() != 2
        || !has_local_disk_prefix
        || !matches!(components[1], Component::RootDir)
    {
        return None;
    }
    Some(PathBuf::from(
        path.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_owned()
            + "\\",
    ))
}

#[cfg(windows)]
fn large_file_exclusions(root: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut exclusions = vec![
        root.join("Windows\\WinSxS"),
        root.join("Windows\\Installer"),
    ];
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(path) = std::env::var_os(variable) {
            exclusions.push(std::path::PathBuf::from(path));
        }
    }
    exclusions
}

#[cfg(windows)]
fn is_excluded_path(path: &std::path::Path, exclusions: &[std::path::PathBuf]) -> bool {
    let candidate = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    exclusions.iter().any(|excluded| {
        let excluded = excluded
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        candidate == excluded || candidate.starts_with(&(excluded + "\\"))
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
        return Err("GetFileAttributesW failed".to_owned());
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(all(test, windows))]
mod tests {
    use super::{normalize_drive_root, scan_large_file_tree};
    use app_core::cancellation::CancellationToken;
    use app_core::large_file_scan::LargeFileScanRequest;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "AntiDefender-LargeFiles-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn scans_only_large_regular_files_applies_exclusions_and_result_limit() {
        let root = temp_root();
        let excluded = root.join("excluded");
        std::fs::create_dir_all(&excluded).expect("create test directories");
        std::fs::write(root.join("large.txt"), [1_u8; 10]).expect("write large file");
        std::fs::write(root.join("image.vhdx"), [2_u8; 20]).expect("write optional image");
        std::fs::write(root.join("driver.sys"), [3_u8; 30]).expect("write system driver");
        std::fs::write(excluded.join("excluded.txt"), [4_u8; 40]).expect("write excluded file");

        let audit = scan_large_file_tree(
            &root,
            &LargeFileScanRequest {
                minimum_size_bytes: 5,
                result_limit: 1,
                skip_optional_images: true,
            },
            &CancellationToken::default(),
            std::slice::from_ref(&excluded),
        );

        assert_eq!(audit.candidates.len(), 1);
        assert_eq!(
            audit.candidates[0].path,
            root.join("large.txt").to_string_lossy().into_owned()
        );
        assert_eq!(audit.candidates[0].byte_count, 10);
        assert!(audit.scan_errors.is_empty());
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn cancellation_discards_partial_large_file_results() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        std::fs::write(root.join("large.txt"), [1_u8; 10]).expect("write large file");
        let cancellation = CancellationToken::default();
        cancellation.cancel();

        let audit = scan_large_file_tree(
            &root,
            &LargeFileScanRequest {
                minimum_size_bytes: 1,
                result_limit: 10,
                skip_optional_images: true,
            },
            &cancellation,
            &[],
        );

        assert!(audit.cancelled);
        assert!(audit.candidates.is_empty());
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn scan_root_accepts_local_drive_root_and_rejects_network_share() {
        assert_eq!(
            normalize_drive_root("C:\\").expect("local drive root"),
            std::path::PathBuf::from("C:\\")
        );
        assert!(normalize_drive_root("\\\\server\\share\\").is_none());
        assert!(normalize_drive_root("C:\\Temp").is_none());
    }
}
