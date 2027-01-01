#[cfg(test)]
use crate::disk_scan_profile::DiskMediaKind;
use crate::disk_scan_profile::DiskScanProfile;
use app_core::cancellation::CancellationToken;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const MAX_VISITED: usize = 200_000;
const MAX_RESULTS: usize = 500;
pub const MAX_DUPLICATE_SCAN_ROOTS: usize = 32;
const MAX_DURATION: Duration = Duration::from_secs(30);
const DUPLICATE_SCAN_PROGRESS_INTERVAL: u64 = 128;
const EMPTY_FOLDER_SCAN_PROGRESS_INTERVAL: usize = 500;
const LARGE_FILE_SCAN_PROGRESS_INTERVAL: usize = 500;
pub const DUPLICATE_SYSTEM_DRIVE_BLOCKED: &str = "__duplicate_system_drive_blocked__";
pub const DUPLICATE_SYSTEM_DRIVE_UNKNOWN: &str = "__duplicate_system_drive_unknown__";
pub const DUPLICATE_SCAN_ROOT_EXCLUDED: &str = "__duplicate_scan_root_excluded__";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DuplicateSystemDriveGuard {
    Allowed,
    Protected,
    Indeterminate,
}

pub struct LargeFileReport {
    pub root: PathBuf,
    pub disk_profile: DiskScanProfile,
    pub files: Vec<LargeFile>,
    pub matching_count: usize,
    pub matching_bytes: u64,
    pub skipped_directories: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LargeFileScanProgress {
    pub completed: u64,
}

#[derive(Debug)]
pub enum LargeFileScanError {
    Cancelled,
    Failed(String),
}

#[derive(Clone)]
pub struct LargeFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

pub struct DuplicateReport {
    pub roots: Vec<PathBuf>,
    pub groups: Vec<DuplicateGroup>,
    pub total_groups: usize,
    pub scanned_files: usize,
    pub hash_failures: usize,
    pub skipped_directories: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DuplicateScanPhase {
    DirectoryWalk,
    PrefixHashing,
    FullHashing,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DuplicateScanProgress {
    pub phase: DuplicateScanPhase,
    pub completed: u64,
    pub total: Option<u64>,
    pub candidate_groups: Option<u64>,
}

#[derive(Debug)]
pub enum DuplicateScanError {
    Cancelled,
    Failed(String),
}

impl DuplicateScanError {
    #[cfg(test)]
    fn into_message(self) -> String {
        match self {
            Self::Cancelled => "Duplicate scan cancelled.".to_owned(),
            Self::Failed(message) => message,
        }
    }
}

pub struct DuplicateGroup {
    pub files: Vec<DuplicateFile>,
    pub reclaimable_bytes: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone)]
pub struct DuplicateFile {
    pub root_index: usize,
    pub scan_root: PathBuf,
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

pub struct EmptyFolderReport {
    pub root: PathBuf,
    pub folders: Vec<PathBuf>,
    pub total_count: usize,
    pub skipped_directories: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EmptyFolderScanProgress {
    pub completed: u64,
}

#[derive(Debug)]
pub enum EmptyFolderScanError {
    Cancelled,
    Failed(String),
}

pub fn default_scan_path() -> String {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(|value| PathBuf::from(value).to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn scan_with_progress(
    path: &str,
    minimum_mb: &str,
    skip_optional_files: bool,
    cancellation: &CancellationToken,
    on_progress: &(dyn Fn(LargeFileScanProgress) + Sync),
) -> Result<LargeFileReport, LargeFileScanError> {
    if cancellation.is_cancelled() {
        return Err(LargeFileScanError::Cancelled);
    }
    let minimum_bytes = parse_minimum(minimum_mb).map_err(LargeFileScanError::Failed)?;
    let root = prepare_root(path).map_err(LargeFileScanError::Failed)?;
    let disk_profile = crate::disk_scan_profile::profile_for_path(path, false)
        .map_err(LargeFileScanError::Failed)?;
    scan_folder_parallel(
        &root,
        minimum_bytes,
        disk_profile,
        skip_optional_files,
        cancellation,
        on_progress,
    )
}

pub fn scan_duplicates_with_progress(
    paths: &[PathBuf],
    minimum_mb: &str,
    cancellation: &CancellationToken,
    on_progress: &dyn Fn(DuplicateScanProgress),
) -> Result<DuplicateReport, DuplicateScanError> {
    let minimum_bytes = parse_minimum(minimum_mb).map_err(DuplicateScanError::Failed)?;
    let roots = prepare_duplicate_roots(paths).map_err(DuplicateScanError::Failed)?;
    scan_duplicates_roots_with_progress(&roots, minimum_bytes, cancellation, on_progress)
}

fn prepare_duplicate_roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() || paths.len() > MAX_DUPLICATE_SCAN_ROOTS {
        return Err(format!(
            "Choose between 1 and {MAX_DUPLICATE_SCAN_ROOTS} scan folders."
        ));
    }
    let mut roots = paths
        .iter()
        .map(|path| prepare_root_path(path))
        .collect::<Result<Vec<_>, _>>()?;
    if roots
        .iter()
        .any(|root| duplicate_scan_root_guard(root) != DuplicateSystemDriveGuard::Allowed)
    {
        return Err(DUPLICATE_SCAN_ROOT_EXCLUDED.to_owned());
    }
    roots.sort_by_key(|path| (path.components().count(), path.clone()));
    roots.dedup();
    let mut disjoint = Vec::with_capacity(roots.len());
    for root in roots {
        if disjoint
            .iter()
            .any(|parent: &PathBuf| root.starts_with(parent))
        {
            continue;
        }
        disjoint.push(root);
    }
    if disjoint.is_empty() {
        return Err("Choose at least one valid scan folder.".to_owned());
    }
    Ok(disjoint)
}

pub fn scan_empty_folders_with_progress(
    path: &str,
    cancellation: &CancellationToken,
    on_progress: &dyn Fn(EmptyFolderScanProgress),
) -> Result<EmptyFolderReport, EmptyFolderScanError> {
    if cancellation.is_cancelled() {
        return Err(EmptyFolderScanError::Cancelled);
    }
    let root = prepare_root(path).map_err(EmptyFolderScanError::Failed)?;
    scan_empty_folder_tree_with_progress(&root, cancellation, on_progress)
}

#[cfg(test)]
fn scan_empty_folder_tree(root: &Path) -> Result<EmptyFolderReport, String> {
    scan_empty_folder_tree_with_progress(root, &CancellationToken::default(), &|_| {}).map_err(
        |error| match error {
            EmptyFolderScanError::Cancelled => "Empty-folder scan cancelled.".to_owned(),
            EmptyFolderScanError::Failed(message) => message,
        },
    )
}

fn scan_empty_folder_tree_with_progress(
    root: &Path,
    cancellation: &CancellationToken,
    on_progress: &dyn Fn(EmptyFolderScanProgress),
) -> Result<EmptyFolderReport, EmptyFolderScanError> {
    let started = Instant::now();
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0;
    let mut skipped_directories = 0;
    let mut folders = Vec::new();
    let mut total_count = 0;
    while let Some(directory) = stack.pop() {
        if cancellation.is_cancelled() {
            return Err(EmptyFolderScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(EmptyFolderScanError::Failed(
                "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
            ));
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                skipped_directories += 1;
                continue;
            }
        };
        let mut has_entries = false;
        for entry in entries {
            if cancellation.is_cancelled() {
                return Err(EmptyFolderScanError::Cancelled);
            }
            has_entries = true;
            visited += 1;
            if visited % EMPTY_FOLDER_SCAN_PROGRESS_INTERVAL == 0 {
                if started.elapsed() > MAX_DURATION {
                    return Err(EmptyFolderScanError::Failed(
                        "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
                    ));
                }
                on_progress(EmptyFolderScanProgress {
                    completed: visited as u64,
                });
            }
            if visited > MAX_VISITED {
                return Err(EmptyFolderScanError::Failed(
                    "Scan exceeded 200,000 entries. Choose a smaller folder.".to_owned(),
                ));
            }
            let Ok(entry) = entry else {
                skipped_directories += 1;
                continue;
            };
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                skipped_directories += 1;
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                if cfg!(target_os = "macos") && path.extension().is_some_and(|value| value == "app")
                {
                    continue;
                }
                stack.push(path);
            }
        }
        if cancellation.is_cancelled() {
            return Err(EmptyFolderScanError::Cancelled);
        }
        if !has_entries && directory != root {
            total_count += 1;
            if folders.len() < MAX_RESULTS {
                folders.push(directory);
            }
        }
    }
    if cancellation.is_cancelled() {
        return Err(EmptyFolderScanError::Cancelled);
    }
    if visited > 0 && visited % EMPTY_FOLDER_SCAN_PROGRESS_INTERVAL != 0 {
        on_progress(EmptyFolderScanProgress {
            completed: visited as u64,
        });
    }
    folders.sort();
    Ok(EmptyFolderReport {
        root: root.to_path_buf(),
        folders,
        total_count,
        skipped_directories,
    })
}

pub fn move_empty_folder_to_trash(root: &Path, folder: &Path) -> Result<String, String> {
    move_empty_folder_with(root, folder, |path| {
        if let Some(fixture) = crate::gui_e2e::sandbox::root() {
            return crate::gui_e2e::sandbox::trash(fixture, path);
        }
        trash::delete(path)
            .map_err(|error| format!("Could not move folder to {}: {error}", trash_name()))
    })?;
    Ok(format!("Moved {} to {}.", folder.display(), trash_name()))
}

pub fn trash_name() -> &'static str {
    if cfg!(windows) {
        "Recycle Bin"
    } else {
        "Trash"
    }
}

fn move_empty_folder_with(
    root: &Path,
    folder: &Path,
    move_to_trash: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    validate_child_path(root, folder, false)?;
    let mut entries = fs::read_dir(folder)
        .map_err(|error| format!("Could not read folder before moving it: {error}"))?;
    match entries.next() {
        None => move_to_trash(folder),
        Some(Ok(_)) => Err("The folder is no longer empty. Scan again.".to_owned()),
        Some(Err(error)) => Err(format!("Could not verify that folder is empty: {error}")),
    }
}

pub fn move_large_file_to_trash(root: &Path, file: &LargeFile) -> Result<String, String> {
    validate_large_file(root, file)?;
    if let Some(fixture) = crate::gui_e2e::sandbox::root() {
        crate::gui_e2e::sandbox::trash(fixture, &file.path)?;
    } else {
        trash::delete(&file.path)
            .map_err(|error| format!("Could not move file to {}: {error}", trash_name()))?;
    }
    Ok(format!(
        "Moved {} to {}.",
        file.path.display(),
        trash_name()
    ))
}

pub fn move_duplicate_to_trash(
    roots: &[PathBuf],
    keeper: &DuplicateFile,
    candidate: &DuplicateFile,
    expected_hash: [u8; 32],
) -> Result<String, String> {
    if roots.is_empty() || roots.len() > MAX_DUPLICATE_SCAN_ROOTS {
        return Err("The duplicate scan roots are invalid. Scan again.".to_owned());
    }
    let keeper_root = roots
        .get(keeper.root_index)
        .ok_or_else(|| "The duplicate scan root changed. Scan again.".to_owned())?;
    let candidate_root = roots
        .get(candidate.root_index)
        .ok_or_else(|| "The duplicate scan root changed. Scan again.".to_owned())?;
    if keeper_root != &keeper.scan_root || candidate_root != &candidate.scan_root {
        return Err("The duplicate scan root changed. Scan again.".to_owned());
    }
    match duplicate_candidate_system_drive_guard(&candidate.path) {
        DuplicateSystemDriveGuard::Allowed => {}
        DuplicateSystemDriveGuard::Protected => {
            return Err(DUPLICATE_SYSTEM_DRIVE_BLOCKED.to_owned());
        }
        DuplicateSystemDriveGuard::Indeterminate => {
            return Err(DUPLICATE_SYSTEM_DRIVE_UNKNOWN.to_owned());
        }
    }
    verify_duplicate_pair(
        keeper_root,
        keeper,
        candidate_root,
        candidate,
        expected_hash,
    )?;
    trash::delete(&candidate.path)
        .map_err(|error| format!("Could not move duplicate to {}: {error}", trash_name()))?;
    Ok(format!(
        "Moved {} to {}.",
        candidate.path.display(),
        trash_name()
    ))
}

pub fn duplicate_candidate_system_drive_guard(path: &Path) -> DuplicateSystemDriveGuard {
    if !cfg!(windows) {
        return DuplicateSystemDriveGuard::Allowed;
    }
    let Some(path_drive) = path_drive_letter(path) else {
        if is_volume_guid_path(path) {
            return DuplicateSystemDriveGuard::Indeterminate;
        }
        return DuplicateSystemDriveGuard::Allowed;
    };
    match windows_system_drive_letter() {
        Some(system_drive) if system_drive == path_drive => DuplicateSystemDriveGuard::Protected,
        Some(_) => DuplicateSystemDriveGuard::Allowed,
        None => DuplicateSystemDriveGuard::Indeterminate,
    }
}

/// More Clean hides C: from duplicate scans. Rust also blocks the runtime-detected system drive
/// so a non-C Windows installation remains protected while its root is scanned.
pub fn duplicate_scan_root_guard(path: &Path) -> DuplicateSystemDriveGuard {
    if !cfg!(windows) {
        return DuplicateSystemDriveGuard::Allowed;
    }
    if path_drive_letter(path).is_some_and(|drive| drive == b'C') {
        return DuplicateSystemDriveGuard::Protected;
    }
    duplicate_candidate_system_drive_guard(path)
}

fn is_volume_guid_path(path: &Path) -> bool {
    let path = path.to_string_lossy();
    let volume_prefix = r"\\?\Volume{";
    path.get(..volume_prefix.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(volume_prefix))
}

fn path_drive_letter(path: &Path) -> Option<u8> {
    let path = path.to_string_lossy();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let bytes = path.as_bytes();
    (bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic())
        .then(|| bytes[0].to_ascii_uppercase())
}

fn windows_system_drive_letter() -> Option<u8> {
    static SYSTEM_DRIVE: OnceLock<Option<u8>> = OnceLock::new();
    *SYSTEM_DRIVE.get_or_init(|| {
        let system_drive = std::env::var("SystemDrive")
            .ok()
            .and_then(|value| path_drive_letter(Path::new(&value)));
        let system_root = std::env::var("SystemRoot")
            .ok()
            .and_then(|value| path_drive_letter(Path::new(&value)));
        match (system_drive, system_root) {
            (Some(drive), Some(root_drive)) if drive == root_drive => Some(drive),
            (Some(drive), None) | (None, Some(drive)) => Some(drive),
            (None, None) | (Some(_), Some(_)) => None,
        }
    })
}

fn verify_duplicate_pair(
    keeper_root: &Path,
    keeper: &DuplicateFile,
    candidate_root: &Path,
    candidate: &DuplicateFile,
    expected_hash: [u8; 32],
) -> Result<(), String> {
    if keeper_root != keeper.scan_root.as_path() || candidate_root != candidate.scan_root.as_path()
    {
        return Err("The duplicate scan root changed. Scan again.".to_owned());
    }
    if keeper.path == candidate.path || keeper.size != candidate.size {
        return Err("Choose a different file to keep.".to_owned());
    }
    for (root, path) in [(keeper_root, keeper), (candidate_root, candidate)] {
        validate_child_path(root, &path.path, true)?;
        let metadata = fs::symlink_metadata(&path.path)
            .map_err(|error| format!("Could not inspect duplicate: {error}"))?;
        if metadata.len() != path.size
            || path
                .modified
                .is_some_and(|modified| metadata.modified().ok() != Some(modified))
        {
            return Err("A duplicate changed size. Scan again.".to_owned());
        }
        if hash_file(&path.path, None, Instant::now())? != expected_hash {
            return Err("A duplicate changed content. Scan again.".to_owned());
        }
    }
    Ok(())
}

fn validate_large_file(root: &Path, file: &LargeFile) -> Result<(), String> {
    validate_child_path(root, &file.path, true)?;
    let metadata = fs::symlink_metadata(&file.path)
        .map_err(|error| format!("Could not inspect file: {error}"))?;
    if metadata.len() != file.size || file.modified != metadata.modified().ok() {
        return Err("The file has changed since scanning. Scan again.".to_owned());
    }
    if file.modified.is_none() {
        return Err(
            "The file modification time is unavailable. It cannot be safely moved.".to_owned(),
        );
    }
    Ok(())
}

fn validate_child_path(root: &Path, path: &Path, expect_file: bool) -> Result<(), String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "The item is outside the scanned root.".to_owned())?;
    if relative.as_os_str().is_empty()
        || !relative
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
    {
        return Err("Only an item inside the scanned root can be moved.".to_owned());
    }
    let canonical_root = prepare_root_path(root)?;
    if canonical_root != root {
        return Err("The scanned root has changed. Scan again.".to_owned());
    }
    let mut current = root.to_path_buf();
    let last_index = relative.components().count() - 1;
    for (index, component) in relative.components().enumerate() {
        current.push(component);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|error| format!("Could not inspect item: {error}"))?;
        let valid_type = if expect_file && index == last_index {
            metadata.is_file()
        } else {
            metadata.is_dir()
        };
        if metadata.file_type().is_symlink() || !valid_type {
            return Err(
                "The item path changed or contains a symbolic link. Scan again.".to_owned(),
            );
        }
    }
    if path
        .canonicalize()
        .map_err(|error| format!("Could not resolve item: {error}"))?
        != path
    {
        return Err("The item path resolves elsewhere. Scan again.".to_owned());
    }
    Ok(())
}

fn parse_minimum(input: &str) -> Result<u64, String> {
    let minimum_mb = input
        .trim()
        .parse::<u64>()
        .map_err(|_| "Enter a whole-number size from 1 to 102400 MiB.".to_owned())?;
    if !(1..=102_400).contains(&minimum_mb) {
        return Err("Enter a whole-number size from 1 to 102400 MiB.".to_owned());
    }
    Ok(minimum_mb * 1_048_576)
}

fn prepare_root(path: &str) -> Result<PathBuf, String> {
    let root = Path::new(path.trim());
    prepare_root_path(root)
}

fn prepare_root_path(root: &Path) -> Result<PathBuf, String> {
    if fs::symlink_metadata(root)
        .map_err(|error| format!("Could not inspect scan folder: {error}"))?
        .file_type()
        .is_symlink()
    {
        return Err("Choose a folder that is not a symbolic link.".to_owned());
    }
    let root = root
        .canonicalize()
        .map_err(|error| format!("Could not open scan folder: {error}"))?;
    if !root.is_dir() {
        return Err("Choose an existing folder to scan.".to_owned());
    }
    Ok(root)
}

#[cfg(test)]
fn scan_folder(root: &Path, minimum_bytes: u64) -> Result<LargeFileReport, String> {
    let mut top = BTreeSet::new();
    let mut matching_count = 0;
    let mut matching_bytes = 0_u64;
    let skipped_directories = walk_files(root, minimum_bytes, |path, size, modified| {
        matching_count += 1;
        matching_bytes = matching_bytes.saturating_add(size);
        top.insert((size, path, modified));
        if top.len() > MAX_RESULTS {
            top.pop_first();
        }
    })?;
    Ok(LargeFileReport {
        root: root.to_path_buf(),
        disk_profile: DiskScanProfile {
            requested_path: root.to_string_lossy().into_owned(),
            media_kind: DiskMediaKind::Unknown,
            workers: DiskMediaKind::Unknown.worker_count(),
            force_refreshed: false,
            cache_warning: None,
        },
        files: top
            .into_iter()
            .rev()
            .map(|(size, path, modified)| LargeFile {
                path,
                size,
                modified,
            })
            .collect(),
        matching_count,
        matching_bytes,
        skipped_directories,
    })
}

#[derive(Default)]
struct ParallelScanBatch {
    next_directories: Vec<PathBuf>,
    top: BTreeSet<(u64, PathBuf, Option<SystemTime>)>,
    matching_count: usize,
    matching_bytes: u64,
    skipped_directories: usize,
}

fn scan_folder_parallel(
    root: &Path,
    minimum_bytes: u64,
    disk_profile: DiskScanProfile,
    skip_optional_files: bool,
    cancellation: &CancellationToken,
    on_progress: &(dyn Fn(LargeFileScanProgress) + Sync),
) -> Result<LargeFileReport, LargeFileScanError> {
    let started = Instant::now();
    let workers = disk_profile.workers.max(1);
    let mut directories = vec![root.to_path_buf()];
    let mut top = BTreeSet::new();
    let mut matching_count = 0;
    let mut matching_bytes = 0_u64;
    let mut skipped_directories = 0;
    let visited = AtomicUsize::new(0);
    let entry_limit_reached = AtomicBool::new(false);
    let progress_reported = AtomicUsize::new(0);
    let progress_lock = Mutex::new(());

    while !directories.is_empty() {
        if cancellation.is_cancelled() {
            return Err(LargeFileScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(LargeFileScanError::Failed(
                "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
            ));
        }
        let next_directory = AtomicUsize::new(0);
        let next_directories = Mutex::new(Vec::new());
        let batches = Mutex::new(Vec::<ParallelScanBatch>::new());
        let worker_count = workers.min(directories.len()).max(1);
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                scope.spawn(|| {
                    let mut batch = ParallelScanBatch::default();
                    loop {
                        if cancellation.is_cancelled()
                            || started.elapsed() > MAX_DURATION
                            || entry_limit_reached.load(Ordering::Relaxed)
                        {
                            break;
                        }
                        let index = next_directory.fetch_add(1, Ordering::Relaxed);
                        let Some(directory) = directories.get(index) else {
                            break;
                        };
                        let entries = match fs::read_dir(directory) {
                            Ok(entries) => entries,
                            Err(_) => {
                                batch.skipped_directories += 1;
                                continue;
                            }
                        };
                        for entry in entries {
                            if cancellation.is_cancelled()
                                || started.elapsed() > MAX_DURATION
                                || entry_limit_reached.load(Ordering::Relaxed)
                            {
                                break;
                            }
                            if visited
                                .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                                    (count < MAX_VISITED).then_some(count + 1)
                                })
                                .is_err()
                            {
                                entry_limit_reached.store(true, Ordering::Relaxed);
                                break;
                            }
                            let scanned = visited.load(Ordering::Relaxed);
                            if scanned.saturating_sub(progress_reported.load(Ordering::Relaxed))
                                >= LARGE_FILE_SCAN_PROGRESS_INTERVAL
                            {
                                let _progress_guard = progress_lock
                                    .lock()
                                    .unwrap_or_else(|error| error.into_inner());
                                let scanned = visited.load(Ordering::Relaxed);
                                let reported = progress_reported.load(Ordering::Relaxed);
                                if scanned.saturating_sub(reported)
                                    >= LARGE_FILE_SCAN_PROGRESS_INTERVAL
                                {
                                    progress_reported.store(scanned, Ordering::Relaxed);
                                    on_progress(LargeFileScanProgress {
                                        completed: scanned as u64,
                                    });
                                }
                            }
                            let Ok(entry) = entry else { continue };
                            let name = entry.file_name();
                            if name.to_string_lossy().starts_with('.') {
                                continue;
                            }
                            let path = entry.path();
                            let Ok(metadata) = fs::symlink_metadata(&path) else {
                                continue;
                            };
                            if metadata.file_type().is_symlink() {
                                continue;
                            }
                            if metadata.is_dir() {
                                if cfg!(target_os = "macos")
                                    && path.extension().is_some_and(|value| value == "app")
                                {
                                    continue;
                                }
                                batch.next_directories.push(path);
                            } else if metadata.is_file()
                                && metadata.len() >= minimum_bytes
                                && !app_core::large_file_scan::should_skip_large_file(
                                    &path.to_string_lossy(),
                                    skip_optional_files,
                                )
                            {
                                let size = metadata.len();
                                batch.matching_count += 1;
                                batch.matching_bytes = batch.matching_bytes.saturating_add(size);
                                batch.top.insert((size, path, metadata.modified().ok()));
                                if batch.top.len() > MAX_RESULTS {
                                    batch.top.pop_first();
                                }
                            }
                        }
                    }
                    next_directories
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .append(&mut batch.next_directories);
                    batches
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .push(batch);
                });
            }
        });

        if cancellation.is_cancelled() {
            return Err(LargeFileScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(LargeFileScanError::Failed(
                "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
            ));
        }
        if entry_limit_reached.load(Ordering::Relaxed) {
            return Err(LargeFileScanError::Failed(
                "Scan exceeded 200,000 entries. Choose a smaller folder.".to_owned(),
            ));
        }
        for mut batch in batches
            .into_inner()
            .unwrap_or_else(|error| error.into_inner())
        {
            matching_count += batch.matching_count;
            matching_bytes = matching_bytes.saturating_add(batch.matching_bytes);
            skipped_directories += batch.skipped_directories;
            top.append(&mut batch.top);
            while top.len() > MAX_RESULTS {
                top.pop_first();
            }
        }
        directories = next_directories
            .into_inner()
            .unwrap_or_else(|error| error.into_inner());
    }

    if cancellation.is_cancelled() {
        return Err(LargeFileScanError::Cancelled);
    }

    let scanned = visited.load(Ordering::Relaxed);
    if scanned > progress_reported.load(Ordering::Relaxed) {
        on_progress(LargeFileScanProgress {
            completed: scanned as u64,
        });
    }

    Ok(LargeFileReport {
        root: root.to_path_buf(),
        disk_profile,
        files: top
            .into_iter()
            .rev()
            .map(|(size, path, modified)| LargeFile {
                path,
                size,
                modified,
            })
            .collect(),
        matching_count,
        matching_bytes,
        skipped_directories,
    })
}

#[cfg(test)]
fn walk_files(
    root: &Path,
    minimum_bytes: u64,
    visit: impl FnMut(PathBuf, u64, Option<SystemTime>),
) -> Result<usize, String> {
    walk_files_with_progress(root, minimum_bytes, visit, &|_| {})
}

#[cfg(test)]
fn walk_files_with_progress(
    root: &Path,
    minimum_bytes: u64,
    visit: impl FnMut(PathBuf, u64, Option<SystemTime>),
    on_entries_scanned: &dyn Fn(u64),
) -> Result<usize, String> {
    walk_files_with_progress_and_cancel(root, minimum_bytes, visit, on_entries_scanned, None)
        .map_err(DuplicateScanError::into_message)
}

#[cfg(test)]
fn walk_files_with_progress_and_cancel(
    root: &Path,
    minimum_bytes: u64,
    mut visit: impl FnMut(PathBuf, u64, Option<SystemTime>),
    on_entries_scanned: &dyn Fn(u64),
    cancellation: Option<&CancellationToken>,
) -> Result<usize, DuplicateScanError> {
    let started = Instant::now();
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0;
    let mut skipped_directories = 0;
    while let Some(directory) = stack.pop() {
        if cancellation.is_some_and(CancellationToken::is_cancelled) {
            return Err(DuplicateScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(DuplicateScanError::Failed(
                "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
            ));
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                skipped_directories += 1;
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_some_and(CancellationToken::is_cancelled) {
                return Err(DuplicateScanError::Cancelled);
            }
            visited += 1;
            if visited % 256 == 0 {
                on_entries_scanned(visited as u64);
            }
            if visited > MAX_VISITED {
                return Err(DuplicateScanError::Failed(
                    "Scan exceeded 200,000 entries. Choose a smaller folder.".to_owned(),
                ));
            }
            let Ok(entry) = entry else { continue };
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                if cfg!(target_os = "macos") && path.extension().is_some_and(|value| value == "app")
                {
                    continue;
                }
                stack.push(path);
            } else if metadata.is_file() && metadata.len() >= minimum_bytes {
                visit(path, metadata.len(), metadata.modified().ok());
            }
        }
    }
    if visited > 0 {
        on_entries_scanned(visited as u64);
    }
    Ok(skipped_directories)
}

#[cfg(test)]
fn scan_duplicates_folder(root: &Path, minimum_bytes: u64) -> Result<DuplicateReport, String> {
    let root = prepare_root_path(root)?;
    scan_duplicates_roots_with_progress(
        &[root],
        minimum_bytes,
        &CancellationToken::default(),
        &|_| {},
    )
    .map_err(DuplicateScanError::into_message)
}

fn scan_duplicates_roots_with_progress(
    roots: &[PathBuf],
    minimum_bytes: u64,
    cancellation: &CancellationToken,
    on_progress: &dyn Fn(DuplicateScanProgress),
) -> Result<DuplicateReport, DuplicateScanError> {
    let started = Instant::now();
    let mut by_size = BTreeMap::<u64, Vec<DuplicateFile>>::new();
    let mut scanned_files = 0;
    let skipped_directories = walk_duplicate_roots_with_progress_and_cancel(
        roots,
        minimum_bytes,
        started,
        |file| {
            scanned_files += 1;
            by_size.entry(file.size).or_default().push(file);
        },
        &|entries_scanned| {
            on_progress(DuplicateScanProgress {
                phase: DuplicateScanPhase::DirectoryWalk,
                completed: entries_scanned,
                total: None,
                candidate_groups: None,
            });
        },
        cancellation,
    )?;
    let mut hash_failures = 0;
    let mut by_prefix = BTreeMap::<(u64, [u8; 32]), Vec<DuplicateFile>>::new();
    let suspects = by_size
        .into_iter()
        .filter(|(_, paths)| paths.len() > 1)
        .collect::<Vec<_>>();
    let candidate_groups = suspects.len() as u64;
    let prefix_hash_total = suspects
        .iter()
        .map(|(_, paths)| paths.len() as u64)
        .fold(0u64, u64::saturating_add);
    if prefix_hash_total > 0 {
        on_progress(DuplicateScanProgress {
            phase: DuplicateScanPhase::PrefixHashing,
            completed: 0,
            total: Some(prefix_hash_total),
            candidate_groups: Some(candidate_groups),
        });
    }
    let mut prefix_hash_completed = 0u64;
    for (size, paths) in suspects {
        for file in paths {
            if cancellation.is_cancelled() {
                return Err(DuplicateScanError::Cancelled);
            }
            match hash_file_cancellable(&file.path, Some(4096), started, cancellation) {
                Ok(hash) => by_prefix.entry((size, hash)).or_default().push(file),
                Err(error @ DuplicateScanError::Cancelled) => return Err(error),
                Err(DuplicateScanError::Failed(error)) if error == "Scan exceeded 30 seconds." => {
                    return Err(DuplicateScanError::Failed(error));
                }
                Err(_) => hash_failures += 1,
            }
            prefix_hash_completed = prefix_hash_completed.saturating_add(1);
            if prefix_hash_completed % DUPLICATE_SCAN_PROGRESS_INTERVAL == 0
                || prefix_hash_completed == prefix_hash_total
            {
                on_progress(DuplicateScanProgress {
                    phase: DuplicateScanPhase::PrefixHashing,
                    completed: prefix_hash_completed,
                    total: Some(prefix_hash_total),
                    candidate_groups: Some(candidate_groups),
                });
            }
        }
    }
    let full_hash_total = by_prefix
        .values()
        .filter(|paths| paths.len() > 1)
        .map(|paths| paths.len() as u64)
        .fold(0u64, u64::saturating_add);
    if full_hash_total > 0 {
        on_progress(DuplicateScanProgress {
            phase: DuplicateScanPhase::FullHashing,
            completed: 0,
            total: Some(full_hash_total),
            candidate_groups: None,
        });
    }
    let mut full_hash_completed = 0u64;
    let mut groups = Vec::new();
    for ((size, _), paths) in by_prefix.into_iter().filter(|(_, paths)| paths.len() > 1) {
        if cancellation.is_cancelled() {
            return Err(DuplicateScanError::Cancelled);
        }
        let mut by_hash = BTreeMap::<[u8; 32], Vec<DuplicateFile>>::new();
        for file in paths {
            if cancellation.is_cancelled() {
                return Err(DuplicateScanError::Cancelled);
            }
            match hash_file_cancellable(&file.path, None, started, cancellation) {
                Ok(hash) => by_hash.entry(hash).or_default().push(file),
                Err(error @ DuplicateScanError::Cancelled) => return Err(error),
                Err(DuplicateScanError::Failed(error)) if error == "Scan exceeded 30 seconds." => {
                    return Err(DuplicateScanError::Failed(error));
                }
                Err(_) => hash_failures += 1,
            }
            full_hash_completed = full_hash_completed.saturating_add(1);
            if full_hash_completed % DUPLICATE_SCAN_PROGRESS_INTERVAL == 0
                || full_hash_completed == full_hash_total
            {
                on_progress(DuplicateScanProgress {
                    phase: DuplicateScanPhase::FullHashing,
                    completed: full_hash_completed,
                    total: Some(full_hash_total),
                    candidate_groups: None,
                });
            }
        }
        for (sha256, mut files) in by_hash.into_iter().filter(|(_, files)| files.len() > 1) {
            files.sort_by(|left, right| left.path.cmp(&right.path));
            let reclaimable_bytes = size.saturating_mul((files.len() - 1) as u64);
            groups.push(DuplicateGroup {
                files,
                reclaimable_bytes,
                sha256,
            });
        }
    }
    if cancellation.is_cancelled() {
        return Err(DuplicateScanError::Cancelled);
    }
    groups.sort_by(|left, right| right.reclaimable_bytes.cmp(&left.reclaimable_bytes));
    let total_groups = groups.len();
    groups.truncate(MAX_RESULTS);
    Ok(DuplicateReport {
        roots: roots.to_vec(),
        groups,
        total_groups,
        scanned_files,
        hash_failures,
        skipped_directories,
    })
}

fn walk_duplicate_roots_with_progress_and_cancel(
    roots: &[PathBuf],
    minimum_bytes: u64,
    started: Instant,
    mut visit: impl FnMut(DuplicateFile),
    on_entries_scanned: &dyn Fn(u64),
    cancellation: &CancellationToken,
) -> Result<usize, DuplicateScanError> {
    let mut stack = roots
        .iter()
        .enumerate()
        .map(|(index, root)| (index, root.clone()))
        .collect::<Vec<_>>();
    let mut visited = 0usize;
    let mut skipped_directories = 0usize;
    while let Some((root_index, directory)) = stack.pop() {
        if cancellation.is_cancelled() {
            return Err(DuplicateScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(DuplicateScanError::Failed(
                "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
            ));
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(_) => {
                skipped_directories = skipped_directories.saturating_add(1);
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_cancelled() {
                return Err(DuplicateScanError::Cancelled);
            }
            visited = visited.saturating_add(1);
            if visited % 256 == 0 {
                on_entries_scanned(visited as u64);
                if started.elapsed() > MAX_DURATION {
                    return Err(DuplicateScanError::Failed(
                        "Scan exceeded 30 seconds. Choose a smaller folder.".to_owned(),
                    ));
                }
            }
            if visited > MAX_VISITED {
                return Err(DuplicateScanError::Failed(
                    "Scan exceeded 200,000 entries. Choose smaller scan roots.".to_owned(),
                ));
            }
            let Ok(entry) = entry else { continue };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_dir() {
                if cfg!(target_os = "macos") && path.extension().is_some_and(|value| value == "app")
                {
                    continue;
                }
                stack.push((root_index, path));
            } else if metadata.is_file() && metadata.len() > 0 && metadata.len() >= minimum_bytes {
                visit(DuplicateFile {
                    root_index,
                    scan_root: roots[root_index].clone(),
                    path,
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                });
            }
        }
    }
    if visited > 0 {
        on_entries_scanned(visited as u64);
    }
    Ok(skipped_directories)
}

fn hash_file(path: &Path, limit: Option<u64>, started: Instant) -> Result<[u8; 32], String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut reader = file.take(limit.unwrap_or(u64::MAX));
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 65_536];
    loop {
        if started.elapsed() > MAX_DURATION {
            return Err("Scan exceeded 30 seconds.".to_owned());
        }
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finalize().into())
}

fn hash_file_cancellable(
    path: &Path,
    limit: Option<u64>,
    started: Instant,
    cancellation: &CancellationToken,
) -> Result<[u8; 32], DuplicateScanError> {
    let file = File::open(path).map_err(|error| DuplicateScanError::Failed(error.to_string()))?;
    let mut reader = file.take(limit.unwrap_or(u64::MAX));
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 65_536];
    loop {
        if cancellation.is_cancelled() {
            return Err(DuplicateScanError::Cancelled);
        }
        if started.elapsed() > MAX_DURATION {
            return Err(DuplicateScanError::Failed(
                "Scan exceeded 30 seconds.".to_owned(),
            ));
        }
        let count = reader
            .read(&mut buffer)
            .map_err(|error| DuplicateScanError::Failed(error.to_string()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(hasher.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::{
        move_empty_folder_with, scan_duplicates_folder, scan_empty_folder_tree, scan_folder,
        validate_large_file, verify_duplicate_pair,
    };
    use std::fs;

    #[test]
    fn reports_only_truly_empty_folders() {
        let root =
            std::env::temp_dir().join(format!("osxutility-empty-test-{}", std::process::id()));
        fs::create_dir_all(root.join("empty")).unwrap();
        fs::create_dir_all(root.join("hidden-entry")).unwrap();
        fs::write(root.join("hidden-entry/.keep"), b"").unwrap();
        fs::create_dir_all(root.join("parent/child")).unwrap();
        let report = scan_empty_folder_tree(&root).unwrap();
        assert_eq!(report.total_count, 2);
        assert!(report.folders.contains(&root.join("empty")));
        assert!(report.folders.contains(&root.join("parent/child")));
        assert!(!report.folders.contains(&root.join("hidden-entry")));
        assert!(!report.folders.contains(&root));
        assert_eq!(report.root, root);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn trash_plan_rechecks_empty_child_and_rejects_changed_paths() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-trash-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let mut selected = None;
        move_empty_folder_with(&root, &empty, |path| {
            selected = Some(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(selected.as_deref(), Some(empty.as_path()));
        assert!(move_empty_folder_with(&root, &root, |_| Ok(())).is_err());
        fs::write(empty.join("new-file"), b"content").unwrap();
        assert!(move_empty_folder_with(&root, &empty, |_| Ok(())).is_err());
        fs::remove_file(empty.join("new-file")).unwrap();
        #[cfg(unix)]
        {
            let shortcut = root.join("shortcut");
            std::os::unix::fs::symlink(&empty, &shortcut).unwrap();
            assert!(move_empty_folder_with(&root, &shortcut, |_| Ok(())).is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_large_files_but_skips_hidden_entries() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-largefiles-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("nested")).unwrap();
        fs::write(root.join("nested/big"), [1_u8; 32]).unwrap();
        fs::write(root.join("small"), [1_u8; 2]).unwrap();
        fs::write(root.join(".hidden"), [1_u8; 40]).unwrap();
        let report = scan_folder(&root, 8).unwrap();
        assert_eq!(report.matching_count, 1);
        assert_eq!(report.files[0].path, root.join("nested/big"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn large_file_action_rejects_stale_size_and_outside_path() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-largefile-action-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let path = root.join("large");
        fs::write(&path, [3_u8; 32]).unwrap();
        let report = scan_folder(&root, 8).unwrap();
        let file = &report.files[0];
        assert!(validate_large_file(&report.root, file).is_ok());
        assert!(validate_large_file(&root.join("elsewhere"), file).is_err());
        fs::write(&path, [5_u8; 64]).unwrap();
        assert!(validate_large_file(&report.root, file).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn confirms_duplicates_with_full_content_hash() {
        let root = std::env::temp_dir().join(format!(
            "osxutility-duplicates-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let first = vec![0_u8; 8192];
        let mut different = first.clone();
        different[8191] = 1;
        fs::write(root.join("first"), &first).unwrap();
        fs::write(root.join("second"), &first).unwrap();
        fs::write(root.join("different"), &different).unwrap();
        let report = scan_duplicates_folder(&root, 1).unwrap();
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].files.len(), 2);
        assert_eq!(report.groups[0].reclaimable_bytes, 8192);
        let group = &report.groups[0];
        let keeper = &group.files[0];
        let candidate = &group.files[1];
        let keeper_root = &report.roots[keeper.root_index];
        let candidate_root = &report.roots[candidate.root_index];
        assert!(verify_duplicate_pair(
            keeper_root,
            keeper,
            candidate_root,
            candidate,
            group.sha256
        )
        .is_ok());
        assert!(
            verify_duplicate_pair(keeper_root, keeper, keeper_root, keeper, group.sha256).is_err()
        );
        fs::write(&candidate.path, &different).unwrap();
        assert!(verify_duplicate_pair(
            keeper_root,
            keeper,
            candidate_root,
            candidate,
            group.sha256
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
