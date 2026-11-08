use app_core::cancellation::CancellationToken;
use app_core::kudu_duplicates::{
    validate_duplicate_delete, validate_duplicate_options, KuduDuplicateDeleteMode,
    KuduDuplicateDeleteResult, KuduDuplicateFile, KuduDuplicateGroup, KuduDuplicateProvider,
    KuduDuplicateScanOptions, KuduDuplicateScanProgress, KuduDuplicateScanResult,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_ENTRIES: usize = 500_000;
const MAX_HASH_CANDIDATES: usize = 100_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(120);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
struct DuplicateRecord {
    id: String,
    group_id: String,
    path: PathBuf,
    identity: super::downloads_review::FileIdentity,
    size: u64,
}

#[derive(Clone, Debug)]
struct DuplicateGroupRecord {
    id: String,
    full_hash: String,
    size: u64,
    ids: Vec<String>,
}

#[derive(Clone, Debug)]
struct DuplicateSession {
    id: String,
    root: PathBuf,
    root_identity: super::downloads_review::FileIdentity,
    local_exclusions: HashSet<String>,
    groups: HashMap<String, DuplicateGroupRecord>,
    files: HashMap<String, DuplicateRecord>,
}

#[derive(Default)]
struct State {
    busy: bool,
    session: Option<DuplicateSession>,
}

struct BusyGuard<'a>(&'a Mutex<State>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.busy = false;
        }
    }
}

#[derive(Clone)]
struct WalkFile {
    path: PathBuf,
    identity: super::downloads_review::FileIdentity,
}

struct ScanContext<'a> {
    root_volume: u32,
    options: &'a KuduDuplicateScanOptions,
    global_exclusions: &'a [String],
    local_exclusions: &'a HashSet<String>,
    cancellation: &'a CancellationToken,
    progress: &'a dyn Fn(KuduDuplicateScanProgress),
    started: Instant,
    last_report: Instant,
    visited: usize,
    files_scanned: usize,
    seen_files: HashSet<(u32, u64)>,
    linked_paths: HashSet<PathBuf>,
    candidates: Vec<WalkFile>,
}

impl ScanContext<'_> {
    fn walk(&mut self, directory: &Path, depth: usize) -> Result<(), String> {
        self.checkpoint(directory)?;
        if depth > self.options.max_depth {
            return Ok(());
        }
        let Ok(entries) = std::fs::read_dir(directory) else {
            return Ok(());
        };
        for item in entries {
            self.checkpoint(directory)?;
            let Ok(item) = item else {
                continue;
            };
            self.visited = self.visited.saturating_add(1);
            let path = item.path();
            let name = item.file_name().to_string_lossy().into_owned();
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if super::downloads_review::is_reparse_point(&metadata)
                || super::downloads_review::is_excluded_path(&path, self.global_exclusions)
            {
                continue;
            }
            if metadata.is_dir() {
                if self.local_exclusions.contains(&name.to_lowercase()) {
                    continue;
                }
                self.walk(&path, depth + 1)?;
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            let size = metadata.len();
            if size < self.options.min_file_size
                || self
                    .options
                    .max_file_size
                    .is_some_and(|maximum| size > maximum)
            {
                continue;
            }
            if !self.options.extension_filter.is_empty() {
                let extension = extension_label(&path);
                if !self
                    .options
                    .extension_filter
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(&extension))
                {
                    continue;
                }
            }
            let Ok(identity) = super::downloads_review::FileIdentity::from_path(&path, false)
            else {
                continue;
            };
            if identity.volume != self.root_volume || identity.size != size {
                continue;
            }
            if identity.index != 0 && !self.seen_files.insert((identity.volume, identity.index)) {
                continue;
            }
            if identity.links > 1 {
                self.linked_paths.insert(path.clone());
            }
            self.files_scanned = self.files_scanned.saturating_add(1);
            self.report("walking", &path.to_string_lossy(), 0, 0, None, None);
            self.candidates.push(WalkFile { path, identity });
            if self.candidates.len() > MAX_HASH_CANDIDATES {
                return Err(
                    "重复文件候选超过 100,000 项安全上限；请提高最小文件大小或缩小目录。"
                        .to_owned(),
                );
            }
        }
        Ok(())
    }

    fn checkpoint(&mut self, path: &Path) -> Result<(), String> {
        if self.cancellation.is_cancelled() {
            return Err("重复文件扫描已取消。".to_owned());
        }
        if self.visited >= MAX_ENTRIES || self.started.elapsed() >= MAX_SCAN_DURATION {
            return Err("重复文件扫描达到 500,000 个目录项或 120 秒安全上限。".to_owned());
        }
        if self.last_report.elapsed() >= PROGRESS_INTERVAL {
            self.last_report = Instant::now();
            (self.progress)(KuduDuplicateScanProgress {
                phase: "walking".to_owned(),
                current_path: path.to_string_lossy().into_owned(),
                files_scanned: self.files_scanned,
                duplicates_found: 0,
                reclaimable_bytes: 0,
                progress_percent: 0,
                files_to_hash: None,
                files_hashed: None,
            });
        }
        Ok(())
    }

    fn report(
        &mut self,
        phase: &str,
        current_path: &str,
        duplicates_found: usize,
        reclaimable_bytes: u64,
        files_to_hash: Option<usize>,
        files_hashed: Option<usize>,
    ) {
        if self.last_report.elapsed() >= PROGRESS_INTERVAL {
            self.last_report = Instant::now();
            let progress_percent = match (phase, files_to_hash, files_hashed) {
                ("partial-hash", Some(total), Some(done)) if total > 0 => {
                    ((done.min(total) * 50) / total) as u8
                }
                ("full-hash", Some(total), Some(done)) if total > 0 => {
                    50 + ((done.min(total) * 50) / total) as u8
                }
                _ => 0,
            };
            (self.progress)(KuduDuplicateScanProgress {
                phase: phase.to_owned(),
                current_path: current_path.to_owned(),
                files_scanned: self.files_scanned,
                duplicates_found,
                reclaimable_bytes,
                progress_percent,
                files_to_hash,
                files_hashed,
            });
        }
    }
}

#[derive(Default)]
pub struct WindowsKuduDuplicateFinder {
    state: Mutex<State>,
}

impl WindowsKuduDuplicateFinder {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "重复文件扫描状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("重复文件操作正忙，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl KuduDuplicateProvider for WindowsKuduDuplicateFinder {
    fn scan(
        &self,
        directory: &str,
        options: &KuduDuplicateScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduDuplicateScanProgress),
    ) -> Result<KuduDuplicateScanResult, String> {
        let _busy = self.begin(true)?;
        validate_duplicate_options(options)?;
        let requested = PathBuf::from(directory);
        if !requested.is_absolute() {
            return Err("请选择绝对路径目录。".to_owned());
        }
        let root = std::fs::canonicalize(&requested)
            .map_err(|error| format!("解析重复文件扫描目录失败：{error}"))?;
        super::portable_migration::ensure_no_reparse_ancestors(&root)?;
        let metadata = std::fs::symlink_metadata(&root)
            .map_err(|error| format!("读取重复文件扫描目录失败：{error}"))?;
        if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("扫描路径不是普通目录。".to_owned());
        }
        let root_identity = super::downloads_review::FileIdentity::from_path(&root, false)?;
        let global_exclusions = super::downloads_review::load_kudu_exclusions()?;
        if super::downloads_review::is_excluded_path(&root, &global_exclusions) {
            return Err("所选目录在 Kudu 设置中排除。".to_owned());
        }
        let local_exclusions = options
            .exclude_patterns
            .iter()
            .map(|pattern| pattern.trim().to_lowercase())
            .collect::<HashSet<_>>();
        let scan_id = OperationId::new().to_string();
        let started = Instant::now();
        let mut context = ScanContext {
            root_volume: root_identity.volume,
            options,
            global_exclusions: &global_exclusions,
            local_exclusions: &local_exclusions,
            cancellation,
            progress,
            started,
            last_report: Instant::now(),
            visited: 0,
            files_scanned: 0,
            seen_files: HashSet::new(),
            linked_paths: HashSet::new(),
            candidates: Vec::new(),
        };
        if let Err(error) = context.walk(&root, 0) {
            if cancellation.is_cancelled() {
                return Ok(cancelled_scan(
                    &scan_id,
                    context.files_scanned,
                    started.elapsed(),
                ));
            }
            return Err(error);
        }
        if cancellation.is_cancelled() {
            return Ok(cancelled_scan(
                &scan_id,
                context.files_scanned,
                started.elapsed(),
            ));
        }
        if !root_unchanged(&root, &root_identity) {
            return Err("扫描目录在扫描期间发生变化，请重新扫描。".to_owned());
        }
        let files_scanned = context.files_scanned;
        let mut by_size = HashMap::<u64, Vec<WalkFile>>::new();
        for candidate in std::mem::take(&mut context.candidates) {
            by_size
                .entry(candidate.identity.size)
                .or_default()
                .push(candidate);
        }
        by_size.retain(|_, files| files.len() >= 2);
        context.report("grouping", "", 0, 0, None, None);
        let total_to_hash = by_size.values().map(Vec::len).sum::<usize>();
        let mut partial_groups = HashMap::<(u64, String), Vec<WalkFile>>::new();
        let mut hashed = 0usize;
        for (size, files) in by_size {
            for file in files {
                if cancellation.is_cancelled() {
                    return Ok(cancelled_scan(&scan_id, files_scanned, started.elapsed()));
                }
                if started.elapsed() >= MAX_SCAN_DURATION {
                    return Err("重复文件扫描超过 120 秒安全上限。".to_owned());
                }
                if !file_is_unchanged(&file) {
                    continue;
                }
                let Ok(hash) = partial_hash(&file.path) else {
                    continue;
                };
                hashed = hashed.saturating_add(1);
                context.report(
                    "partial-hash",
                    &file.path.to_string_lossy(),
                    0,
                    0,
                    Some(total_to_hash),
                    Some(hashed),
                );
                partial_groups.entry((size, hash)).or_default().push(file);
            }
        }
        partial_groups.retain(|_, files| files.len() >= 2);
        let total_full_hash = partial_groups.values().map(Vec::len).sum::<usize>();
        let mut full_groups = HashMap::<(u64, String), Vec<WalkFile>>::new();
        let mut full_hashed = 0usize;
        for ((size, _), files) in partial_groups {
            let mut by_hash = HashMap::<String, Vec<WalkFile>>::new();
            for file in files {
                if cancellation.is_cancelled() {
                    return Ok(cancelled_scan(&scan_id, files_scanned, started.elapsed()));
                }
                if started.elapsed() >= MAX_SCAN_DURATION {
                    return Err("重复文件扫描超过 120 秒安全上限。".to_owned());
                }
                if !file_is_unchanged(&file) {
                    continue;
                }
                let Ok(Some(hash)) =
                    super::sha256::sha256_file_cancellable(&file.path, Some(cancellation))
                else {
                    if cancellation.is_cancelled() {
                        return Ok(cancelled_scan(&scan_id, files_scanned, started.elapsed()));
                    }
                    continue;
                };
                if !file_is_unchanged(&file) {
                    continue;
                }
                full_hashed = full_hashed.saturating_add(1);
                context.report(
                    "full-hash",
                    &file.path.to_string_lossy(),
                    0,
                    0,
                    Some(total_full_hash),
                    Some(full_hashed),
                );
                by_hash.entry(hash).or_default().push(file);
            }
            for (hash, files) in by_hash {
                if files.len() >= 2 {
                    full_groups.insert((size, hash), files);
                }
            }
        }
        if cancellation.is_cancelled() {
            return Ok(cancelled_scan(&scan_id, files_scanned, started.elapsed()));
        }
        if !root_unchanged(&root, &root_identity) {
            return Err("扫描目录在哈希期间发生变化，请重新扫描。".to_owned());
        }
        let mut groups = Vec::new();
        let mut records = HashMap::new();
        for ((size, full_hash), mut members) in full_groups.drain() {
            members.sort_by(|left, right| {
                let left_linked = context.linked_paths.contains(&left.path);
                let right_linked = context.linked_paths.contains(&right.path);
                right_linked
                    .cmp(&left_linked)
                    .then_with(|| {
                        left.path
                            .as_os_str()
                            .len()
                            .cmp(&right.path.as_os_str().len())
                    })
                    .then_with(|| left.path.cmp(&right.path))
            });
            let group_id = format!("{}-g{:x}", scan_id, groups.len());
            let group_records = members
                .into_iter()
                .map(|walk_file| {
                    let id = format!("{}-f{:x}", scan_id, records.len());
                    let linked = context.linked_paths.contains(&walk_file.path);
                    let modified_unix_ms = filetime_to_unix_ms(walk_file.identity.modified);
                    let entry = KuduDuplicateFile {
                        id: id.clone(),
                        path: walk_file.path.to_string_lossy().into_owned(),
                        size: walk_file.identity.size,
                        modified_unix_ms,
                        hard_linked: linked,
                    };
                    records.insert(
                        id.clone(),
                        DuplicateRecord {
                            id: id.clone(),
                            group_id: group_id.clone(),
                            path: walk_file.path,
                            identity: walk_file.identity,
                            size,
                        },
                    );
                    (entry, id, linked)
                })
                .collect::<Vec<_>>();
            let reclaimable_copies = group_records
                .iter()
                .skip(1)
                .filter(|(_, _, linked)| !linked)
                .count() as u64;
            let files = group_records
                .iter()
                .map(|(entry, _, _)| entry.clone())
                .collect();
            groups.push(KuduDuplicateGroup {
                id: group_id,
                short_hash: full_hash.chars().take(16).collect(),
                full_hash,
                file_size: size,
                files,
                reclaimable_bytes: size.saturating_mul(reclaimable_copies),
            });
        }
        groups.sort_by(|left, right| {
            right
                .reclaimable_bytes
                .cmp(&left.reclaimable_bytes)
                .then_with(|| left.files[0].path.len().cmp(&right.files[0].path.len()))
        });
        let groups = groups;
        let group_records = groups
            .iter()
            .map(|group| DuplicateGroupRecord {
                id: group.id.clone(),
                full_hash: group.full_hash.clone(),
                size: group.file_size,
                ids: group.files.iter().map(|file| file.id.clone()).collect(),
            })
            .map(|group| (group.id.clone(), group))
            .collect::<HashMap<_, _>>();
        let total_duplicates = groups.iter().map(|group| group.files.len() - 1).sum();
        let total_reclaimable_bytes = groups.iter().fold(0u64, |sum, group| {
            sum.saturating_add(group.reclaimable_bytes)
        });
        let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let result = KuduDuplicateScanResult {
            scan_id: scan_id.clone(),
            groups,
            total_duplicates,
            total_reclaimable_bytes,
            total_files_scanned: files_scanned,
            duration_ms,
            cancelled: false,
        };
        if let Ok(mut state) = self.state.lock() {
            state.session = Some(DuplicateSession {
                id: scan_id,
                root,
                root_identity,
                local_exclusions,
                groups: group_records,
                files: records,
            });
        }
        (progress)(KuduDuplicateScanProgress {
            phase: "complete".to_owned(),
            current_path: String::new(),
            files_scanned,
            duplicates_found: total_duplicates,
            reclaimable_bytes: total_reclaimable_bytes,
            progress_percent: 100,
            files_to_hash: None,
            files_hashed: None,
        });
        Ok(result)
    }

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: KuduDuplicateDeleteMode,
        confirmation: &str,
    ) -> Result<KuduDuplicateDeleteResult, String> {
        validate_duplicate_delete(scan_id, ids, mode, confirmation)?;
        let _busy = self.begin(false)?;
        let snapshot = self
            .state
            .lock()
            .map_err(|_| "重复文件扫描状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "重复文件扫描会话已过期，请重新扫描。".to_owned())?;
        if snapshot.id != scan_id {
            return Err("重复文件扫描会话已过期，请重新扫描。".to_owned());
        }
        let mut result = KuduDuplicateDeleteResult::default();
        let mut requested_by_group = HashMap::<String, Vec<String>>::new();
        for id in ids {
            match snapshot.files.get(id) {
                Some(record) => requested_by_group
                    .entry(record.group_id.clone())
                    .or_default()
                    .push(id.clone()),
                None => result
                    .failed
                    .push((id.clone(), "候选不属于当前扫描会话。".to_owned())),
            }
        }
        for (group_id, mut requested) in requested_by_group {
            let Some(group) = snapshot.groups.get(&group_id) else {
                for id in requested {
                    result
                        .failed
                        .push((id, "重复组已失效，请重新扫描。".to_owned()));
                }
                continue;
            };
            requested.sort();
            requested.dedup();
            if group.ids.iter().all(|id| requested.contains(id)) {
                let retained = group.ids.first().cloned();
                if let Some(retained) = retained {
                    requested.retain(|id| id != &retained);
                    result.failed.push((
                        retained,
                        "保留此副本，以确保至少留下一份完整文件。".to_owned(),
                    ));
                }
            }
            for id in requested {
                let Some(target) = snapshot.files.get(&id) else {
                    continue;
                };
                let reason = reason_to_keep(&snapshot, group, target);
                if let Some(reason) = reason {
                    result.failed.push((id, reason));
                    continue;
                }
                let operation = match mode {
                    KuduDuplicateDeleteMode::Permanent => std::fs::remove_file(&target.path)
                        .map_err(|error| format!("永久删除文件失败：{error}")),
                    KuduDuplicateDeleteMode::Recycle => delete_to_recycle_bin(target, &snapshot),
                };
                match operation {
                    Ok(()) => {
                        result.bytes_recovered = result.bytes_recovered.saturating_add(target.size);
                        result.deleted_ids.push(id.clone());
                        if let Ok(mut state) = self.state.lock() {
                            if let Some(active) = state.session.as_mut() {
                                if active.id == scan_id {
                                    active.files.remove(&id);
                                    if let Some(active_group) = active.groups.get_mut(&group_id) {
                                        active_group.ids.retain(|candidate| candidate != &id);
                                        if active_group.ids.len() < 2 {
                                            let ids = active_group.ids.clone();
                                            active.groups.remove(&group_id);
                                            for candidate in ids {
                                                active.files.remove(&candidate);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(error) => result.failed.push((id, error)),
                }
            }
        }
        Ok(result)
    }

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String> {
        let snapshot = self
            .state
            .lock()
            .map_err(|_| "重复文件扫描状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "重复文件扫描会话已过期，请重新扫描。".to_owned())?;
        if snapshot.id != scan_id {
            return Err("重复文件扫描会话已过期，请重新扫描。".to_owned());
        }
        let record = snapshot
            .files
            .get(id)
            .ok_or_else(|| "所选文件已不在当前扫描结果中。".to_owned())?;
        if !root_unchanged(&snapshot.root, &snapshot.root_identity)
            || !file_is_unchanged_record(record)
        {
            return Err("文件已发生变化，请重新扫描。".to_owned());
        }
        super::downloads_review::open_download_location(&record.path)
    }
}

fn cancelled_scan(
    scan_id: &str,
    files_scanned: usize,
    started: Duration,
) -> KuduDuplicateScanResult {
    KuduDuplicateScanResult {
        scan_id: scan_id.to_owned(),
        groups: Vec::new(),
        total_duplicates: 0,
        total_reclaimable_bytes: 0,
        total_files_scanned: files_scanned,
        duration_ms: started.as_millis().min(u64::MAX as u128) as u64,
        cancelled: true,
    }
}

fn extension_label(path: &Path) -> String {
    path.extension()
        .map(|value| format!(".{}", value.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

fn filetime_to_unix_ms(filetime: u64) -> u64 {
    filetime
        .saturating_sub(116_444_736_000_000_000)
        .saturating_div(10_000)
}

fn partial_hash(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut head = Vec::with_capacity(4096);
    file.take(4096)
        .read_to_end(&mut head)
        .map_err(|error| error.to_string())?;
    super::sha256::sha256_bytes(&head).map_err(|error| error.to_string())
}

fn file_is_unchanged(file: &WalkFile) -> bool {
    super::downloads_review::FileIdentity::from_path(&file.path, false)
        .map(|identity| identity == file.identity)
        .unwrap_or(false)
        && std::fs::symlink_metadata(&file.path)
            .map(|metadata| {
                metadata.is_file() && !super::downloads_review::is_reparse_point(&metadata)
            })
            .unwrap_or(false)
}

fn file_is_unchanged_record(file: &DuplicateRecord) -> bool {
    super::downloads_review::FileIdentity::from_path(&file.path, false)
        .map(|identity| identity == file.identity)
        .unwrap_or(false)
        && std::fs::symlink_metadata(&file.path)
            .map(|metadata| {
                metadata.is_file() && !super::downloads_review::is_reparse_point(&metadata)
            })
            .unwrap_or(false)
}

fn root_unchanged(root: &Path, expected: &super::downloads_review::FileIdentity) -> bool {
    std::fs::canonicalize(root)
        .map(|path| path == root)
        .unwrap_or(false)
        && super::downloads_review::FileIdentity::from_path(root, false)
            .map(|current| {
                current.volume == expected.volume
                    && current.index == expected.index
                    && current.created == expected.created
            })
            .unwrap_or(false)
}

fn path_within(path: &Path, root: &Path) -> bool {
    let candidate = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let root = root
        .to_string_lossy()
        .replace('/', "\\")
        .to_lowercase()
        .trim_end_matches('\\')
        .to_owned();
    candidate == root || candidate.starts_with(&format!("{root}\\"))
}

fn path_has_local_exclusion(path: &Path, root: &Path, exclusions: &HashSet<String>) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    relative.components().any(|component| {
        exclusions.contains(&component.as_os_str().to_string_lossy().to_lowercase())
    })
}

fn full_hash_matches(path: &Path, expected: &str) -> bool {
    matches!(
        super::sha256::sha256_file_cancellable(path, None),
        Ok(Some(hash)) if hash == expected
    )
}

fn reason_to_keep(
    session: &DuplicateSession,
    group: &DuplicateGroupRecord,
    target: &DuplicateRecord,
) -> Option<String> {
    let current_exclusions = match super::downloads_review::load_kudu_exclusions() {
        Ok(exclusions) => exclusions,
        Err(error) => return Some(format!("无法复核 Kudu 排除项：{error}")),
    };
    if !root_unchanged(&session.root, &session.root_identity)
        || !path_within(&target.path, &session.root)
        || !file_is_unchanged_record(target)
        || super::portable_migration::ensure_no_reparse_ancestors(&target.path).is_err()
        || path_has_local_exclusion(&target.path, &session.root, &session.local_exclusions)
        || super::downloads_review::is_excluded_path(&target.path, &current_exclusions)
    {
        return Some("文件、扫描范围或排除规则已变化，请重新扫描。".to_owned());
    }
    if target.identity.links > 1 {
        return Some("此文件存在其他硬链接，删除不会释放空间。".to_owned());
    }
    if target.size != group.size || !full_hash_matches(&target.path, &group.full_hash) {
        return Some("文件内容自扫描后已变化，请重新扫描。".to_owned());
    }
    let target_identity =
        match super::downloads_review::FileIdentity::from_path(&target.path, false) {
            Ok(identity) => identity,
            Err(error) => return Some(format!("无法复核待删除文件身份：{error}")),
        };
    let mut has_survivor = false;
    for id in &group.ids {
        if id == &target.id {
            continue;
        }
        let Some(candidate) = session.files.get(id) else {
            continue;
        };
        let candidate_exclusions = match super::downloads_review::load_kudu_exclusions() {
            Ok(exclusions) => exclusions,
            Err(_) => continue,
        };
        if super::downloads_review::is_excluded_path(&candidate.path, &candidate_exclusions)
            || path_has_local_exclusion(&candidate.path, &session.root, &session.local_exclusions)
            || !path_within(&candidate.path, &session.root)
            || super::portable_migration::ensure_no_reparse_ancestors(&candidate.path).is_err()
        {
            continue;
        }
        let Ok(before) = super::downloads_review::FileIdentity::from_path(&candidate.path, false)
        else {
            continue;
        };
        if before != candidate.identity
            || (target_identity.index != 0
                && before.volume == target_identity.volume
                && before.index == target_identity.index)
            || !full_hash_matches(&candidate.path, &group.full_hash)
        {
            continue;
        }
        if super::downloads_review::FileIdentity::from_path(&candidate.path, false)
            .map(|after| after == before && after == candidate.identity)
            .unwrap_or(false)
        {
            let exclusions_after_hash = match super::downloads_review::load_kudu_exclusions() {
                Ok(exclusions) => exclusions,
                Err(_) => continue,
            };
            if super::downloads_review::is_excluded_path(&candidate.path, &exclusions_after_hash) {
                continue;
            }
            has_survivor = true;
            break;
        }
    }
    if !has_survivor {
        return Some("没有找到另一个未变化的完整副本；已保留此文件。".to_owned());
    }
    if !full_hash_matches(&target.path, &group.full_hash) || !file_is_unchanged_record(target) {
        return Some("待删除文件在复核期间发生变化；已保留此文件。".to_owned());
    }
    let final_exclusions = match super::downloads_review::load_kudu_exclusions() {
        Ok(exclusions) => exclusions,
        Err(error) => return Some(format!("无法复核 Kudu 排除项：{error}")),
    };
    if super::downloads_review::is_excluded_path(&target.path, &final_exclusions)
        || super::portable_migration::ensure_no_reparse_ancestors(&target.path).is_err()
        || !file_is_unchanged_record(target)
    {
        return Some("文件在复核期间发生变化或被排除；已保留此文件。".to_owned());
    }
    None
}

fn delete_to_recycle_bin(
    target: &DuplicateRecord,
    session: &DuplicateSession,
) -> Result<(), String> {
    let parent = target
        .path
        .parent()
        .ok_or_else(|| "重复文件没有有效的父目录。".to_owned())?;
    let staged = parent.join(format!(".AntiDefender-Duplicate-{}", OperationId::new()));
    std::fs::rename(&target.path, &staged).map_err(|error| format!("暂存文件失败：{error}"))?;
    let unchanged = root_unchanged(&session.root, &session.root_identity)
        && std::fs::canonicalize(&staged)
            .map(|canonical| canonical == staged)
            .unwrap_or(false)
        && super::portable_migration::ensure_no_reparse_ancestors(&staged).is_ok()
        && super::downloads_review::FileIdentity::from_path(&staged, false)
            .map(|identity| target.identity.matches_after_move(&identity))
            .unwrap_or(false)
        && std::fs::symlink_metadata(&staged)
            .map(|metadata| {
                metadata.is_file() && !super::downloads_review::is_reparse_point(&metadata)
            })
            .unwrap_or(false);
    if !unchanged {
        return restore_staged(&staged, &target.path, "暂存后文件身份发生变化。");
    }
    match move_to_recycle_bin(&staged) {
        Ok(()) => Ok(()),
        Err(error) => restore_staged(&staged, &target.path, &error),
    }
}

fn restore_staged(staged: &Path, original: &Path, reason: &str) -> Result<(), String> {
    if !staged.exists() {
        return Err(format!("{reason} 暂存文件已不存在，请检查回收站和原路径。"));
    }
    if original.exists() {
        return Err(format!(
            "{reason} 无法覆盖已出现的原路径；请检查：{}",
            staged.display()
        ));
    }
    std::fs::rename(staged, original).map_err(|error| {
        format!(
            "{reason} 自动恢复失败（{error}）；请检查：{}",
            staged.display()
        )
    })?;
    Err(format!("{reason} 已恢复原文件。"))
}

fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let mut from = path.as_os_str().encode_wide().collect::<Vec<_>>();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR::from_raw(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };
    let status = unsafe { SHFileOperationW(&mut operation) };
    if status == 0 && !operation.fAnyOperationsAborted.as_bool() && !path.exists() {
        Ok(())
    } else {
        Err(format!(
            "移入 Windows 回收站失败（ShellFileOperation={status}）。"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::WindowsKuduDuplicateFinder;
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_duplicates::{
        KuduDuplicateDeleteMode, KuduDuplicateProvider, KuduDuplicateScanOptions,
        KUDU_DUPLICATE_PERMANENT_CONFIRMATION,
    };
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock before epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("antidefender-kudu-duplicates-{nonce}"));
            fs::create_dir_all(&path).expect("create isolated test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn options() -> KuduDuplicateScanOptions {
        KuduDuplicateScanOptions {
            min_file_size: 1,
            max_file_size: None,
            exclude_patterns: vec!["skip".to_owned()],
            extension_filter: Vec::new(),
            max_depth: 10,
        }
    }

    #[test]
    fn scan_groups_content_and_respects_local_exclusions() {
        let directory = TestDirectory::new();
        fs::write(directory.0.join("a.bin"), b"same-content").expect("write a");
        fs::write(directory.0.join("b.bin"), b"same-content").expect("write b");
        fs::write(directory.0.join("different.bin"), b"other-content").expect("write different");
        fs::create_dir(directory.0.join("skip")).expect("create excluded directory");
        fs::write(directory.0.join("skip").join("c.bin"), b"same-content").expect("write excluded");

        let provider = WindowsKuduDuplicateFinder::default();
        let result = provider
            .scan(
                directory.0.to_str().expect("unicode path"),
                &options(),
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan duplicate candidates");
        assert_eq!(result.total_files_scanned, 3);
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].files.len(), 2);
        assert_eq!(result.total_duplicates, 1);
        assert_eq!(result.total_reclaimable_bytes, b"same-content".len() as u64);
        assert!(result.groups[0].files.iter().all(|file| !file.hard_linked));
    }

    #[test]
    fn hard_links_are_reported_but_not_counted_as_reclaimable_copies() {
        let directory = TestDirectory::new();
        let linked = directory.0.join("linked.bin");
        fs::write(&linked, b"same-content").expect("write hard link source");
        fs::hard_link(&linked, directory.0.join("linked-alias.bin")).expect("create hard link");
        fs::write(directory.0.join("copy.bin"), b"same-content").expect("write copy");

        let result = WindowsKuduDuplicateFinder::default()
            .scan(
                directory.0.to_str().expect("unicode path"),
                &options(),
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan hard link group");
        assert_eq!(result.groups.len(), 1);
        assert_eq!(result.groups[0].files.len(), 2);
        assert!(result.groups[0].files[0].hard_linked);
        assert_eq!(result.total_reclaimable_bytes, b"same-content".len() as u64);
    }

    #[test]
    fn requesting_every_copy_preserves_one_and_removes_only_the_other() {
        let directory = TestDirectory::new();
        let first = directory.0.join("a.bin");
        let second = directory.0.join("b.bin");
        fs::write(&first, b"same-content").expect("write a");
        fs::write(&second, b"same-content").expect("write b");

        let provider = WindowsKuduDuplicateFinder::default();
        let scan = provider
            .scan(
                directory.0.to_str().expect("unicode path"),
                &options(),
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan before delete");
        let all_ids = scan.groups[0]
            .files
            .iter()
            .map(|file| file.id.clone())
            .collect::<Vec<_>>();
        let result = provider
            .delete_selected(
                &scan.scan_id,
                &all_ids,
                KuduDuplicateDeleteMode::Permanent,
                KUDU_DUPLICATE_PERMANENT_CONFIRMATION,
            )
            .expect("protected delete");
        assert_eq!(result.deleted_ids.len(), 1);
        assert!(!result.failed.is_empty());
        assert_eq!(
            usize::from(first.exists()) + usize::from(second.exists()),
            1
        );
    }
}
