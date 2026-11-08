use app_core::cancellation::CancellationToken;
use app_core::ccleaner_softlink::{
    authorize_ccleaner_softlink_migration, authorize_ccleaner_softlink_undo,
    build_ccleaner_softlink_target, normalize_windows_path, CcleanerSoftlinkAnalysis,
    CcleanerSoftlinkFileIdentity, CcleanerSoftlinkHistoryRecord, CcleanerSoftlinkJournalEntry,
    CcleanerSoftlinkMode, CcleanerSoftlinkOperationResult, CcleanerSoftlinkOperationState,
    CcleanerSoftlinkProgress, CcleanerSoftlinkProgressStage, CcleanerSoftlinkProvider,
    CcleanerSoftlinkRecommendation, CcleanerSoftlinkRecommendationProgress,
    CcleanerSoftlinkRecommendationScan, CcleanerSoftlinkSourceKind,
    CCLEANER_SOFTLINK_RECOMMENDATION_LIMIT, CCLEANER_SOFTLINK_RECOMMENDATION_MIN_BYTES,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const HISTORY_FILE: &str = "toolbox_link_history.json";
const JOURNAL_FILE: &str = "toolbox_migration_journal.json";
const JOURNAL_VERSION: u32 = 1;
const MAX_HISTORY_BYTES: u64 = 1024 * 1024;
const MAX_JOURNAL_BYTES: u64 = 4 * 1024 * 1024;
const HISTORY_LIMIT: usize = 200;
const MAX_JOURNAL_ENTRIES: usize = 10_000;
const MAX_DIRECTORY_ENTRIES: usize = 200_000;
const MAX_TREE_DEPTH: usize = 256;
const COPY_CHUNK_BYTES: usize = 4 * 1024 * 1024;
const SPACE_RECHECK_BYTES: u64 = 256 * 1024 * 1024;
const MIN_SPACE_RESERVE_BYTES: u64 = 1024 * 1024;
const MAX_SPACE_RESERVE_BYTES: u64 = 32 * 1024 * 1024;
const PARTIAL_SUFFIX: &str = ".c_cleaner_plus.partial";

static OPERATION_BUSY: AtomicBool = AtomicBool::new(false);
static HISTORY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static JOURNAL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[derive(Default)]
pub struct WindowsCcleanerSoftlink;

struct BusyGuard;

impl BusyGuard {
    fn acquire() -> Result<Self, String> {
        OPERATION_BUSY
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| "C Cleaner Plus 软链接任务正在运行。".to_owned())
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        OPERATION_BUSY.store(false, Ordering::Release);
    }
}

impl CcleanerSoftlinkProvider for WindowsCcleanerSoftlink {
    fn available_drive_roots(&self) -> Result<Vec<String>, String> {
        #[cfg(windows)]
        {
            available_drive_roots()
        }
        #[cfg(not(windows))]
        {
            Err("C Cleaner Plus 软链接功能目前仅支持 Windows。".to_owned())
        }
    }

    fn analyze(
        &self,
        source: &str,
        destination_root: &str,
        mode: CcleanerSoftlinkMode,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkAnalysis, String> {
        #[cfg(windows)]
        {
            let _busy = BusyGuard::acquire()?;
            analyze_softlink_plan(source, destination_root, mode, None, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (source, destination_root, mode, cancellation, progress);
            Err("C Cleaner Plus 软链接分析目前仅支持 Windows。".to_owned())
        }
    }

    fn recommend(
        &self,
        roots: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkRecommendationProgress),
    ) -> Result<CcleanerSoftlinkRecommendationScan, String> {
        #[cfg(windows)]
        {
            let _busy = BusyGuard::acquire()?;
            scan_recommended_link_targets(roots, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (roots, cancellation, progress);
            Err("C Cleaner Plus 软链接推荐扫描目前仅支持 Windows。".to_owned())
        }
    }

    fn migrate(
        &self,
        analysis: &CcleanerSoftlinkAnalysis,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkOperationResult, String> {
        #[cfg(windows)]
        {
            let _busy = BusyGuard::acquire()?;
            authorize_ccleaner_softlink_migration(analysis, confirmed, confirmation)?;
            migrate_softlink(analysis, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (analysis, confirmed, confirmation, cancellation, progress);
            Err("C Cleaner Plus 软链接迁移目前仅支持 Windows。".to_owned())
        }
    }

    fn history(&self) -> Result<Vec<CcleanerSoftlinkHistoryRecord>, String> {
        #[cfg(windows)]
        {
            load_history()
        }
        #[cfg(not(windows))]
        {
            Err("C Cleaner Plus 软链接历史目前仅支持 Windows。".to_owned())
        }
    }

    fn undo(
        &self,
        record: &CcleanerSoftlinkHistoryRecord,
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerSoftlinkProgress),
    ) -> Result<CcleanerSoftlinkOperationResult, String> {
        #[cfg(windows)]
        {
            let _busy = BusyGuard::acquire()?;
            authorize_ccleaner_softlink_undo(record, confirmed, confirmation)?;
            undo_softlink(record, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (record, confirmed, confirmation, cancellation, progress);
            Err("C Cleaner Plus 软链接撤销目前仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn available_drive_roots() -> Result<Vec<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

    let drives = unsafe { GetLogicalDrives() };
    if drives == 0 {
        return Err(format!(
            "读取逻辑磁盘列表失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let mut roots = Vec::new();
    for letter in b'A'..=b'Z' {
        let bit = u32::from(letter - b'A');
        if drives & (1 << bit) == 0 {
            continue;
        }
        let root = format!("{}:\\", letter as char);
        let wide = root.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        if unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) } == 3 {
            roots.push(root);
        }
    }
    Ok(roots)
}

#[cfg(windows)]
fn analyze_softlink_plan(
    source_text: &str,
    destination_text: &str,
    mode: CcleanerSoftlinkMode,
    cached_analysis: Option<&CcleanerSoftlinkAnalysis>,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<CcleanerSoftlinkAnalysis, String> {
    use crate::downloads_review::FileIdentity;
    use app_core::ccleaner_softlink::validate_ccleaner_softlink_paths;
    use app_core::ccleaner_softlink::CcleanerSoftlinkProgressStage;

    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Validating),
            message: "正在校验源路径和目标目录…".to_owned(),
            ..Default::default()
        },
    );
    if cancellation.is_cancelled() {
        return Err("软链接分析已取消。".to_owned());
    }
    let source = normalized_absolute_path(source_text)?;
    let destination_root = normalized_absolute_path(destination_text)?;
    if is_volume_root(&source) {
        return Err("不能迁移整个卷根目录；请改选具体的普通文件或目录。".to_owned());
    }
    let target = build_ccleaner_softlink_target(
        &source.to_string_lossy(),
        &destination_root.to_string_lossy(),
    )
    .ok_or_else(|| "无法计算目标路径。".to_owned())?;
    let target = PathBuf::from(target);
    let destination_metadata = fs::symlink_metadata(&destination_root)
        .map_err(|error| format!("目标目录不存在或无法读取：{error}"))?;
    if !destination_metadata.is_dir() || is_reparse_point(&destination_metadata) {
        return Err("目标目录必须是普通目录，不能是符号链接或重解析点。".to_owned());
    }
    super::portable_migration::ensure_no_reparse_ancestors(&destination_root)?;
    super::portable_migration::ensure_no_reparse_ancestors(&source)?;
    super::portable_migration::ensure_no_reparse_ancestors(&target)?;

    let source_metadata = match fs::symlink_metadata(&source) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("读取源路径失败：{error}")),
    };
    let target_metadata = match fs::symlink_metadata(&target) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("检查迁移目标失败：{error}")),
    };
    let record = read_journal_entry(&source, &target, mode)?;
    let source_exists = source_metadata.is_some();
    let target_exists = target_metadata.is_some();
    let source_kind = if let Some(metadata) = source_metadata.as_ref() {
        if is_reparse_point(metadata) {
            return Err("源路径已经是符号链接、目录联接或其他重解析点，拒绝重复迁移。".to_owned());
        }
        if metadata.is_dir() {
            CcleanerSoftlinkSourceKind::Directory
        } else if metadata.is_file() {
            CcleanerSoftlinkSourceKind::File
        } else {
            return Err("源路径不是普通文件或目录。".to_owned());
        }
    } else if let (Some(target_metadata), Some(entry)) = (target_metadata.as_ref(), record.as_ref())
    {
        let paths_match = normalize_windows_path(&entry.source)
            == normalize_windows_path(&source.to_string_lossy())
            && normalize_windows_path(&entry.target)
                == normalize_windows_path(&target.to_string_lossy())
            && entry.mode == mode
            && entry.state.is_migration_resume_state();
        let target_kind_matches = match entry.source_kind {
            CcleanerSoftlinkSourceKind::Directory => target_metadata.is_dir(),
            CcleanerSoftlinkSourceKind::File => target_metadata.is_file(),
        };
        if !paths_match || !target_kind_matches || is_reparse_point(target_metadata) {
            return Err("源路径不存在，目标内容或迁移断点不匹配，拒绝继续。".to_owned());
        }
        entry.source_kind
    } else {
        return Err("源路径不存在，且没有可用的迁移断点记录。".to_owned());
    };
    validate_ccleaner_softlink_paths(
        &source.to_string_lossy(),
        &destination_root.to_string_lossy(),
        &target.to_string_lossy(),
        mode,
        source_kind,
    )?;
    if protected_softlink_path(&source) {
        return Err("源路径属于受保护的 Windows 系统或程序目录，已阻止迁移。".to_owned());
    }
    if protected_softlink_path(&target) {
        return Err("目标路径属于受保护的 Windows 系统或程序目录，已阻止迁移。".to_owned());
    }
    if mode == CcleanerSoftlinkMode::Symlink {
        let (available, message) = symlink_permission();
        if !available {
            return Err(format!(
                "创建符号链接需要管理员权限或开启 Windows 开发者模式（{message}）。"
            ));
        }
    }

    let mut resume_link_only = false;
    let record_matches = record.as_ref().is_some_and(|entry| {
        entry.source_kind == source_kind
            && normalize_windows_path(&entry.source)
                == normalize_windows_path(&source.to_string_lossy())
            && normalize_windows_path(&entry.target)
                == normalize_windows_path(&target.to_string_lossy())
            && entry.mode == mode
            && entry.state.is_migration_resume_state()
    });
    if target_exists {
        let metadata = target_metadata.as_ref().expect("target metadata");
        if is_reparse_point(metadata) {
            return Err("迁移目标已是链接或重解析点，拒绝覆盖。".to_owned());
        }
        let target_kind_matches = match source_kind {
            CcleanerSoftlinkSourceKind::Directory => metadata.is_dir(),
            CcleanerSoftlinkSourceKind::File => metadata.is_file(),
        };
        if !record_matches || !target_kind_matches {
            return Err(format!(
                "目标已存在但没有匹配的迁移断点记录：{}",
                target.display()
            ));
        }
    } else if !source_exists {
        return Err("源路径不存在，且没有可用的迁移断点记录。".to_owned());
    }
    if !source_exists && target_exists && record_matches {
        resume_link_only = true;
    }
    let partial_exists = source_kind == CcleanerSoftlinkSourceKind::File
        && path_exists(&partial_file_path(&target))?;
    if partial_exists && !record_matches {
        return Err(format!(
            "发现没有断点记录的迁移半成品，已停止：{}",
            partial_file_path(&target).display()
        ));
    }
    let resume_in_progress = record_matches && (target_exists || partial_exists);
    let identity_path = if source_exists { &source } else { &target };
    let source_identity_raw = FileIdentity::from_path(identity_path, false)?;
    let source_identity = map_identity(&source_identity_raw);
    let cached_size = cached_analysis
        .filter(|analysis| analysis.source_kind == source_kind)
        .filter(|analysis| {
            analysis.can_reuse_size_estimate(
                &source.to_string_lossy(),
                &destination_root.to_string_lossy(),
                mode,
                &source_identity,
                unix_now(),
            )
        })
        .map(|analysis| analysis.source_size);
    let reused_cached_size = cached_size.is_some();
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Estimating),
            current_path: source.display().to_string(),
            message: if cached_size.is_some() {
                "已复核路径和文件身份，复用 5 分钟内的匹配估算。".to_owned()
            } else {
                "正在统计源路径大小…".to_owned()
            },
            ..Default::default()
        },
    );
    let (mut source_size, source_size_errors) = if resume_link_only {
        (0, 0)
    } else if let Some(cached_size) = cached_size {
        (cached_size, 0)
    } else if source_kind == CcleanerSoftlinkSourceKind::Directory {
        scan_tree_size(&source, cancellation, progress)?
    } else {
        (
            source_metadata
                .as_ref()
                .map(fs::Metadata::len)
                .unwrap_or_default(),
            0,
        )
    };
    if cancellation.is_cancelled() {
        return Err("软链接分析已取消。".to_owned());
    }
    let target_parent = target
        .parent()
        .ok_or_else(|| "无法解析目标父目录。".to_owned())?;
    let source_volume = source_identity.volume;
    let target_volume = FileIdentity::from_path(&destination_root, false)?.volume;
    let same_volume = source_exists && source_volume == target_volume;
    let target_free_bytes = super::portable_migration::available_bytes(&destination_root).ok();
    let (permission_ok, permission_text) = match mode {
        CcleanerSoftlinkMode::Junction => (true, "无需额外权限".to_owned()),
        CcleanerSoftlinkMode::Symlink => symlink_permission(),
    };
    let mut warnings = Vec::new();
    if source_size_errors > 0 {
        return Err(format!(
            "无法完整统计源目录（{source_size_errors} 处读取失败），已停止迁移以避免空间预估失真。"
        ));
    }
    if !resume_link_only && !same_volume {
        if let Some(free) = target_free_bytes {
            if source_size > free
                && reused_cached_size
                && !resume_in_progress
                && source_kind == CcleanerSoftlinkSourceKind::Directory
            {
                report_progress(
                    progress,
                    CcleanerSoftlinkProgress {
                        stage: Some(CcleanerSoftlinkProgressStage::Estimating),
                        current_path: source.display().to_string(),
                        message: "缓存估算显示空间不足，正在重新确认剩余目录体积…".to_owned(),
                        ..Default::default()
                    },
                );
                let (verified_size, errors) = scan_tree_size(&source, cancellation, progress)?;
                if errors > 0 {
                    return Err(format!(
                        "无法完整复核源目录（{errors} 处读取失败），已停止迁移。"
                    ));
                }
                source_size = verified_size;
            }
            if source_size > free && !resume_in_progress {
                return Err(format!(
                    "目标磁盘空间不足：需要 {source_size} 字节，仅剩 {free} 字节。"
                ));
            }
            if source_size > free && resume_in_progress {
                warnings.push(
                    "目标盘剩余空间少于原始估算；断点续迁会逐项检查剩余空间并保留进度。".to_owned(),
                );
            }
        }
    }
    if same_volume {
        warnings.push(
            "源路径与目标位于同一卷，将优先使用快速重命名；失败时按文件逐项迁移。".to_owned(),
        );
    }
    let source_lower = source.to_string_lossy().to_lowercase();
    if [
        "\\desktop",
        "\\documents",
        "\\downloads",
        "\\pictures",
        "\\videos",
        "\\music",
    ]
    .iter()
    .any(|part| source_lower.contains(part))
    {
        warnings.push("源路径位于常用用户目录，请确认目标磁盘和软件访问路径。".to_owned());
    }
    if ["\\program files", "\\windows", "\\programdata"]
        .iter()
        .any(|part| source_lower.contains(part))
    {
        warnings.push("源路径位于系统或程序目录，迁移可能影响软件或系统行为。".to_owned());
    }
    if target_parent != destination_root {
        return Err("计算出的目标路径父目录与所选目标根目录不一致。".to_owned());
    }
    Ok(CcleanerSoftlinkAnalysis {
        source: source.to_string_lossy().into_owned(),
        destination_root: destination_root.to_string_lossy().into_owned(),
        target: target.to_string_lossy().into_owned(),
        source_kind,
        source_size,
        source_size_complete: true,
        source_size_errors,
        target_free_bytes,
        permission_ok,
        permission_text,
        mode,
        analyzed_at_unix: unix_now(),
        source_identity,
        same_volume,
        resume_in_progress,
        resume_link_only,
        warnings,
    })
}

#[cfg(windows)]
fn scan_tree_size(
    root: &Path,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<(u64, usize), String> {
    if protected_softlink_path(root) {
        return Err(format!(
            "源目录属于受保护路径，已停止扫描：{}",
            root.display()
        ));
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut total = 0u64;
    let mut errors = 0usize;
    let mut visited = 0usize;
    while let Some((directory, depth)) = stack.pop() {
        if cancellation.is_cancelled() {
            return Err("软链接分析已取消。".to_owned());
        }
        if depth > MAX_TREE_DEPTH {
            return Err(format!("源目录深度超过 {MAX_TREE_DEPTH} 层，已停止分析。"));
        }
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("读取源目录失败：{}；{error}", directory.display()))?;
        for entry in entries {
            if cancellation.is_cancelled() {
                return Err("软链接分析已取消。".to_owned());
            }
            let entry = entry.map_err(|error| format!("读取源目录项失败：{error}"))?;
            visited += 1;
            if visited > MAX_DIRECTORY_ENTRIES {
                return Err(format!(
                    "源目录项目超过 {MAX_DIRECTORY_ENTRIES} 项，已停止分析。"
                ));
            }
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            if is_reparse_point(&metadata) {
                continue;
            }
            if protected_softlink_path(&path) {
                return Err(format!(
                    "源目录包含受保护路径，已停止扫描：{}",
                    path.display()
                ));
            }
            if metadata.is_dir() {
                stack.push((path, depth + 1));
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            } else {
                errors += 1;
            }
        }
        if visited == 0 || visited % 256 == 0 {
            report_progress(
                progress,
                CcleanerSoftlinkProgress {
                    stage: Some(CcleanerSoftlinkProgressStage::Estimating),
                    completed_items: visited,
                    total_items: 0,
                    current_path: directory.display().to_string(),
                    bytes_moved: total,
                    total_bytes: total,
                    message: format!("已检查 {visited} 个项目"),
                },
            );
        }
    }
    Ok((total, errors))
}

#[cfg(windows)]
fn scan_recommended_link_targets(
    root_values: &[String],
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerSoftlinkRecommendationProgress),
) -> Result<CcleanerSoftlinkRecommendationScan, String> {
    let mut roots = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for value in root_values {
        let path = normalized_absolute_path(value)?;
        if path.is_dir() && seen.insert(normalize_windows_path(&path.to_string_lossy())) {
            roots.push(path);
        }
    }
    if roots.is_empty() {
        return Err("扫描范围不能为空或目录不存在。".to_owned());
    }
    let excluded_names = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "users",
        "$recycle.bin",
        "system volume information",
    ];
    let mut scan = CcleanerSoftlinkRecommendationScan::default();
    let total_roots = roots.len();
    for (root_index, root) in roots.iter().enumerate() {
        if cancellation.is_cancelled() {
            scan.cancelled = true;
            break;
        }
        scan.scanned_roots.push(root.to_string_lossy().into_owned());
        report_recommendation_progress(
            progress,
            CcleanerSoftlinkRecommendationProgress {
                completed_roots: root_index,
                total_roots,
                current_path: root.display().to_string(),
                message: format!("正在扫描 {}", root.display()),
            },
        );
        let mut entries = fs::read_dir(root)
            .map_err(|error| format!("无法扫描目录 {}：{error}", root.display()))?
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());
        for entry in entries {
            if cancellation.is_cancelled() {
                scan.cancelled = true;
                break;
            }
            let path = entry.path();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    add_scan_error(&mut scan.errors, format!("{}：{error}", path.display()));
                    continue;
                }
            };
            if !metadata.is_dir() || is_reparse_point(&metadata) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().trim().to_owned();
            if name.is_empty()
                || excluded_names
                    .iter()
                    .any(|excluded| name.eq_ignore_ascii_case(excluded))
            {
                continue;
            }
            report_recommendation_progress(
                progress,
                CcleanerSoftlinkRecommendationProgress {
                    completed_roots: root_index,
                    total_roots,
                    current_path: path.display().to_string(),
                    message: format!("正在估算 {}", path.display()),
                },
            );
            let size = match scan_tree_size(&path, cancellation, &|_| {}) {
                Ok((size, 0)) => size,
                Ok((_, errors)) => {
                    add_scan_error(
                        &mut scan.errors,
                        format!("{}：{} 个项目读取失败", path.display(), errors),
                    );
                    continue;
                }
                Err(_error) if cancellation.is_cancelled() => {
                    scan.cancelled = true;
                    scan.errors.clear();
                    break;
                }
                Err(error) => {
                    add_scan_error(&mut scan.errors, format!("{}：{error}", path.display()));
                    continue;
                }
            };
            if size < CCLEANER_SOFTLINK_RECOMMENDATION_MIN_BYTES {
                continue;
            }
            scan.recommendations.push(CcleanerSoftlinkRecommendation {
                name: name.clone(),
                path: path.to_string_lossy().into_owned(),
                size_bytes: size,
                reason: explain_candidate(&name).to_owned(),
            });
        }
        report_recommendation_progress(
            progress,
            CcleanerSoftlinkRecommendationProgress {
                completed_roots: root_index + 1,
                total_roots,
                current_path: String::new(),
                message: format!("已扫描 {}/{} 个磁盘", root_index + 1, total_roots),
            },
        );
    }
    scan.recommendations
        .sort_by_key(|item| std::cmp::Reverse(item.size_bytes));
    scan.recommendations
        .truncate(CCLEANER_SOFTLINK_RECOMMENDATION_LIMIT);
    Ok(scan)
}

#[cfg(windows)]
fn explain_candidate(name: &str) -> &'static str {
    let lowered = name.to_lowercase();
    if ["cache", "temp", "tmp", "logs", "log", "缓存", "日志"]
        .iter()
        .any(|part| lowered.contains(part))
    {
        "缓存或日志目录，通常适合迁移"
    } else if [
        "node_modules",
        ".conda",
        ".gradle",
        ".nuget",
        ".cargo",
        "venv",
        ".venv",
        "__pycache__",
        ".m2",
        ".cache",
        "packages",
        "vendor",
        "pod",
    ]
    .iter()
    .any(|part| lowered.contains(part))
    {
        "开发依赖目录，体积大且可重新下载，适合迁移"
    } else if [
        "model",
        "models",
        "weights",
        "checkpoint",
        "transformers",
        "huggingface",
        "torch",
        "onnxruntime",
    ]
    .iter()
    .any(|part| lowered.contains(part))
    {
        "模型目录体积通常较大，迁移收益明显"
    } else if [
        "steamapps",
        "steam",
        "epic",
        "gog",
        "games",
        ".minecraft",
        "game",
        "网游",
    ]
    .iter()
    .any(|part| lowered.contains(part))
    {
        "游戏目录体积通常很大，迁移后不影响运行"
    } else if ["wechat", "weixin", "tencent", "qq", "微信", "腾讯"]
        .iter()
        .any(|part| lowered.contains(part))
    {
        "聊天记录与缓存目录，体积通常持续增长，适合迁移"
    } else if ["android", ".android", "avd", "sdk"]
        .iter()
        .any(|part| lowered.contains(part))
    {
        "Android 开发相关目录，体积通常较大"
    } else if [
        "download",
        "downloads",
        "library",
        "asset",
        "package",
        "backup",
        "bak",
        "备份",
    ]
    .iter()
    .any(|part| lowered.contains(part))
    {
        "素材或下载目录通常适合作为迁移候选项"
    } else if ["docker", ".docker", "wsl", "ubuntu", "distro"]
        .iter()
        .any(|part| lowered.contains(part))
    {
        "容器或虚拟化环境目录，磁盘占用通常很大"
    } else {
        "目录体积较大，适合作为迁移候选项"
    }
}

#[cfg(windows)]
fn migrate_softlink(
    supplied_analysis: &CcleanerSoftlinkAnalysis,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<CcleanerSoftlinkOperationResult, String> {
    use app_core::ccleaner_softlink::CcleanerSoftlinkProgressStage;

    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Validating),
            current_path: supplied_analysis.source.clone(),
            message: "正在复核分析结果与文件身份…".to_owned(),
            total_bytes: supplied_analysis.source_size,
            ..Default::default()
        },
    );
    let current = analyze_softlink_plan(
        &supplied_analysis.source,
        &supplied_analysis.destination_root,
        supplied_analysis.mode,
        Some(supplied_analysis),
        cancellation,
        progress,
    )?;
    if cancellation.is_cancelled() {
        return Ok(cancelled_result(&current, "已取消；源数据保持原状。"));
    }
    let source = PathBuf::from(&current.source);
    let target = PathBuf::from(&current.target);
    if !current.resume_link_only {
        let kind = current.source_kind;
        upsert_journal_entry(
            &source,
            &target,
            current.mode,
            kind,
            CcleanerSoftlinkOperationState::Moving,
        )?;
        report_progress(
            progress,
            CcleanerSoftlinkProgress {
                stage: Some(CcleanerSoftlinkProgressStage::Moving),
                current_path: current.source.clone(),
                total_bytes: current.source_size,
                message: if current.same_volume && kind == CcleanerSoftlinkSourceKind::Directory {
                    "正在尝试同卷原子重命名；失败时将逐项续迁…".to_owned()
                } else {
                    "正在逐项迁移并保留断点…".to_owned()
                },
                ..Default::default()
            },
        );
        let moved = match kind {
            CcleanerSoftlinkSourceKind::Directory => move_directory_incremental(
                &source,
                &target,
                &current.source_identity,
                cancellation,
                current.source_size,
                progress,
            ),
            CcleanerSoftlinkSourceKind::File => move_regular_file(
                &source,
                &target,
                cancellation,
                current.source_size,
                progress,
            )
            .map(|bytes| {
                report_progress(
                    progress,
                    CcleanerSoftlinkProgress {
                        stage: Some(CcleanerSoftlinkProgressStage::Moving),
                        completed_items: 1,
                        total_items: 1,
                        current_path: String::new(),
                        bytes_moved: bytes,
                        total_bytes: current.source_size,
                        message: "源文件已移动到目标目录。".to_owned(),
                    },
                )
            }),
        };
        if let Err(error) = moved {
            return Ok(CcleanerSoftlinkOperationResult {
                succeeded: false,
                cancelled: cancellation.is_cancelled(),
                source: current.source,
                target: current.target,
                message: error,
            });
        }
        upsert_journal_entry(
            &source,
            &target,
            current.mode,
            kind,
            CcleanerSoftlinkOperationState::Moved,
        )?;
    }
    if cancellation.is_cancelled() {
        return Ok(cancelled_result(
            &current,
            "迁移内容已保留在目标目录；已取消创建链接，可重新分析后继续。",
        ));
    }
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Linking),
            current_path: current.source.clone(),
            total_bytes: current.source_size,
            bytes_moved: current.source_size,
            message: "正在原位置创建目录联接或符号链接…".to_owned(),
            ..Default::default()
        },
    );
    create_softlink(&source, &target, current.mode, current.source_kind)?;
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Recording),
            current_path: current.source.clone(),
            total_bytes: current.source_size,
            bytes_moved: current.source_size,
            message: "链接已创建，正在保存历史…".to_owned(),
            ..Default::default()
        },
    );
    let history_error = append_history(&current.source, &current.target, current.mode).err();
    let journal_error = clear_journal_entry(&source, &target, current.mode).err();
    let mut message = "已完成迁移并创建链接。".to_owned();
    if let Some(error) = history_error {
        message.push_str(&format!("迁移成功，但保存历史失败：{error}；断点仍保留。"));
    }
    if let Some(error) = journal_error {
        message.push_str(&format!("迁移成功，但清理断点记录失败：{error}。"));
    }
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Done),
            completed_items: 1,
            total_items: 1,
            current_path: String::new(),
            bytes_moved: current.source_size,
            total_bytes: current.source_size,
            message: message.clone(),
        },
    );
    Ok(CcleanerSoftlinkOperationResult {
        succeeded: true,
        cancelled: false,
        source: current.source,
        target: current.target,
        message,
    })
}

#[cfg(windows)]
fn undo_softlink(
    history: &CcleanerSoftlinkHistoryRecord,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<CcleanerSoftlinkOperationResult, String> {
    use crate::downloads_review::FileIdentity;
    use app_core::ccleaner_softlink::CcleanerSoftlinkProgressStage;

    let source = normalized_absolute_path(&history.source)?;
    let target = normalized_absolute_path(&history.target)?;
    if cancellation.is_cancelled() {
        return Ok(operation_result(false, true, &source, &target, "已取消。"));
    }
    ensure_undo_paths_not_protected(&source, &target)?;
    super::portable_migration::ensure_no_reparse_ancestors(source.parent().unwrap_or(&source))?;
    super::portable_migration::ensure_no_reparse_ancestors(&target)?;
    let journal = read_journal_entry(&source, &target, history.mode)?;
    let source_metadata = match fs::symlink_metadata(&source) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("读取原路径失败：{error}")),
    };
    let target_metadata =
        fs::symlink_metadata(&target).map_err(|error| format!("读取迁移目标失败：{error}"))?;
    if is_reparse_point(&target_metadata) {
        return Err("迁移目标已变成链接或重解析点，拒绝撤销。".to_owned());
    }
    let source_kind = if target_metadata.is_dir() {
        CcleanerSoftlinkSourceKind::Directory
    } else if target_metadata.is_file() {
        CcleanerSoftlinkSourceKind::File
    } else {
        return Err("迁移目标不是普通文件或目录，拒绝撤销。".to_owned());
    };
    let resume_state = journal.as_ref().filter(|entry| {
        entry.state.is_undo_resume_state()
            && entry.source_kind == source_kind
            && normalize_windows_path(&entry.source) == normalize_windows_path(&history.source)
            && normalize_windows_path(&entry.target) == normalize_windows_path(&history.target)
            && entry.mode == history.mode
    });
    match source_metadata {
        Some(metadata) if is_reparse_point(&metadata) => {
            if !link_points_to_target(&source, &target) {
                return Err("原位置链接已不再指向迁移目标，拒绝删除该链接。".to_owned());
            }
            upsert_journal_entry(
                &source,
                &target,
                history.mode,
                source_kind,
                CcleanerSoftlinkOperationState::Undoing,
            )?;
            remove_link_only(&source)?;
        }
        Some(metadata) => {
            if resume_state.is_none()
                || match source_kind {
                    CcleanerSoftlinkSourceKind::Directory => !metadata.is_dir(),
                    CcleanerSoftlinkSourceKind::File => !metadata.is_file(),
                }
            {
                return Err("原路径已不是指向目标的软链接，拒绝覆盖或移动。".to_owned());
            }
        }
        None if resume_state.is_none() => {
            return Err("原链接不存在，且没有匹配的撤销断点记录。".to_owned());
        }
        None => {}
    }
    if let Some(entry) = resume_state {
        if entry.state == CcleanerSoftlinkOperationState::UndoMoved
            && path_exists(&source)?
            && !path_exists(&target)?
        {
            clear_journal_entry(&source, &target, history.mode)?;
            remove_history(&history.source, &history.target, history.mode)?;
            return Ok(operation_result(
                true,
                false,
                &source,
                &target,
                "检测到上次撤销已完成，已清理断点记录。",
            ));
        }
    }
    if cancellation.is_cancelled() {
        return Ok(operation_result(
            false,
            true,
            &source,
            &target,
            "已取消；撤销断点已保存，可继续恢复。",
        ));
    }
    if path_exists(&source)? && resume_state.is_none() {
        return Err("原路径已被占用，拒绝覆盖。".to_owned());
    }
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Undoing),
            current_path: target.display().to_string(),
            total_bytes: metadata_len_or_tree_size(&target, cancellation).unwrap_or(0),
            message: "正在将目标内容移回原路径；中断后可继续…".to_owned(),
            ..Default::default()
        },
    );
    let target_size = metadata_len_or_tree_size(&target, cancellation)?;
    let move_result = match source_kind {
        CcleanerSoftlinkSourceKind::Directory => {
            let identity = map_identity(&FileIdentity::from_path(&target, false)?);
            move_directory_incremental(
                &target,
                &source,
                &identity,
                cancellation,
                target_size,
                progress,
            )
        }
        CcleanerSoftlinkSourceKind::File => {
            move_regular_file(&target, &source, cancellation, target_size, progress).map(|_| ())
        }
    };
    if let Err(error) = move_result {
        return Ok(operation_result(
            false,
            cancellation.is_cancelled(),
            &source,
            &target,
            &format!("移回未完成，可重新继续：{error}"),
        ));
    }
    upsert_journal_entry(
        &source,
        &target,
        history.mode,
        source_kind,
        CcleanerSoftlinkOperationState::UndoMoved,
    )?;
    remove_history(&history.source, &history.target, history.mode)?;
    clear_journal_entry(&source, &target, history.mode)?;
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Done),
            completed_items: 1,
            total_items: 1,
            current_path: String::new(),
            bytes_moved: target_size,
            total_bytes: target_size,
            message: "已恢复到原路径并移除迁移历史。".to_owned(),
        },
    );
    Ok(operation_result(
        true,
        false,
        &source,
        &target,
        "已恢复到原路径。",
    ))
}

#[cfg(windows)]
fn move_directory_incremental(
    source: &Path,
    target: &Path,
    expected_source_identity: &CcleanerSoftlinkFileIdentity,
    cancellation: &CancellationToken,
    total_bytes: u64,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<(), String> {
    use crate::downloads_review::FileIdentity;
    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| format!("读取源目录失败：{error}"))?;
    if !source_metadata.is_dir() || is_reparse_point(&source_metadata) {
        return Err("源目录已变化或指向重解析点。".to_owned());
    }
    let current_identity = map_identity(&FileIdentity::from_path(source, false)?);
    if current_identity != *expected_source_identity {
        return Err("源目录在分析后发生变化，请重新分析。".to_owned());
    }
    if !path_exists(target)?
        && current_identity.volume
            == FileIdentity::from_path(target.parent().unwrap_or(target), false)?.volume
        && fs::rename(source, target).is_ok()
    {
        let moved = map_identity(&FileIdentity::from_path(target, false)?);
        if moved.volume != expected_source_identity.volume
            || moved.index != expected_source_identity.index
        {
            return Err("同卷重命名后目录身份不匹配；数据保留在目标目录。".to_owned());
        }
        report_progress(
            progress,
            CcleanerSoftlinkProgress {
                stage: Some(CcleanerSoftlinkProgressStage::Moving),
                completed_items: 1,
                total_items: 1,
                current_path: String::new(),
                bytes_moved: total_bytes,
                total_bytes,
                message: "已通过同卷原子重命名迁移目录。".to_owned(),
            },
        );
        return Ok(());
    }
    if cancellation.is_cancelled() {
        return Err("已取消；已完成部分保留在目标目录，可继续迁移。".to_owned());
    }
    super::portable_migration::ensure_no_reparse_ancestors(target.parent().unwrap_or(target))?;
    if !path_exists(target)? {
        fs::create_dir(target).map_err(|error| format!("创建目标目录失败：{error}"))?;
    }
    let target_metadata =
        fs::symlink_metadata(target).map_err(|error| format!("读取目标目录失败：{error}"))?;
    if !target_metadata.is_dir() || is_reparse_point(&target_metadata) {
        return Err("目标路径不是普通目录，已停止以避免覆盖。".to_owned());
    }
    let mut stack = vec![(source.to_path_buf(), target.to_path_buf(), 0usize)];
    let mut directories = Vec::new();
    let mut moved_items = 0usize;
    let mut moved_bytes = 0u64;
    let mut visited = 0usize;
    while let Some((source_directory, target_directory, depth)) = stack.pop() {
        if cancellation.is_cancelled() {
            return Err(format!(
                "迁移已暂停：已迁移 {moved_items} 项（{moved_bytes} 字节），部分内容保留在目标目录。"
            ));
        }
        if depth > MAX_TREE_DEPTH {
            return Err(format!(
                "迁移目录深度超过 {MAX_TREE_DEPTH} 层，已保留断点。"
            ));
        }
        super::portable_migration::ensure_no_reparse_ancestors(&source_directory)?;
        super::portable_migration::ensure_no_reparse_ancestors(&target_directory)?;
        let source_directory_identity =
            map_identity(&FileIdentity::from_path(&source_directory, false)?);
        let source_entries = fs::read_dir(&source_directory)
            .map_err(|error| format!("枚举源目录失败：{}；{error}", source_directory.display()))?;
        let mut entries = source_entries
            .map(|entry| entry.map_err(|error| error.to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());
        directories.push((source_directory.clone(), source_directory_identity.clone()));
        for entry in entries {
            if cancellation.is_cancelled() {
                return Err(format!(
                    "迁移已暂停：已迁移 {moved_items} 项（{moved_bytes} 字节），部分内容保留在目标目录。"
                ));
            }
            visited += 1;
            if visited > MAX_DIRECTORY_ENTRIES {
                return Err(format!(
                    "迁移项目超过 {MAX_DIRECTORY_ENTRIES} 项，保留当前断点。"
                ));
            }
            let source_item = entry.path();
            let target_item = target_directory.join(entry.file_name());
            if protected_softlink_path(&source_item) {
                return Err(format!(
                    "源目录包含受保护路径，已停止迁移并保留断点：{}",
                    source_item.display()
                ));
            }
            let metadata = fs::symlink_metadata(&source_item)
                .map_err(|error| format!("读取迁移项失败：{}；{error}", source_item.display()))?;
            if is_reparse_point(&metadata) {
                move_link_entry(&source_item, &target_item, &metadata)?;
                moved_items += 1;
                report_migration_progress(
                    progress,
                    moved_items,
                    visited,
                    &source_item,
                    moved_bytes,
                    total_bytes,
                );
            } else if metadata.is_dir() {
                match fs::symlink_metadata(&target_item) {
                    Ok(target_metadata)
                        if target_metadata.is_dir() && !is_reparse_point(&target_metadata) => {}
                    Ok(_) => {
                        return Err(format!(
                            "目标中已存在同名非目录内容，拒绝覆盖：{}",
                            target_item.display()
                        ));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        fs::create_dir(&target_item).map_err(|error| {
                            format!("创建目标子目录失败：{}；{error}", target_item.display())
                        })?;
                    }
                    Err(error) => return Err(format!("检查目标子目录失败：{error}")),
                }
                stack.push((source_item, target_item, depth + 1));
            } else if metadata.is_file() {
                let moved = move_regular_file(
                    &source_item,
                    &target_item,
                    cancellation,
                    total_bytes,
                    &|file_progress| {
                        let mut file_progress = file_progress;
                        file_progress.completed_items = moved_items;
                        file_progress.total_items = visited;
                        file_progress.bytes_moved =
                            moved_bytes.saturating_add(file_progress.bytes_moved);
                        file_progress.total_bytes = total_bytes;
                        report_progress(progress, file_progress);
                    },
                )?;
                moved_bytes = moved_bytes.saturating_add(moved);
                moved_items += 1;
                report_migration_progress(
                    progress,
                    moved_items,
                    visited,
                    &source_item,
                    moved_bytes,
                    total_bytes,
                );
            } else {
                return Err(format!(
                    "不支持迁移特殊文件，源内容已保留：{}",
                    source_item.display()
                ));
            }
        }
        let identity_after = FileIdentity::from_path(&source_directory, false)
            .map(|identity| map_identity(&identity))
            .map_err(|error| format!("迁移期间无法复核源目录：{error}"))?;
        if identity_after.volume != source_directory_identity.volume
            || identity_after.index != source_directory_identity.index
        {
            return Err(format!(
                "源目录在枚举期间发生变化，已停止：{}",
                source_directory.display()
            ));
        }
    }
    for (directory, identity) in directories.into_iter().rev() {
        if cancellation.is_cancelled() {
            return Err(format!(
                "迁移已暂停：已迁移 {moved_items} 项（{moved_bytes} 字节），剩余空目录可在下次继续清理。"
            ));
        }
        if !path_exists(&directory)? {
            continue;
        }
        super::portable_migration::ensure_no_reparse_ancestors(&directory)?;
        let current = map_identity(&FileIdentity::from_path(&directory, false)?);
        if current.volume != identity.volume || current.index != identity.index {
            return Err(format!(
                "待移除目录身份已变化，拒绝清理：{}",
                directory.display()
            ));
        }
        fs::remove_dir(&directory).map_err(|error| {
            format!(
                "迁移项已复制或移动，但源目录仍有内容/被占用：{}；{error}",
                directory.display()
            )
        })?;
    }
    if path_exists(source)? {
        return Err(
            "迁移未完全结束：源目录仍有内容，已迁移部分保留在目标目录，请重新分析后继续。"
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(windows)]
fn move_regular_file(
    source: &Path,
    target: &Path,
    cancellation: &CancellationToken,
    total_bytes: u64,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<u64, String> {
    use crate::downloads_review::FileIdentity;
    if cancellation.is_cancelled() {
        return Err("迁移已取消；当前文件尚未移动。".to_owned());
    }
    let source_metadata =
        fs::symlink_metadata(source).map_err(|error| format!("读取源文件失败：{error}"))?;
    if !source_metadata.is_file() || is_reparse_point(&source_metadata) {
        return Err(format!("源路径不是普通文件：{}", source.display()));
    }
    super::portable_migration::ensure_no_reparse_ancestors(source)?;
    let identity = FileIdentity::from_path(source, false)?;
    let target_parent = target
        .parent()
        .ok_or_else(|| "目标文件没有父目录。".to_owned())?;
    super::portable_migration::ensure_no_reparse_ancestors(target_parent)?;
    fs::create_dir_all(target_parent).map_err(|error| format!("创建目标父目录失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(target_parent)?;
    if path_exists(target)? {
        let target_metadata = fs::symlink_metadata(target).map_err(|error| error.to_string())?;
        if !target_metadata.is_file() || is_reparse_point(&target_metadata) {
            return Err(format!("目标已存在非普通文件：{}", target.display()));
        }
        if !files_equal_exact(source, target, cancellation)? {
            return Err(format!(
                "目标同名文件与源文件内容不同，拒绝覆盖：{}",
                target.display()
            ));
        }
        if map_identity(&FileIdentity::from_path(source, false)?) != map_identity(&identity) {
            return Err("源文件在完整性检查期间发生变化；目标副本保留，源文件未移除。".to_owned());
        }
        fs::remove_file(source)
            .map_err(|error| format!("目标副本已确认完整，但移除源文件失败：{error}"))?;
        return Ok(source_metadata.len());
    }
    if FileIdentity::from_path(target_parent, false)?.volume == identity.volume {
        match fs::rename(source, target) {
            Ok(()) => {
                let moved = FileIdentity::from_path(target, false)?;
                if moved.volume != identity.volume || moved.index != identity.index {
                    return Err("同卷重命名后文件身份不匹配；文件保留在目标路径。".to_owned());
                }
                return Ok(identity.size);
            }
            Err(error) if !is_cross_volume_error(&error) => {
                return Err(format!("同卷文件重命名失败：{error}"));
            }
            Err(_) => {}
        }
    }
    if cancellation.is_cancelled() {
        return Err("迁移已取消；当前文件尚未移动。".to_owned());
    }
    copy_file_resumable(
        source,
        target,
        &map_identity(&identity),
        cancellation,
        total_bytes,
        progress,
    )
}

#[cfg(windows)]
fn copy_file_resumable(
    source: &Path,
    target: &Path,
    expected: &CcleanerSoftlinkFileIdentity,
    cancellation: &CancellationToken,
    total_bytes: u64,
    progress: &dyn Fn(CcleanerSoftlinkProgress),
) -> Result<u64, String> {
    let source_size = expected.size;
    let current_source_identity = map_identity(&crate::downloads_review::FileIdentity::from_path(
        source, false,
    )?);
    if current_source_identity != *expected {
        return Err("源文件在迁移前发生变化，请重新分析后再试。".to_owned());
    }
    let partial = partial_file_path(target);
    if path_exists(target)? {
        return Err(format!(
            "提交期间目标文件出现，拒绝覆盖：{}",
            target.display()
        ));
    }
    super::portable_migration::ensure_no_reparse_ancestors(partial.parent().unwrap_or(target))?;
    let partial_exists = path_exists(&partial)?;
    let partial_len = if partial_exists {
        let metadata = fs::symlink_metadata(&partial)
            .map_err(|error| format!("读取迁移半成品失败：{error}"))?;
        if !metadata.is_file() || is_reparse_point(&metadata) || metadata.len() > source_size {
            return Err(format!(
                "迁移半成品路径无效或大于源文件：{}",
                partial.display()
            ));
        }
        metadata.len()
    } else {
        0
    };
    if partial_exists && !file_prefix_matches(source, &partial, partial_len, cancellation)? {
        return Err(format!(
            "迁移半成品与源文件不一致，已保留以供人工复核：{}",
            partial.display()
        ));
    }
    let remaining = source_size.saturating_sub(partial_len);
    let free = super::portable_migration::available_bytes(partial.parent().unwrap_or(target))?;
    let reserve = remaining
        .div_ceil(100)
        .clamp(MIN_SPACE_RESERVE_BYTES, MAX_SPACE_RESERVE_BYTES);
    if free < remaining.saturating_add(reserve) {
        return Err(format!(
            "目标磁盘空间不足，剩余 {free} 字节，复制还需 {remaining} 字节并保留安全余量；半成品已保留。"
        ));
    }
    let expected_identity = expected.clone();
    let mut source_file = File::open(source).map_err(|error| format!("打开源文件失败：{error}"))?;
    let opened_source_identity = identity_from_open_file(&source_file)?;
    if opened_source_identity != expected_identity {
        return Err("打开的源文件与已扫描文件身份不同，拒绝迁移。".to_owned());
    }
    let mut partial_options = OpenOptions::new();
    partial_options.read(true).write(true);
    if !partial_exists {
        partial_options.create_new(true);
    }
    let mut partial_file = partial_options
        .open(&partial)
        .map_err(|error| format!("创建或打开迁移半成品失败：{error}"))?;
    if partial_exists {
        let named_identity = map_identity(&crate::downloads_review::FileIdentity::from_path(
            &partial, false,
        )?);
        if identity_from_open_file(&partial_file)? != named_identity {
            return Err("打开的迁移半成品身份与路径不匹配，拒绝继续写入。".to_owned());
        }
    }
    source_file
        .seek(SeekFrom::Start(partial_len))
        .map_err(|error| format!("定位源文件续传位置失败：{error}"))?;
    partial_file
        .seek(SeekFrom::Start(partial_len))
        .map_err(|error| format!("定位半成品续传位置失败：{error}"))?;
    partial_file
        .set_len(partial_len)
        .map_err(|error| format!("校准半成品长度失败：{error}"))?;
    let mut buffer = vec![0u8; COPY_CHUNK_BYTES];
    let mut copied = partial_len;
    let mut bytes_since_space_check = 0u64;
    loop {
        if cancellation.is_cancelled() {
            partial_file
                .flush()
                .and_then(|_| partial_file.sync_all())
                .map_err(|error| format!("保存可续传半成品失败：{error}"))?;
            return Err(format!("迁移已取消；已复制 {copied} 字节，半成品可续传。"));
        }
        let count = source_file
            .read(&mut buffer)
            .map_err(|error| format!("读取源文件失败，半成品已保留：{error}"))?;
        if count == 0 {
            break;
        }
        if bytes_since_space_check >= SPACE_RECHECK_BYTES {
            let remaining = source_size.saturating_sub(copied);
            let available =
                super::portable_migration::available_bytes(partial.parent().unwrap_or(target))?;
            let reserve = remaining
                .div_ceil(100)
                .clamp(MIN_SPACE_RESERVE_BYTES, MAX_SPACE_RESERVE_BYTES);
            if available < remaining.saturating_add(reserve) {
                partial_file
                    .flush()
                    .and_then(|_| partial_file.sync_all())
                    .map_err(|error| format!("保存迁移半成品失败：{error}"))?;
                return Err(format!(
                    "目标可用空间减少；剩余 {available} 字节，还需 {remaining} 字节，半成品已保留。"
                ));
            }
            bytes_since_space_check = 0;
        }
        partial_file
            .write_all(&buffer[..count])
            .map_err(|error| format!("写入迁移半成品失败；半成品已保留：{error}"))?;
        copied = copied.saturating_add(count as u64);
        bytes_since_space_check = bytes_since_space_check.saturating_add(count as u64);
        report_progress(
            progress,
            CcleanerSoftlinkProgress {
                stage: Some(CcleanerSoftlinkProgressStage::Moving),
                current_path: source.display().to_string(),
                bytes_moved: copied,
                total_bytes: total_bytes.max(source_size),
                message: format!("正在复制文件：{copied}/{source_size} 字节"),
                ..Default::default()
            },
        );
    }
    partial_file
        .flush()
        .and_then(|_| partial_file.sync_all())
        .map_err(|error| format!("同步迁移半成品失败：{error}"))?;
    if identity_from_open_file(&source_file)? != expected_identity
        || map_identity(&crate::downloads_review::FileIdentity::from_path(
            source, false,
        )?) != *expected
    {
        return Err("源文件在复制期间发生变化，源文件和半成品均保留。".to_owned());
    }
    let partial_metadata =
        fs::metadata(&partial).map_err(|error| format!("读取半成品属性失败：{error}"))?;
    if partial_metadata.len() != source_size {
        return Err(format!(
            "迁移半成品长度 {} 与源文件长度 {} 不同，保留以便续传。",
            partial_metadata.len(),
            source_size
        ));
    }
    let source_metadata =
        fs::metadata(source).map_err(|error| format!("读取源文件时间失败：{error}"))?;
    fs::set_permissions(&partial, source_metadata.permissions())
        .map_err(|error| format!("保留源文件权限失败：{error}"))?;
    if let (Ok(accessed), Ok(modified)) = (source_metadata.accessed(), source_metadata.modified()) {
        let times = fs::FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified);
        File::open(&partial)
            .and_then(|file| file.set_times(times))
            .map_err(|error| format!("保留源文件时间失败：{error}"))?;
    }
    partial_file
        .flush()
        .and_then(|_| partial_file.sync_all())
        .map_err(|error| format!("同步已完成的迁移半成品失败：{error}"))?;
    let completed_partial_identity = identity_from_open_file(&partial_file)?;
    if completed_partial_identity.size != source_size {
        return Err("迁移半成品在提交前长度发生变化，源文件和半成品均保留。".to_owned());
    }
    drop(partial_file);
    super::portable_migration::ensure_no_reparse_ancestors(partial.parent().unwrap_or(target))?;
    if path_exists(target)? {
        return Err(format!(
            "提交期间目标文件出现，拒绝覆盖：{}；半成品已保留。",
            target.display()
        ));
    }
    let named_partial_identity = map_identity(&crate::downloads_review::FileIdentity::from_path(
        &partial, false,
    )?);
    if named_partial_identity != completed_partial_identity {
        return Err("提交前迁移半成品路径身份发生变化，源文件和半成品均保留。".to_owned());
    }
    match fs::rename(&partial, target) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(format!(
                "提交目标时发现同名路径，拒绝覆盖：{}；半成品已保留。",
                target.display()
            ));
        }
        Err(error) => {
            return Err(format!(
                "提交已复制半成品失败；数据保留于 {}：{error}",
                partial.display()
            ));
        }
    }
    if map_identity(&crate::downloads_review::FileIdentity::from_path(
        target, false,
    )?) != completed_partial_identity
    {
        return Err("提交后的目标身份与已校验半成品不一致；源文件保留。".to_owned());
    }
    if map_identity(&crate::downloads_review::FileIdentity::from_path(
        source, false,
    )?) != *expected
    {
        return Err("提交目标后发现源文件发生变化；目标副本保留，源文件未移除。".to_owned());
    }
    fs::remove_file(source)
        .map_err(|error| format!("目标副本已提交，但移除源文件失败：{error}"))?;
    Ok(source_size)
}

#[cfg(windows)]
fn files_equal_exact(
    left: &Path,
    right: &Path,
    cancellation: &CancellationToken,
) -> Result<bool, String> {
    use crate::downloads_review::FileIdentity;
    let left_before = FileIdentity::from_path(left, false)?;
    let right_before = FileIdentity::from_path(right, false)?;
    if left_before.size != right_before.size {
        return Ok(false);
    }
    let mut left_file = File::open(left).map_err(|error| format!("打开源文件失败：{error}"))?;
    let mut right_file = File::open(right).map_err(|error| format!("打开目标文件失败：{error}"))?;
    let mut left_buffer = vec![0u8; COPY_CHUNK_BYTES];
    let mut right_buffer = vec![0u8; COPY_CHUNK_BYTES];
    loop {
        if cancellation.is_cancelled() {
            return Err("文件一致性检查已取消，源文件未移除。".to_owned());
        }
        let left_count = left_file
            .read(&mut left_buffer)
            .map_err(|error| error.to_string())?;
        let right_count = right_file
            .read(&mut right_buffer)
            .map_err(|error| error.to_string())?;
        if left_count != right_count || left_buffer[..left_count] != right_buffer[..right_count] {
            return Ok(false);
        }
        if left_count == 0 {
            break;
        }
    }
    Ok(FileIdentity::from_path(left, false)? == left_before
        && FileIdentity::from_path(right, false)? == right_before)
}

#[cfg(windows)]
fn file_prefix_matches(
    source: &Path,
    partial: &Path,
    length: u64,
    cancellation: &CancellationToken,
) -> Result<bool, String> {
    if length == 0 {
        return Ok(true);
    }
    let mut source_file = File::open(source).map_err(|error| format!("打开源文件失败：{error}"))?;
    let mut partial_file =
        File::open(partial).map_err(|error| format!("打开半成品失败：{error}"))?;
    let mut remaining = length;
    let mut source_buffer = vec![0u8; COPY_CHUNK_BYTES];
    let mut partial_buffer = vec![0u8; COPY_CHUNK_BYTES];
    while remaining > 0 {
        if cancellation.is_cancelled() {
            return Err("半成品校验已取消，半成品和源文件均保留。".to_owned());
        }
        let size = remaining.min(COPY_CHUNK_BYTES as u64) as usize;
        let source_count = source_file
            .read(&mut source_buffer[..size])
            .map_err(|error| error.to_string())?;
        let partial_count = partial_file
            .read(&mut partial_buffer[..size])
            .map_err(|error| error.to_string())?;
        if source_count != size
            || partial_count != size
            || source_buffer[..size] != partial_buffer[..size]
        {
            return Ok(false);
        }
        remaining -= size as u64;
    }
    Ok(true)
}

#[cfg(windows)]
fn move_link_entry(
    source: &Path,
    target: &Path,
    source_metadata: &fs::Metadata,
) -> Result<(), String> {
    super::portable_migration::ensure_no_reparse_ancestors(source.parent().unwrap_or(source))?;
    super::portable_migration::ensure_no_reparse_ancestors(target.parent().unwrap_or(target))?;
    if path_exists(target)? {
        return Err(format!("目标中已存在同名链接内容：{}", target.display()));
    }
    match fs::rename(source, target) {
        Ok(()) => return Ok(()),
        Err(error) if !is_cross_volume_error(&error) => {
            return Err(format!("移动链接项失败：{}；{error}", source.display()));
        }
        Err(_) => {}
    }
    let link_target = fs::read_link(source)
        .map_err(|error| format!("读取源链接目标失败：{}；{error}", source.display()))?;
    let source_is_junction =
        is_reparse_point(source_metadata) && !source_metadata.file_type().is_symlink();
    if source_is_junction {
        create_junction(target, &link_target)?;
        if let Err(error) = fs::remove_dir(source) {
            let _ = remove_link_only(target);
            return Err(format!("已重建目标联接，但无法移除原链接：{error}"));
        }
    } else {
        use std::os::windows::fs::MetadataExt;
        let target_is_directory = fs::metadata(source).is_ok_and(|metadata| metadata.is_dir())
            || source_metadata.file_attributes() & 0x10 != 0;
        if target_is_directory {
            std::os::windows::fs::symlink_dir(&link_target, target)
                .map_err(|error| format!("重建目录符号链接失败：{error}"))?;
            if let Err(error) = fs::remove_dir(source) {
                let _ = fs::remove_dir(target);
                return Err(format!("已重建目标符号链接，但无法移除原链接：{error}"));
            }
        } else {
            std::os::windows::fs::symlink_file(&link_target, target)
                .map_err(|error| format!("重建文件符号链接失败：{error}"))?;
            if let Err(error) = fs::remove_file(source) {
                let _ = fs::remove_file(target);
                return Err(format!("已重建目标符号链接，但无法移除原链接：{error}"));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn create_softlink(
    source: &Path,
    target: &Path,
    mode: CcleanerSoftlinkMode,
    source_kind: CcleanerSoftlinkSourceKind,
) -> Result<(), String> {
    if path_exists(source)? {
        return Err(format!(
            "原路径已被占用，拒绝覆盖或创建链接：{}",
            source.display()
        ));
    }
    if !path_exists(target)? {
        return Err(format!("迁移目标不存在：{}", target.display()));
    }
    let target_metadata = fs::symlink_metadata(target).map_err(|error| error.to_string())?;
    if is_reparse_point(&target_metadata)
        || match source_kind {
            CcleanerSoftlinkSourceKind::Directory => !target_metadata.is_dir(),
            CcleanerSoftlinkSourceKind::File => !target_metadata.is_file(),
        }
    {
        return Err("迁移目标已变化或不是预期的普通文件/目录。".to_owned());
    }
    super::portable_migration::ensure_no_reparse_ancestors(source.parent().unwrap_or(source))?;
    super::portable_migration::ensure_no_reparse_ancestors(target)?;
    let create_result = match mode {
        CcleanerSoftlinkMode::Junction if source_kind == CcleanerSoftlinkSourceKind::Directory => {
            create_junction(source, target)
        }
        CcleanerSoftlinkMode::Junction => Err("目录联接只支持文件夹。".to_owned()),
        CcleanerSoftlinkMode::Symlink if source_kind == CcleanerSoftlinkSourceKind::Directory => {
            std::os::windows::fs::symlink_dir(target, source).map_err(|error| error.to_string())
        }
        CcleanerSoftlinkMode::Symlink => {
            std::os::windows::fs::symlink_file(target, source).map_err(|error| error.to_string())
        }
    };
    if let Err(error) = create_result {
        if link_points_to_target(source, target) {
            let _ = remove_link_only(source);
        }
        return Err(format!(
            "创建链接失败：{error}；迁移内容仍保留在目标目录，可重新分析后继续。"
        ));
    }
    if !link_points_to_target(source, target) {
        let _ = remove_link_only(source);
        return Err("链接创建后未能验证其目标；迁移内容仍保留在目标目录。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    let unsafe_chars = ['"', '%', '!', '&', '|', '<', '>', '^', '(', ')', '\n', '\r'];
    for path in [link, target] {
        if path
            .to_string_lossy()
            .chars()
            .any(|character| unsafe_chars.contains(&character))
        {
            return Err("路径含有 cmd 元字符，无法安全创建 Junction。".to_owned());
        }
    }
    let executable = Path::new("cmd.exe");
    let output = crate::run_hidden_output(
        std::process::Command::new(executable)
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target),
        executable,
    )
    .map_err(|error| format!("启动 mklink 失败：{error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

#[cfg(windows)]
fn remove_link_only(path: &Path) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("读取待移除链接失败：{error}"))?;
    if !is_reparse_point(&metadata) {
        return Err("目标路径已不是重解析链接，拒绝删除。".to_owned());
    }
    if metadata.is_dir() {
        fs::remove_dir(path).map_err(|error| format!("移除目录链接失败：{error}"))
    } else {
        fs::remove_file(path).map_err(|error| format!("移除文件链接失败：{error}"))
    }
}

#[cfg(windows)]
fn link_points_to_target(source: &Path, target: &Path) -> bool {
    let source_metadata = match fs::symlink_metadata(source) {
        Ok(metadata) if is_reparse_point(&metadata) => metadata,
        _ => return false,
    };
    let _ = source_metadata;
    match (fs::canonicalize(source), fs::canonicalize(target)) {
        (Ok(source), Ok(target)) => source == target,
        _ => false,
    }
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(windows)]
fn protected_softlink_path(path: &Path) -> bool {
    protected_softlink_path_with_roots(path, &protected_softlink_roots())
}

#[cfg(windows)]
fn protected_softlink_path_with_roots(path: &Path, protected_roots: &[String]) -> bool {
    let normalized = normalize_windows_path(&path.to_string_lossy());
    if protected_roots
        .iter()
        .any(|root| path_is_same_or_child(&normalized, root))
    {
        return true;
    }
    let leaf_protected = [
        "$recycle.bin",
        "system volume information",
        "config.msi",
        "boot",
        "recovery",
    ];
    path.components().any(|component| {
        component
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case("$Recycle.Bin")
            || leaf_protected.iter().any(|name| {
                component
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(name)
            })
    })
}

#[cfg(windows)]
fn softlink_paths_touch_protected_roots(
    source: &Path,
    target: &Path,
    protected_roots: &[String],
) -> bool {
    protected_softlink_path_with_roots(source, protected_roots)
        || protected_softlink_path_with_roots(target, protected_roots)
}

#[cfg(windows)]
fn ensure_undo_paths_not_protected(source: &Path, target: &Path) -> Result<(), String> {
    if softlink_paths_touch_protected_roots(source, target, &protected_softlink_roots()) {
        return Err("历史记录涉及受保护的 Windows 系统或程序路径，已阻止撤销。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn protected_softlink_roots() -> Vec<String> {
    let mut protected = Vec::<String>::new();
    for name in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Some(value) = std::env::var_os(name) {
            protected.push(normalize_windows_path(&value.to_string_lossy()));
        }
    }
    if let Some(windows) = std::env::var_os("windir").or_else(|| std::env::var_os("SystemRoot")) {
        let root = PathBuf::from(windows);
        protected.push(normalize_windows_path(&root.to_string_lossy()));
        for relative in ["System32", "SysWOW64", "WinSxS", "Installer"] {
            protected.push(normalize_windows_path(
                &root.join(relative).to_string_lossy(),
            ));
        }
    }
    protected
}

#[cfg(windows)]
fn path_is_same_or_child(path: &str, root: &str) -> bool {
    let path = normalize_windows_path(path);
    let root = normalize_windows_path(root);
    path == root || path.starts_with(&(root.trim_end_matches('\\').to_owned() + "\\"))
}

#[cfg(windows)]
fn symlink_permission() -> (bool, String) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return (true, "已具备管理员权限".to_owned());
    }
    let key = "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AppModelUnlock"
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let value_name = "AllowDevelopmentWithoutDevLicense"
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut value = 0u32;
    let mut byte_count = std::mem::size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key.as_ptr()),
            PCWSTR::from_raw(value_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut value as *mut u32).cast()),
            Some(&mut byte_count),
        )
    };
    if result.0 == 0 && value == 1 {
        (true, "已开启 Windows 开发者模式".to_owned())
    } else {
        (false, "需要管理员权限或开启 Windows 开发者模式".to_owned())
    }
}

#[cfg(windows)]
fn map_identity(identity: &crate::downloads_review::FileIdentity) -> CcleanerSoftlinkFileIdentity {
    CcleanerSoftlinkFileIdentity {
        volume: identity.volume,
        index: identity.index,
        size: identity.size,
        modified: identity.modified,
        created: identity.created,
    }
}

#[cfg(windows)]
fn identity_from_open_file(file: &File) -> Result<CcleanerSoftlinkFileIdentity, String> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let handle = HANDLE(file.as_raw_handle() as isize);
    if !unsafe { GetFileInformationByHandle(handle, &mut info) }.as_bool() {
        return Err(format!(
            "读取已打开源文件身份失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    if info.dwFileAttributes & 0x400 != 0 {
        return Err("已打开的源文件变成重解析点，拒绝继续。".to_owned());
    }
    Ok(CcleanerSoftlinkFileIdentity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
            | u64::from(info.ftLastWriteTime.dwLowDateTime),
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    })
}

#[cfg(windows)]
fn report_migration_progress(
    progress: &dyn Fn(CcleanerSoftlinkProgress),
    completed_items: usize,
    total_items: usize,
    path: &Path,
    bytes_moved: u64,
    total_bytes: u64,
) {
    report_progress(
        progress,
        CcleanerSoftlinkProgress {
            stage: Some(CcleanerSoftlinkProgressStage::Moving),
            completed_items,
            total_items,
            current_path: path.display().to_string(),
            bytes_moved,
            total_bytes,
            message: format!("已迁移 {completed_items} 项"),
        },
    );
}

fn report_progress(progress: &dyn Fn(CcleanerSoftlinkProgress), value: CcleanerSoftlinkProgress) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| progress(value)));
}

fn report_recommendation_progress(
    progress: &dyn Fn(CcleanerSoftlinkRecommendationProgress),
    value: CcleanerSoftlinkRecommendationProgress,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| progress(value)));
}

#[cfg(windows)]
fn add_scan_error(errors: &mut Vec<String>, error: String) {
    if errors.len() < 20 {
        errors.push(error);
    }
}

#[cfg(windows)]
fn normalized_absolute_path(value: &str) -> Result<PathBuf, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("路径不能为空。".to_owned());
    }
    let expanded = expand_windows_variables(value);
    let path = PathBuf::from(expanded);
    if !path.is_absolute() {
        return Err("源路径和目标目录必须是绝对路径。".to_owned());
    }
    let absolute = std::path::absolute(path).map_err(|error| format!("规范化路径失败：{error}"))?;
    let metadata = match fs::symlink_metadata(&absolute) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("读取路径属性失败：{error}")),
    };
    if metadata.as_ref().is_some_and(is_reparse_point) {
        let Some(parent) = absolute.parent() else {
            return Ok(absolute);
        };
        super::portable_migration::ensure_no_reparse_ancestors(parent)?;
        let canonical_parent = parent.canonicalize().ok();
        return Ok(preserve_leaf_after_parent_canonicalization(
            absolute,
            canonical_parent.as_deref(),
        ));
    }
    super::portable_migration::ensure_no_reparse_ancestors(&absolute)?;
    if let Ok(canonical) = absolute.canonicalize() {
        return Ok(canonical);
    }
    let Some(parent) = absolute.parent() else {
        return Ok(absolute);
    };
    let canonical_parent = parent.canonicalize().ok();
    Ok(preserve_leaf_after_parent_canonicalization(
        absolute,
        canonical_parent.as_deref(),
    ))
}

#[cfg(windows)]
fn preserve_leaf_after_parent_canonicalization(
    absolute: PathBuf,
    canonical_parent: Option<&Path>,
) -> PathBuf {
    let (Some(parent), Some(file_name)) = (canonical_parent, absolute.file_name()) else {
        return absolute;
    };
    parent.join(file_name)
}

#[cfg(windows)]
fn is_volume_root(path: &Path) -> bool {
    use std::path::Component;
    path.is_absolute()
        && !path
            .components()
            .any(|component| matches!(component, Component::Normal(_)))
}

#[cfg(windows)]
fn expand_windows_variables(value: &str) -> String {
    let mut expanded = String::new();
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        expanded.push_str(&rest[..start]);
        let Some(end_relative) = rest[start + 1..].find('%') else {
            expanded.push_str(&rest[start..]);
            return expanded;
        };
        let end = start + 1 + end_relative;
        let name = &rest[start + 1..end];
        if name.is_empty() {
            expanded.push('%');
            rest = &rest[start + 1..];
            continue;
        }
        if let Some(replacement) = std::env::var_os(name) {
            expanded.push_str(&replacement.to_string_lossy());
        } else {
            expanded.push_str(&rest[start..=end]);
        }
        rest = &rest[end + 1..];
    }
    expanded.push_str(rest);
    expanded
}

#[cfg(windows)]
fn partial_file_path(target: &Path) -> PathBuf {
    let parent = target.parent().unwrap_or(target);
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    parent.join(format!(".{name}{PARTIAL_SUFFIX}"))
}

#[cfg(windows)]
fn path_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("检查路径失败：{}；{error}", path.display())),
    }
}

#[cfg(windows)]
fn is_cross_volume_error(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(17)
}

#[cfg(windows)]
fn metadata_len_or_tree_size(path: &Path, cancellation: &CancellationToken) -> Result<u64, String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("读取路径属性失败：{error}"))?;
    if metadata.is_file() && !is_reparse_point(&metadata) {
        return Ok(metadata.len());
    }
    if metadata.is_dir() && !is_reparse_point(&metadata) {
        return scan_tree_size(path, cancellation, &|_| {}).map(|(size, _)| size);
    }
    Err("路径不是普通文件或目录。".to_owned())
}

#[cfg(windows)]
fn operation_result(
    succeeded: bool,
    cancelled: bool,
    source: &Path,
    target: &Path,
    message: &str,
) -> CcleanerSoftlinkOperationResult {
    CcleanerSoftlinkOperationResult {
        succeeded,
        cancelled,
        source: source.to_string_lossy().into_owned(),
        target: target.to_string_lossy().into_owned(),
        message: message.to_owned(),
    }
}

#[cfg(windows)]
fn cancelled_result(
    analysis: &CcleanerSoftlinkAnalysis,
    message: &str,
) -> CcleanerSoftlinkOperationResult {
    CcleanerSoftlinkOperationResult {
        succeeded: false,
        cancelled: true,
        source: analysis.source.clone(),
        target: analysis.target.clone(),
        message: message.to_owned(),
    }
}

#[cfg(windows)]
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(not(windows))]
fn unix_now() -> u64 {
    0
}

#[cfg(windows)]
#[derive(Clone, Debug, Deserialize, Serialize)]
struct JournalPayload {
    version: u32,
    entries: HashMap<String, CcleanerSoftlinkJournalEntry>,
}

#[cfg(windows)]
fn history_lock() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    HISTORY_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "迁移历史锁已损坏。".to_owned())
}

#[cfg(windows)]
fn journal_lock() -> Result<std::sync::MutexGuard<'static, ()>, String> {
    JOURNAL_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "迁移断点锁已损坏。".to_owned())
}

#[cfg(windows)]
fn load_history() -> Result<Vec<CcleanerSoftlinkHistoryRecord>, String> {
    let _guard = history_lock()?;
    let path = runtime_config_dir()?.join(HISTORY_FILE);
    let bytes = read_small_regular_file(&path, MAX_HISTORY_BYTES)?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let history: Vec<CcleanerSoftlinkHistoryRecord> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析软链接历史失败，原文件未更改：{error}"))?;
    Ok(history
        .into_iter()
        .rev()
        .take(HISTORY_LIMIT)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect())
}

#[cfg(windows)]
fn append_history(source: &str, target: &str, mode: CcleanerSoftlinkMode) -> Result<(), String> {
    let _guard = history_lock()?;
    let path = runtime_config_dir()?.join(HISTORY_FILE);
    let bytes = read_small_regular_file(&path, MAX_HISTORY_BYTES)?;
    let mut history: Vec<CcleanerSoftlinkHistoryRecord> = if bytes.is_empty() {
        Vec::new()
    } else {
        serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析软链接历史失败，未追加新记录：{error}"))?
    };
    history.push(CcleanerSoftlinkHistoryRecord {
        source: source.to_owned(),
        target: target.to_owned(),
        mode,
        time: local_timestamp(),
    });
    if history.len() > HISTORY_LIMIT {
        history.drain(0..history.len() - HISTORY_LIMIT);
    }
    atomic_write_json(&path, &history, MAX_HISTORY_BYTES)
}

#[cfg(windows)]
fn remove_history(source: &str, target: &str, mode: CcleanerSoftlinkMode) -> Result<(), String> {
    let _guard = history_lock()?;
    let path = runtime_config_dir()?.join(HISTORY_FILE);
    let bytes = read_small_regular_file(&path, MAX_HISTORY_BYTES)?;
    if bytes.is_empty() {
        return Ok(());
    }
    let mut history: Vec<CcleanerSoftlinkHistoryRecord> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析软链接历史失败，原文件未更改：{error}"))?;
    history.retain(|record| {
        normalize_windows_path(&record.source) != normalize_windows_path(source)
            || normalize_windows_path(&record.target) != normalize_windows_path(target)
            || record.mode != mode
    });
    atomic_write_json(&path, &history, MAX_HISTORY_BYTES)
}

#[cfg(windows)]
fn read_journal_entry(
    source: &Path,
    target: &Path,
    mode: CcleanerSoftlinkMode,
) -> Result<Option<CcleanerSoftlinkJournalEntry>, String> {
    let _guard = journal_lock()?;
    let entries = load_journal_entries()?;
    Ok(entries.get(&journal_key(source, target, mode)?).cloned())
}

#[cfg(windows)]
fn upsert_journal_entry(
    source: &Path,
    target: &Path,
    mode: CcleanerSoftlinkMode,
    source_kind: CcleanerSoftlinkSourceKind,
    state: CcleanerSoftlinkOperationState,
) -> Result<(), String> {
    let _guard = journal_lock()?;
    let mut entries = load_journal_entries()?;
    let key = journal_key(source, target, mode)?;
    if !entries.contains_key(&key) && entries.len() >= MAX_JOURNAL_ENTRIES {
        return Err("迁移断点数量达到安全上限，未开始新的文件操作。".to_owned());
    }
    entries.insert(
        key,
        CcleanerSoftlinkJournalEntry {
            source: source.to_string_lossy().into_owned(),
            target: target.to_string_lossy().into_owned(),
            mode,
            source_kind,
            state,
            updated_at: local_timestamp(),
        },
    );
    save_journal_entries(&entries)
}

#[cfg(windows)]
fn clear_journal_entry(
    source: &Path,
    target: &Path,
    mode: CcleanerSoftlinkMode,
) -> Result<(), String> {
    let _guard = journal_lock()?;
    let mut entries = load_journal_entries()?;
    entries.remove(&journal_key(source, target, mode)?);
    save_journal_entries(&entries)
}

#[cfg(windows)]
fn load_journal_entries() -> Result<HashMap<String, CcleanerSoftlinkJournalEntry>, String> {
    let path = runtime_config_dir()?.join(JOURNAL_FILE);
    let bytes = read_small_regular_file(&path, MAX_JOURNAL_BYTES)?;
    if bytes.is_empty() {
        return Ok(HashMap::new());
    }
    let payload: JournalPayload = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析迁移断点失败，未覆盖旧断点：{error}"))?;
    if payload.version != JOURNAL_VERSION {
        return Err("迁移断点版本不受支持，未覆盖旧断点。".to_owned());
    }
    Ok(payload.entries)
}

#[cfg(windows)]
fn save_journal_entries(
    entries: &HashMap<String, CcleanerSoftlinkJournalEntry>,
) -> Result<(), String> {
    let payload = JournalPayload {
        version: JOURNAL_VERSION,
        entries: entries.clone(),
    };
    let path = runtime_config_dir()?.join(JOURNAL_FILE);
    atomic_write_json(&path, &payload, MAX_JOURNAL_BYTES)
}

#[cfg(windows)]
fn journal_key(source: &Path, target: &Path, mode: CcleanerSoftlinkMode) -> Result<String, String> {
    let raw = format!(
        "{}\0{}\0{}",
        normalize_windows_path(&source.to_string_lossy()),
        normalize_windows_path(&target.to_string_lossy()),
        mode.as_str()
    );
    crate::sha256::sha256_bytes(raw.as_bytes())
        .map_err(|error| format!("生成迁移断点编号失败：{error}"))
}

#[cfg(windows)]
fn read_small_regular_file(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("检查配置文件失败：{error}")),
    };
    if !metadata.is_file() || is_reparse_point(&metadata) || metadata.len() > limit {
        return Err(format!(
            "配置文件不是普通文件或超过 {limit} 字节：{}",
            path.display()
        ));
    }
    super::portable_migration::ensure_no_reparse_ancestors(path)?;
    fs::read(path).map_err(|error| format!("读取配置文件失败：{}；{error}", path.display()))
}

#[cfg(windows)]
fn atomic_write_json(path: &Path, value: &impl Serialize, limit: u64) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|error| format!("序列化配置失败：{error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("配置文件超过 {limit} 字节上限，未写入。"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| "配置文件缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建配置目录失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(parent)?;
    let temporary = parent.join(format!(
        ".softlink-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("创建配置临时文件失败：{error}"))?;
    if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&temporary);
        return Err(format!("写入配置临时文件失败：{error}"));
    }
    drop(file);
    super::portable_migration::ensure_no_reparse_ancestors(path)?;
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if !moved.as_bool() {
        let error = std::io::Error::last_os_error();
        let _ = fs::remove_file(&temporary);
        return Err(format!("原子发布配置文件失败，旧文件保持不变：{error}"));
    }
    Ok(())
}

#[cfg(windows)]
fn runtime_config_dir() -> Result<PathBuf, String> {
    let executable_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .ok_or_else(|| "无法定位 AntiDefender 程序目录。".to_owned())?;
    let locator = executable_directory.join("cdisk_cleaner_bootstrap.json");
    let config_dir = match read_small_regular_file(&locator, 64 * 1024) {
        Ok(bytes) if !bytes.is_empty() => {
            let locator: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|error| format!("解析 C Cleaner Plus 配置目录定位文件失败：{error}"))?;
            locator
                .get("config_dir")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(expand_windows_variables)
                .map(PathBuf::from)
                .unwrap_or_else(|| executable_directory.join("configs"))
        }
        Ok(_) => executable_directory.join("configs"),
        Err(error) => match fs::symlink_metadata(&locator) {
            Err(metadata_error) if metadata_error.kind() == std::io::ErrorKind::NotFound => {
                executable_directory.join("configs")
            }
            _ => return Err(error),
        },
    };
    if !config_dir.is_absolute() {
        return Err("C Cleaner Plus 运行时配置目录必须是绝对路径。".to_owned());
    }
    super::portable_migration::ensure_no_reparse_ancestors(&config_dir)?;
    Ok(config_dir)
}

#[cfg(windows)]
fn local_timestamp() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        explain_candidate, is_cross_volume_error, is_volume_root, partial_file_path,
        path_is_same_or_child, preserve_leaf_after_parent_canonicalization,
        protected_softlink_path, softlink_paths_touch_protected_roots,
    };
    use std::path::Path;

    #[test]
    fn partial_path_matches_frozen_tool_suffix_without_touching_disk() {
        assert_eq!(
            partial_file_path(Path::new(r"D:\Data\cache.bin")),
            Path::new(r"D:\Data\.cache.bin.c_cleaner_plus.partial")
        );
    }

    #[test]
    fn volume_root_detection_rejects_only_drive_roots_without_io() {
        assert!(is_volume_root(Path::new(r"C:\")));
        assert!(is_volume_root(Path::new(r"d:/")));
        assert!(is_volume_root(Path::new(r"\\?\C:\")));
        assert!(is_volume_root(Path::new(r"\\server\share\")));
        assert!(!is_volume_root(Path::new(r"C:\Data")));
        assert!(!is_volume_root(Path::new(r"\\server\share\Data")));
    }

    #[test]
    fn recommendation_reason_prefers_specific_cache_and_model_hints() {
        assert_eq!(
            explain_candidate("ChromeCache"),
            "缓存或日志目录，通常适合迁移"
        );
        assert_eq!(
            explain_candidate("models"),
            "模型目录体积通常较大，迁移收益明显"
        );
        assert_eq!(
            explain_candidate("unknown"),
            "目录体积较大，适合作为迁移候选项"
        );
    }

    #[test]
    fn protected_root_comparison_uses_path_segment_boundaries() {
        assert!(path_is_same_or_child(r"c:\windows\system32", r"C:\Windows"));
        assert!(!path_is_same_or_child(r"C:\Windows-old", r"C:\Windows"));
    }

    #[test]
    fn undo_rejects_protected_source_or_target_paths_without_filesystem_access() {
        let protected_roots = vec![r"D:\Windows".to_owned(), r"D:\Program Files".to_owned()];
        assert!(softlink_paths_touch_protected_roots(
            Path::new(r"D:\Windows\System32\cache"),
            Path::new(r"E:\Data\cache"),
            &protected_roots,
        ));
        assert!(softlink_paths_touch_protected_roots(
            Path::new(r"E:\Data\cache"),
            Path::new(r"D:\Program Files\Vendor\cache"),
            &protected_roots,
        ));
        assert!(!softlink_paths_touch_protected_roots(
            Path::new(r"D:\Windows-old\cache"),
            Path::new(r"E:\Data\cache"),
            &protected_roots,
        ));
    }

    #[test]
    fn path_normalization_preserves_the_selected_reparse_leaf() {
        let absolute = Path::new(r"C:\selected\cache").to_path_buf();
        let canonical_parent = Path::new(r"D:\real");
        assert_eq!(
            preserve_leaf_after_parent_canonicalization(absolute, Some(canonical_parent)),
            Path::new(r"D:\real\cache").to_path_buf()
        );
    }

    #[test]
    fn cross_volume_error_detection_is_specific() {
        assert!(is_cross_volume_error(&std::io::Error::from_raw_os_error(
            17
        )));
        assert!(!is_cross_volume_error(&std::io::Error::from_raw_os_error(
            5
        )));
    }

    #[test]
    fn protected_destination_from_environment_is_rejected_without_io() {
        let windows_root = std::env::var_os("windir").or_else(|| std::env::var_os("SystemRoot"));
        if let Some(root) = windows_root {
            assert!(protected_softlink_path(&Path::new(&root).join("System32")));
        }
    }
}
