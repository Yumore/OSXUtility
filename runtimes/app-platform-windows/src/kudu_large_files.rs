use app_core::cancellation::CancellationToken;
use app_core::kudu_large_files::{
    validate_large_file_delete, KuduLargeFileDeleteResult, KuduLargeFileEntry,
    KuduLargeFileProgress, KuduLargeFileProvider, KuduLargeFileScanResult, LargeFileDeleteMode,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

const MAX_DEPTH: usize = 50;
const MAX_ENTRIES: usize = 250_000;
const MAX_RESULTS: usize = 500;
const MAX_SCAN_DURATION: std::time::Duration = std::time::Duration::from_secs(60);
const MINIMUM_SIZE: u64 = 1024 * 1024;
const MAXIMUM_SIZE: u64 = 10 * 1024 * 1024 * 1024 * 1024;

#[derive(Clone, Debug)]
struct LargeFileRecord {
    path: PathBuf,
    identity: super::downloads_review::FileIdentity,
}

#[derive(Clone, Debug)]
struct LargeFileSession {
    id: String,
    root: PathBuf,
    root_identity: super::downloads_review::FileIdentity,
    files: HashMap<String, LargeFileRecord>,
}

#[derive(Default)]
struct State {
    busy: bool,
    session: Option<LargeFileSession>,
}

struct BusyGuard<'a>(&'a Mutex<State>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.busy = false;
        }
    }
}

struct ScanContext<'a> {
    root_volume: u32,
    min_size: u64,
    max_depth: usize,
    local_exclusions: HashSet<String>,
    global_exclusions: Vec<String>,
    cancellation: &'a CancellationToken,
    scan_id: &'a str,
    entries: Vec<(KuduLargeFileEntry, LargeFileRecord)>,
    scanned: usize,
    visited: usize,
    last_progress: Instant,
    started: Instant,
    progress: &'a dyn Fn(KuduLargeFileProgress),
}

impl ScanContext<'_> {
    fn visit(&mut self, directory: &Path, depth: usize) -> Result<(), String> {
        if self.cancellation.is_cancelled() {
            return Ok(());
        }
        if depth > self.max_depth {
            return Ok(());
        }
        if self.started.elapsed() >= MAX_SCAN_DURATION {
            return Err("大文件扫描超过 60 秒安全上限；请缩小扫描目录或降低深度。".to_owned());
        }
        let read = match std::fs::read_dir(directory) {
            Ok(read) => read,
            Err(_) => return Ok(()),
        };
        for item in read {
            if self.cancellation.is_cancelled() {
                return Ok(());
            }
            if self.visited >= MAX_ENTRIES || self.started.elapsed() >= MAX_SCAN_DURATION {
                return Err("大文件扫描达到安全上限；请缩小扫描目录或降低深度。".to_owned());
            }
            self.visited += 1;
            let item = match item {
                Ok(item) => item,
                Err(_) => continue,
            };
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => continue,
            };
            if !metadata.is_dir() && !metadata.is_file() {
                continue;
            }
            if super::downloads_review::is_reparse_point(&metadata)
                || super::downloads_review::is_excluded_path(&path, &self.global_exclusions)
            {
                continue;
            }
            if metadata.is_dir() {
                if self.local_exclusions.contains(&name.to_lowercase()) {
                    continue;
                }
                self.visit(&path, depth + 1)?;
                continue;
            }
            if metadata.len() < self.min_size {
                self.scanned += 1;
                self.report_progress(&path);
                continue;
            }
            let identity = match super::downloads_review::FileIdentity::from_path(&path, false) {
                Ok(identity)
                    if identity.volume == self.root_volume && identity.size >= self.min_size =>
                {
                    identity
                }
                _ => {
                    if metadata.is_file() {
                        self.scanned += 1;
                        self.report_progress(&path);
                    }
                    continue;
                }
            };
            self.scanned += 1;
            self.report_progress(&path);
            let id = format!("{}-{:x}", self.scan_id, self.visited);
            let modified_unix_ms = metadata
                .modified()
                .ok()
                .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
                .unwrap_or_default();
            let extension = path
                .extension()
                .map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()))
                .unwrap_or_default();
            self.entries.push((
                KuduLargeFileEntry {
                    id,
                    name,
                    path: path.to_string_lossy().into_owned(),
                    size: identity.size,
                    modified_unix_ms,
                    extension,
                },
                LargeFileRecord { path, identity },
            ));
        }
        Ok(())
    }

    fn report_progress(&mut self, path: &Path) {
        if self.last_progress.elapsed() >= std::time::Duration::from_millis(500) {
            self.last_progress = Instant::now();
            (self.progress)(KuduLargeFileProgress {
                current_path: path.to_string_lossy().into_owned(),
                files_scanned: self.scanned,
                large_files_found: self.entries.len(),
            });
        }
    }
}

#[derive(Default)]
pub struct WindowsKuduLargeFileFinder {
    state: Mutex<State>,
}

impl WindowsKuduLargeFileFinder {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "大文件扫描状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("大文件操作正忙，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl KuduLargeFileProvider for WindowsKuduLargeFileFinder {
    fn scan(
        &self,
        directory: &str,
        min_size_bytes: u64,
        max_depth: usize,
        exclude_patterns: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduLargeFileProgress),
    ) -> Result<KuduLargeFileScanResult, String> {
        let _busy = self.begin(true)?;
        if !(MINIMUM_SIZE..=MAXIMUM_SIZE).contains(&min_size_bytes) {
            return Err("最小文件大小须在 1 MiB 到 10 TiB 之间。".to_owned());
        }
        if !(1..=MAX_DEPTH).contains(&max_depth) {
            return Err(format!("扫描深度必须在 1 到 {MAX_DEPTH} 之间。"));
        }
        let requested = PathBuf::from(directory);
        if !requested.is_absolute() {
            return Err("请选择绝对路径目录。".to_owned());
        }
        let root = std::fs::canonicalize(&requested)
            .map_err(|error| format!("解析扫描目录失败：{error}"))?;
        super::portable_migration::ensure_no_reparse_ancestors(&root)?;
        let metadata = std::fs::symlink_metadata(&root)
            .map_err(|error| format!("读取扫描目录失败：{error}"))?;
        if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("扫描路径不是普通目录。".to_owned());
        }
        let root_identity = super::downloads_review::FileIdentity::from_path(&root, false)?;
        let global_exclusions = super::downloads_review::load_kudu_exclusions()?;
        if super::downloads_review::is_excluded_path(&root, &global_exclusions) {
            return Err("所选目录在 Kudu 设置中排除。".to_owned());
        }
        let local_exclusions = exclude_patterns
            .iter()
            .map(|pattern| pattern.trim().to_lowercase())
            .filter(|pattern| !pattern.is_empty())
            .collect::<HashSet<_>>();
        let scan_id = OperationId::new().to_string();
        let started = Instant::now();
        let mut context = ScanContext {
            root_volume: root_identity.volume,
            min_size: min_size_bytes,
            max_depth,
            local_exclusions,
            global_exclusions,
            cancellation,
            scan_id: &scan_id,
            entries: Vec::new(),
            scanned: 0,
            visited: 0,
            last_progress: Instant::now(),
            started,
            progress,
        };
        (context.progress)(KuduLargeFileProgress {
            current_path: root.to_string_lossy().into_owned(),
            files_scanned: 0,
            large_files_found: 0,
        });
        context.visit(&root, 0)?;
        if cancellation.is_cancelled() {
            return Err("大文件扫描已取消；未保留部分结果。".to_owned());
        }
        if !same_directory_identity(
            &root_identity,
            &super::downloads_review::FileIdentity::from_path(&root, false)?,
        ) {
            return Err("扫描目录在扫描期间发生变化，请重新扫描。".to_owned());
        }
        context
            .entries
            .sort_by_key(|entry| std::cmp::Reverse(entry.0.size));
        context.entries.truncate(MAX_RESULTS);
        let entries = std::mem::take(&mut context.entries);
        let scanned = context.scanned;
        let duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let mut files = HashMap::new();
        let mut visible = Vec::with_capacity(entries.len());
        for (entry, record) in entries {
            files.insert(entry.id.clone(), record);
            visible.push(entry);
        }
        let result = KuduLargeFileScanResult {
            scan_id: scan_id.clone(),
            directory: root.to_string_lossy().into_owned(),
            files: visible,
            total_files_scanned: scanned,
            duration_ms,
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "大文件扫描状态锁已损坏。".to_owned())?;
        state.session = Some(LargeFileSession {
            id: scan_id,
            root,
            root_identity,
            files,
        });
        Ok(result)
    }

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: LargeFileDeleteMode,
        confirmation: &str,
    ) -> Result<KuduLargeFileDeleteResult, String> {
        validate_large_file_delete(scan_id, ids, mode, confirmation)?;
        let _busy = self.begin(false)?;
        let session = self
            .state
            .lock()
            .map_err(|_| "大文件扫描状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "大文件扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("大文件扫描会话已过期，请重新扫描。".to_owned());
        }
        let exclusions = super::downloads_review::load_kudu_exclusions()?;
        let mut result = KuduLargeFileDeleteResult::default();
        let mut selected = ids
            .iter()
            .filter_map(|id| {
                session
                    .files
                    .get(id)
                    .map(|record| (id.clone(), record.clone()))
            })
            .collect::<Vec<_>>();
        selected.sort_by(|left, right| left.1.path.cmp(&right.1.path));
        let mut seen = HashSet::new();
        for id in ids {
            if !session.files.contains_key(id) {
                result
                    .failed
                    .push((id.clone(), "候选不属于当前扫描会话。".to_owned()));
            }
        }
        for (id, record) in selected {
            if !seen.insert(id.clone()) {
                continue;
            }
            if !root_unchanged(&session)
                || !file_unchanged(&record)
                || !path_within(&record.path, &session.root)
                || super::downloads_review::is_excluded_path(&record.path, &exclusions)
            {
                result
                    .failed
                    .push((id, "文件身份、扫描范围或排除规则已变化。".to_owned()));
                continue;
            }
            match delete_large_file(&record, &session, mode) {
                Ok(()) => {
                    result.deleted_ids.push(id.clone());
                    if record.identity.links == 1 {
                        result.bytes_recovered =
                            result.bytes_recovered.saturating_add(record.identity.size);
                    }
                    if let Ok(mut state) = self.state.lock() {
                        if let Some(active) = state.session.as_mut() {
                            if active.id == scan_id {
                                active.files.remove(&id);
                                refresh_hard_link_records(active, &record.identity);
                            }
                        }
                    }
                }
                Err(error) => result.failed.push((id, error)),
            }
        }
        Ok(result)
    }

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String> {
        let session = self
            .state
            .lock()
            .map_err(|_| "大文件扫描状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "大文件扫描已过期，请重新扫描。".to_owned())?;
        let record = session
            .files
            .get(id)
            .ok_or_else(|| "所选文件已不在当前扫描结果中。".to_owned())?;
        if session.id != scan_id || !root_unchanged(&session) || !file_unchanged(record) {
            return Err("文件已发生变化，请重新扫描。".to_owned());
        }
        super::downloads_review::open_download_location(&record.path)
    }
}

fn root_unchanged(session: &LargeFileSession) -> bool {
    std::fs::canonicalize(&session.root)
        .map(|path| path == session.root)
        .unwrap_or(false)
        && super::downloads_review::FileIdentity::from_path(&session.root, false)
            .map(|identity| same_directory_identity(&identity, &session.root_identity))
            .unwrap_or(false)
}

fn same_directory_identity(
    left: &super::downloads_review::FileIdentity,
    right: &super::downloads_review::FileIdentity,
) -> bool {
    left.volume == right.volume && left.index == right.index && left.created == right.created
}

fn file_unchanged(record: &LargeFileRecord) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(&record.path) else {
        return false;
    };
    metadata.is_file()
        && !super::downloads_review::is_reparse_point(&metadata)
        && std::fs::canonicalize(&record.path)
            .map(|path| path == record.path)
            .unwrap_or(false)
        && super::downloads_review::FileIdentity::from_path(&record.path, false)
            .map(|identity| identity == record.identity)
            .unwrap_or(false)
}

fn refresh_hard_link_records(
    session: &mut LargeFileSession,
    deleted: &super::downloads_review::FileIdentity,
) {
    if deleted.index == 0 {
        return;
    }
    for record in session.files.values_mut() {
        if record.identity.volume != deleted.volume
            || record.identity.index != deleted.index
            || record.identity.size != deleted.size
            || record.identity.modified != deleted.modified
        {
            continue;
        }
        if let Ok(current) = super::downloads_review::FileIdentity::from_path(&record.path, false) {
            if current.volume == record.identity.volume
                && current.index == record.identity.index
                && current.size == record.identity.size
                && current.modified == record.identity.modified
            {
                record.identity = current;
            }
        }
    }
}

fn path_within(path: &Path, root: &Path) -> bool {
    let path = normalize(path).to_lowercase();
    let root = normalize(root)
        .to_lowercase()
        .trim_end_matches('\\')
        .to_owned();
    path == root || path.starts_with(&format!("{root}\\"))
}

fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_owned()
}

fn delete_large_file(
    record: &LargeFileRecord,
    session: &LargeFileSession,
    mode: LargeFileDeleteMode,
) -> Result<(), String> {
    match mode {
        LargeFileDeleteMode::Permanent => {
            std::fs::remove_file(&record.path).map_err(|error| format!("永久删除文件失败：{error}"))
        }
        LargeFileDeleteMode::Recycle => {
            let parent = record
                .path
                .parent()
                .ok_or_else(|| "大文件没有有效的父目录。".to_owned())?;
            let claimed = parent.join(format!(".AntiDefender-LargeFile-{}", OperationId::new()));
            std::fs::rename(&record.path, &claimed)
                .map_err(|error| format!("暂存大文件失败：{error}"))?;
            let safe_to_recycle = root_unchanged(session)
                && super::downloads_review::FileIdentity::from_path(&claimed, false)
                    .map(|identity| record.identity.matches_after_move(&identity))
                    .unwrap_or(false)
                && std::fs::symlink_metadata(&claimed)
                    .map(|metadata| {
                        metadata.is_file() && !super::downloads_review::is_reparse_point(&metadata)
                    })
                    .unwrap_or(false);
            if !safe_to_recycle {
                return restore_claimed_file(&claimed, &record.path, "暂存后文件身份发生变化。");
            }
            match move_file_to_recycle_bin(&claimed) {
                Ok(()) => Ok(()),
                Err(error) => restore_claimed_file(&claimed, &record.path, &error),
            }
        }
    }
}

fn restore_claimed_file(claimed: &Path, original: &Path, reason: &str) -> Result<(), String> {
    if !claimed.exists() {
        return Err(format!("{reason} 暂存文件已不存在，请检查回收站和原路径。"));
    }
    if original.exists() {
        return Err(format!(
            "{reason} 无法覆盖已出现的原路径；请手动检查：{}",
            claimed.display()
        ));
    }
    std::fs::rename(claimed, original).map_err(|error| {
        format!(
            "{reason} 自动恢复失败（{error}）；请检查：{}",
            claimed.display()
        )
    })?;
    Err(format!("{reason} 已恢复原文件。"))
}

fn move_file_to_recycle_bin(path: &Path) -> Result<(), String> {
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

#[cfg(all(test, windows))]
mod tests {
    use super::{path_within, same_directory_identity, ScanContext};
    use app_core::cancellation::CancellationToken;
    use app_core::operation_id::OperationId;
    use std::collections::HashSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    struct TestTree(PathBuf);

    impl TestTree {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("AntiDefender-Kudu-{}", OperationId::new()));
            fs::create_dir_all(&path).expect("create isolated test tree");
            Self(path)
        }
    }

    impl Drop for TestTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn candidate_paths_use_segment_boundaries() {
        assert!(path_within(
            Path::new(r"C:\Users\Test\large.bin"),
            Path::new(r"C:\Users\Test")
        ));
        assert!(!path_within(
            Path::new(r"C:\Users\Test-old\large.bin"),
            Path::new(r"C:\Users\Test")
        ));
    }

    #[test]
    fn directory_identity_survives_child_changes_but_rejects_replacement() {
        let original = super::super::downloads_review::FileIdentity {
            volume: 7,
            index: 42,
            links: 1,
            size: 0,
            modified: 100,
            created: 200,
        };
        let after_child_change = super::super::downloads_review::FileIdentity {
            size: 512,
            modified: 300,
            ..original.clone()
        };
        let replacement = super::super::downloads_review::FileIdentity {
            index: 99,
            ..after_child_change.clone()
        };

        assert!(same_directory_identity(&original, &after_child_change));
        assert!(!same_directory_identity(&original, &replacement));
    }

    #[test]
    fn scan_obeys_depth_and_local_exclusions_while_visiting_hidden_directories() {
        let tree = TestTree::new();
        let hidden = tree.0.join(".hidden");
        let excluded = tree.0.join("skip-me");
        let deep = tree.0.join("nested").join("too-deep");
        fs::create_dir_all(&hidden).expect("create hidden directory");
        fs::create_dir_all(&excluded).expect("create excluded directory");
        fs::create_dir_all(&deep).expect("create deep directory");
        fs::write(tree.0.join("root.bin"), b"123456789").expect("create root file");
        fs::write(hidden.join("hidden.bin"), b"1234567").expect("create hidden file");
        fs::write(excluded.join("excluded.bin"), b"1234567890").expect("create excluded file");
        fs::write(deep.join("deep.bin"), b"12345678901").expect("create deep file");

        let root_identity = super::super::downloads_review::FileIdentity::from_path(&tree.0, false)
            .expect("read test root identity");
        let cancellation = CancellationToken::default();
        let progress = |_| {};
        let started = Instant::now();
        let mut context = ScanContext {
            root_volume: root_identity.volume,
            min_size: 1,
            max_depth: 1,
            local_exclusions: ["skip-me".to_owned()].into_iter().collect::<HashSet<_>>(),
            global_exclusions: Vec::new(),
            cancellation: &cancellation,
            scan_id: "test",
            entries: Vec::new(),
            scanned: 0,
            visited: 0,
            last_progress: started,
            started,
            progress: &progress,
        };

        context.visit(&tree.0, 0).expect("scan test tree");
        let names = context
            .entries
            .iter()
            .map(|(entry, _)| entry.name.as_str())
            .collect::<HashSet<_>>();
        assert_eq!(names, ["root.bin", "hidden.bin"].into_iter().collect());
    }
}
