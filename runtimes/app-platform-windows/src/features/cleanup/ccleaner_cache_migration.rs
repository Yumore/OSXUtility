use app_core::cancellation::CancellationToken;
use app_core::ccleaner_cache_migration::{
    authorize_ccleaner_cache_migration, build_ccleaner_cache_migration_target,
    ccleaner_cache_presets, validate_ccleaner_cache_migration_paths, CcleanerCacheCandidate,
    CcleanerCacheCandidateStatus, CcleanerCacheMigrationItemResult, CcleanerCacheMigrationProgress,
    CcleanerCacheMigrationProvider, CcleanerCacheMigrationRequest, CcleanerCacheMigrationResult,
    CcleanerCacheMigrationStatus, CcleanerCachePreset, CcleanerCacheScanProgress,
    CcleanerCacheScanResult,
};
use app_core::ccleaner_softlink::{
    CcleanerSoftlinkMode, CcleanerSoftlinkProgress, CcleanerSoftlinkProvider,
    CCLEANER_SOFTLINK_MOVE_CONFIRMATION,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_DIRECTORY_ENTRIES: usize = 200_000;
const MAX_TREE_DEPTH: usize = 256;

/// Dedicated cache-preset scanner and batch coordinator. Actual data movement is delegated to
/// the existing C Cleaner soft-link provider, which owns the journal, verification, and rollback
/// safeguards for each individual item.
pub struct WindowsCcleanerCacheMigration {
    softlink: Arc<dyn CcleanerSoftlinkProvider>,
}

impl WindowsCcleanerCacheMigration {
    pub fn new(softlink: Arc<dyn CcleanerSoftlinkProvider>) -> Self {
        Self { softlink }
    }
}

impl CcleanerCacheMigrationProvider for WindowsCcleanerCacheMigration {
    fn presets(&self) -> Vec<CcleanerCachePreset> {
        ccleaner_cache_presets()
    }

    fn scan(
        &self,
        category: Option<&str>,
        min_size_bytes: u64,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerCacheScanProgress),
    ) -> Result<CcleanerCacheScanResult, String> {
        #[cfg(windows)]
        {
            scan_cache_presets(category, min_size_bytes, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (category, min_size_bytes, cancellation, progress);
            Err("常用缓存迁移目前仅支持 Windows。".to_owned())
        }
    }

    fn migrate_batch(
        &self,
        request: &CcleanerCacheMigrationRequest,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerCacheMigrationProgress),
    ) -> Result<CcleanerCacheMigrationResult, String> {
        #[cfg(windows)]
        {
            migrate_cache_presets_batch(&self.softlink, request, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, cancellation, progress);
            Err("常用缓存迁移目前仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn scan_cache_presets(
    category: Option<&str>,
    min_size_bytes: u64,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerCacheScanProgress),
) -> Result<CcleanerCacheScanResult, String> {
    let presets = ccleaner_cache_presets();
    let selected = presets
        .into_iter()
        .filter(|preset| match category {
            Some(selected) => preset.category == selected,
            None => true,
        })
        .collect::<Vec<_>>();
    let total = selected.len();
    let mut candidates = Vec::new();
    let mut seen_paths = BTreeSet::new();
    let mut cancelled = false;
    for (index, preset) in selected.iter().enumerate() {
        if cancellation.is_cancelled() {
            cancelled = true;
            break;
        }
        let Some(path) = expand_preset_path(&preset.template_path)? else {
            report_scan_progress(
                progress,
                index + 1,
                total,
                &preset.template_path,
                "环境目录不可用，已跳过该预设。",
            );
            continue;
        };
        let key = path
            .to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase();
        if !seen_paths.insert(key) {
            report_scan_progress(
                progress,
                index + 1,
                total,
                &path.to_string_lossy(),
                "与前一预设路径重复，已跳过。",
            );
            continue;
        }
        match scan_one_preset(preset, &path, min_size_bytes, cancellation) {
            Ok(Some(candidate)) => candidates.push(candidate),
            Ok(None) => {}
            Err(error) => {
                if cancellation.is_cancelled() {
                    cancelled = true;
                    break;
                }
                candidates.push(CcleanerCacheCandidate {
                    preset_id: preset.id.clone(),
                    category: preset.category.clone(),
                    name: preset.name.clone(),
                    path: path.to_string_lossy().into_owned(),
                    reason: preset.reason.clone(),
                    size_bytes: 0,
                    is_directory: true,
                    status: CcleanerCacheCandidateStatus::EstimateFailed,
                    status_message: error,
                });
            }
        }
        report_scan_progress(
            progress,
            index + 1,
            total,
            &path.to_string_lossy(),
            &format!("已检查 {}/{} 个缓存预设。", index + 1, total),
        );
    }
    candidates.sort_by(|left, right| {
        right
            .size_bytes
            .cmp(&left.size_bytes)
            .then_with(|| left.category.cmp(&right.category))
            .then_with(|| left.name.cmp(&right.name))
    });
    let total_size = candidates
        .iter()
        .filter(|item| item.status != CcleanerCacheCandidateStatus::AlreadyLinked)
        .map(|item| item.size_bytes)
        .fold(0u64, u64::saturating_add);
    let summary = if cancelled {
        format!("已取消，已列出 {} 个缓存候选项。", candidates.len())
    } else if candidates.is_empty() {
        "未找到符合条件的常用缓存目录。".to_owned()
    } else {
        format!(
            "已找到 {} 个缓存候选项，合计约 {}。",
            candidates.len(),
            format_size(total_size)
        )
    };
    Ok(CcleanerCacheScanResult {
        candidates,
        summary,
        cancelled,
    })
}

#[cfg(windows)]
fn scan_one_preset(
    preset: &CcleanerCachePreset,
    path: &Path,
    min_size_bytes: u64,
    cancellation: &CancellationToken,
) -> Result<Option<CcleanerCacheCandidate>, String> {
    use std::os::windows::fs::MetadataExt;

    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Ok(None),
    };
    if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 {
        let candidate = CcleanerCacheCandidate {
            preset_id: preset.id.clone(),
            category: preset.category.clone(),
            name: preset.name.clone(),
            path: path.to_string_lossy().into_owned(),
            reason: preset.reason.clone(),
            size_bytes: 0,
            is_directory: metadata.is_dir(),
            status: CcleanerCacheCandidateStatus::AlreadyLinked,
            status_message: "源路径已经是符号链接、目录联接或其他重解析点。".to_owned(),
        };
        if min_size_bytes > 0 {
            return Ok(None);
        }
        return Ok(Some(candidate));
    }
    if !metadata.is_dir() && !metadata.is_file() {
        return Ok(None);
    }
    super::portable_migration::ensure_no_reparse_ancestors(path)?;
    let source = path
        .canonicalize()
        .map_err(|error| format!("规范化预设路径失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(&source)?;
    if is_protected_system_path(&source) {
        if min_size_bytes > 0 {
            return Ok(None);
        }
        return Ok(Some(CcleanerCacheCandidate {
            preset_id: preset.id.clone(),
            category: preset.category.clone(),
            name: preset.name.clone(),
            path: source.to_string_lossy().into_owned(),
            reason: preset.reason.clone(),
            size_bytes: 0,
            is_directory: metadata.is_dir(),
            status: CcleanerCacheCandidateStatus::EstimateFailed,
            status_message: "预设路径指向受保护的 Windows 系统或程序目录，已阻止扫描。".to_owned(),
        }));
    }

    let mut size_bytes = 0u64;
    let mut errors = 0usize;
    if metadata.is_dir() {
        let mut stack = vec![(source.to_path_buf(), 0usize)];
        let mut visited = 0usize;
        while let Some((directory, depth)) = stack.pop() {
            if cancellation.is_cancelled() {
                return Err("缓存扫描已取消。".to_owned());
            }
            if depth > MAX_TREE_DEPTH {
                errors += 1;
                break;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => {
                    errors += 1;
                    continue;
                }
            };
            for entry in entries {
                if cancellation.is_cancelled() {
                    return Err("缓存扫描已取消。".to_owned());
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => {
                        errors += 1;
                        continue;
                    }
                };
                visited += 1;
                if visited > MAX_DIRECTORY_ENTRIES {
                    errors += 1;
                    stack.clear();
                    break;
                }
                let child_path = entry.path();
                let child = match fs::symlink_metadata(&child_path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        errors += 1;
                        continue;
                    }
                };
                if child.file_type().is_symlink() || child.file_attributes() & 0x400 != 0 {
                    continue;
                }
                if child.is_dir() {
                    stack.push((child_path, depth + 1));
                } else if child.is_file() {
                    size_bytes = size_bytes.saturating_add(child.len());
                } else {
                    errors += 1;
                }
            }
        }
    } else {
        size_bytes = metadata.len();
    }
    if size_bytes < min_size_bytes {
        return Ok(None);
    }
    let status = if errors == 0 {
        CcleanerCacheCandidateStatus::Migratable
    } else {
        CcleanerCacheCandidateStatus::Incomplete
    };
    Ok(Some(CcleanerCacheCandidate {
        preset_id: preset.id.clone(),
        category: preset.category.clone(),
        name: preset.name.clone(),
        path: source.to_string_lossy().into_owned(),
        reason: preset.reason.clone(),
        size_bytes,
        is_directory: metadata.is_dir(),
        status,
        status_message: if errors == 0 {
            "可迁移。".to_owned()
        } else {
            format!("读取目录时有 {errors} 处失败或超过扫描预算，已禁止迁移。")
        },
    }))
}

#[cfg(windows)]
fn migrate_cache_presets_batch(
    softlink: &Arc<dyn CcleanerSoftlinkProvider>,
    request: &CcleanerCacheMigrationRequest,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerCacheMigrationProgress),
) -> Result<CcleanerCacheMigrationResult, String> {
    authorize_ccleaner_cache_migration(request)?;
    let destination_root = normalized_existing_directory(&request.destination_root)?;
    super::portable_migration::ensure_no_reparse_ancestors(&destination_root)?;
    if is_protected_system_path(&destination_root) {
        return Err("目标根目录属于受保护的 Windows 系统或程序目录，已停止迁移。".to_owned());
    }
    let presets = ccleaner_cache_presets();
    let mut target_keys = BTreeSet::new();
    let total = request.preset_ids.len();
    let mut items = Vec::with_capacity(total);
    let mut cancelled = false;

    for (index, preset_id) in request.preset_ids.iter().enumerate() {
        if cancellation.is_cancelled() {
            cancelled = true;
            break;
        }
        report_migration_progress(
            progress,
            index,
            total,
            preset_id,
            preset_id,
            &format!("正在校验第 {}/{} 项。", index + 1, total),
        );
        let Some(preset) = presets.iter().find(|preset| &preset.id == preset_id) else {
            items.push(result_stub(
                preset_id,
                "未知缓存项",
                "",
                "",
                CcleanerCacheMigrationStatus::Skipped,
                "缓存预设不存在。",
            ));
            continue;
        };
        let candidate_path = match expand_preset_path(&preset.template_path)? {
            Some(path) => path,
            None => {
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    "",
                    "",
                    CcleanerCacheMigrationStatus::Failed,
                    "无法展开缓存预设中的用户目录。",
                ));
                continue;
            }
        };
        let candidate = match scan_one_preset(preset, &candidate_path, 0, cancellation) {
            Ok(Some(candidate)) => candidate,
            Ok(None) => {
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &candidate_path.to_string_lossy(),
                    "",
                    CcleanerCacheMigrationStatus::Failed,
                    "源路径已不存在或无法读取，请重新扫描。",
                ));
                continue;
            }
            Err(error) => {
                if cancellation.is_cancelled() {
                    cancelled = true;
                    break;
                }
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &candidate_path.to_string_lossy(),
                    "",
                    CcleanerCacheMigrationStatus::Failed,
                    &error,
                ));
                continue;
            }
        };
        let source = candidate.path.clone();
        let target = match build_ccleaner_cache_migration_target(
            &source,
            &destination_root.to_string_lossy(),
        ) {
            Some(target) => target,
            None => {
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &source,
                    "",
                    CcleanerCacheMigrationStatus::Failed,
                    "无法计算安全的目录镜像目标。",
                ));
                continue;
            }
        };
        let target_key = target.to_lowercase();
        if !target_keys.insert(target_key) {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Failed,
                "批量选择中出现重复目标路径。",
            ));
            continue;
        }
        if let Err(error) = validate_ccleaner_cache_migration_paths(
            &source,
            &destination_root.to_string_lossy(),
            &target,
        ) {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Failed,
                &error,
            ));
            continue;
        }
        if candidate.status != CcleanerCacheCandidateStatus::Migratable {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Skipped,
                &candidate.status_message,
            ));
            continue;
        }
        let Some(target_parent) = Path::new(&target).parent() else {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Failed,
                "无法解析目标父目录。",
            ));
            continue;
        };
        if let Err(error) = fs::create_dir_all(target_parent) {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Failed,
                &format!("无法创建目标父目录：{error}"),
            ));
            continue;
        }
        if let Err(error) = validate_target_parent(target_parent, &destination_root) {
            items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Failed,
                &error,
            ));
            continue;
        }

        report_migration_progress(
            progress,
            index,
            total,
            &preset.id,
            &source,
            &format!("正在分析 {}。", preset.name),
        );
        let analysis_progress = |value: CcleanerSoftlinkProgress| {
            report_migration_progress(
                progress,
                index,
                total,
                &preset.id,
                if value.current_path.is_empty() {
                    &source
                } else {
                    &value.current_path
                },
                &value.message,
            );
        };
        let mode = if candidate.is_directory {
            CcleanerSoftlinkMode::Junction
        } else {
            CcleanerSoftlinkMode::Symlink
        };
        let analysis = match softlink.analyze(
            &source,
            &target_parent.to_string_lossy(),
            mode,
            cancellation,
            &analysis_progress,
        ) {
            Ok(analysis) if analysis.target.eq_ignore_ascii_case(&target) => analysis,
            Ok(_) => {
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &source,
                    &target,
                    CcleanerCacheMigrationStatus::Failed,
                    "迁移服务计算的目标路径与目录镜像结果不一致。",
                ));
                continue;
            }
            Err(error) => {
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &source,
                    &target,
                    if cancellation.is_cancelled() {
                        CcleanerCacheMigrationStatus::Cancelled
                    } else {
                        CcleanerCacheMigrationStatus::Failed
                    },
                    &error,
                ));
                if cancellation.is_cancelled() {
                    cancelled = true;
                    break;
                }
                continue;
            }
        };
        let result = softlink.migrate(
            &analysis,
            true,
            CCLEANER_SOFTLINK_MOVE_CONFIRMATION,
            cancellation,
            &analysis_progress,
        );
        match result {
            Ok(result) if result.succeeded => items.push(result_stub(
                &preset.id,
                &preset.name,
                &source,
                &target,
                CcleanerCacheMigrationStatus::Succeeded,
                &result.message,
            )),
            Ok(result) => {
                let status = if result.cancelled || cancellation.is_cancelled() {
                    CcleanerCacheMigrationStatus::Cancelled
                } else {
                    CcleanerCacheMigrationStatus::Failed
                };
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &source,
                    &target,
                    status,
                    &result.message,
                ));
                if status == CcleanerCacheMigrationStatus::Cancelled {
                    cancelled = true;
                }
            }
            Err(error) => {
                let status = if cancellation.is_cancelled() {
                    CcleanerCacheMigrationStatus::Cancelled
                } else {
                    CcleanerCacheMigrationStatus::Failed
                };
                items.push(result_stub(
                    &preset.id,
                    &preset.name,
                    &source,
                    &target,
                    status,
                    &error,
                ));
                if status == CcleanerCacheMigrationStatus::Cancelled {
                    cancelled = true;
                }
            }
        }
        report_migration_progress(
            progress,
            index + 1,
            total,
            &preset.id,
            &source,
            &format!("已处理 {}/{} 项。", index + 1, total),
        );
        if cancelled {
            break;
        }
    }

    let successes = items
        .iter()
        .filter(|item| item.status == CcleanerCacheMigrationStatus::Succeeded)
        .count();
    let failures = items
        .iter()
        .filter(|item| item.status == CcleanerCacheMigrationStatus::Failed)
        .count();
    let cancelled_items = items
        .iter()
        .filter(|item| item.status == CcleanerCacheMigrationStatus::Cancelled)
        .count();
    let not_started = total.saturating_sub(items.len());
    let remaining = cancelled_items + not_started;
    let summary = if cancelled || remaining > 0 {
        cancelled = true;
        format!("批量迁移已暂停：成功 {successes}，失败 {failures}，未完成 {remaining}。",)
    } else {
        format!("批量迁移完成：成功 {successes}，失败 {failures}。")
    };
    Ok(CcleanerCacheMigrationResult {
        items,
        summary,
        cancelled,
    })
}

#[cfg(windows)]
fn expand_preset_path(template: &str) -> Result<Option<PathBuf>, String> {
    let mut expanded = String::new();
    let mut remaining = template;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let tail = &remaining[start + 1..];
        let Some(end) = tail.find('%') else {
            expanded.push_str(&remaining[start..]);
            remaining = "";
            break;
        };
        let name = &tail[..end];
        if name.is_empty() {
            return Err("缓存预设包含空环境变量名。".to_owned());
        }
        let Some(value) = std::env::var_os(name) else {
            return Ok(None);
        };
        expanded.push_str(&value.to_string_lossy());
        remaining = &tail[end + 1..];
    }
    expanded.push_str(remaining);
    if expanded.contains('%') {
        return Ok(None);
    }
    let path = PathBuf::from(expanded);
    if !path.is_absolute() {
        return Ok(None);
    }
    Ok(Some(path))
}

#[cfg(windows)]
fn normalized_existing_directory(value: &str) -> Result<PathBuf, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err("请先选择现有的批量迁移目标根目录。".to_owned());
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err("目标根目录必须是绝对 Windows 路径。".to_owned());
    }
    super::portable_migration::ensure_no_reparse_ancestors(&path)?;
    let selected_metadata =
        fs::symlink_metadata(&path).map_err(|error| format!("读取目标根目录失败：{error}"))?;
    if !selected_metadata.is_dir() || is_reparse_point(&selected_metadata) {
        return Err("目标根目录必须是普通目录，不能是链接或其他重解析点。".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("读取目标根目录失败：{error}"))?;
    let metadata =
        fs::symlink_metadata(&canonical).map_err(|error| format!("读取目标根目录失败：{error}"))?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("目标根目录必须是普通目录，不能是链接或其他重解析点。".to_owned());
    }
    Ok(canonical)
}

#[cfg(windows)]
fn validate_target_parent(target_parent: &Path, destination_root: &Path) -> Result<(), String> {
    super::portable_migration::ensure_no_reparse_ancestors(target_parent)?;
    let canonical_parent = target_parent
        .canonicalize()
        .map_err(|error| format!("复核目标父目录失败：{error}"))?;
    let destination = destination_root
        .canonicalize()
        .map_err(|error| format!("复核目标根目录失败：{error}"))?;
    let target_text = canonical_parent.to_string_lossy().replace('/', "\\");
    let destination_text = destination.to_string_lossy().replace('/', "\\");
    let target_key = target_text.to_lowercase();
    let destination_key = destination_text.trim_end_matches('\\').to_lowercase();
    if target_key != destination_key && !target_key.starts_with(&(destination_key + "\\")) {
        return Err("创建后的目标父目录已越出所选目标根目录，拒绝迁移。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0
}

#[cfg(windows)]
fn is_protected_system_path(path: &Path) -> bool {
    let candidate = normalized_path_key(path);
    let mut protected_roots = Vec::new();
    for name in ["ProgramFiles", "ProgramFiles(x86)", "ProgramData"] {
        if let Some(value) = std::env::var_os(name) {
            protected_roots.push(normalized_path_key(Path::new(&value)));
        }
    }
    if let Some(value) = std::env::var_os("windir").or_else(|| std::env::var_os("SystemRoot")) {
        let root = PathBuf::from(value);
        protected_roots.push(normalized_path_key(&root));
        for child in ["System32", "SysWOW64", "WinSxS", "Installer"] {
            protected_roots.push(normalized_path_key(&root.join(child)));
        }
    }
    protected_roots
        .iter()
        .any(|root| is_same_or_child_key(&candidate, root))
        || path.components().any(|component| {
            [
                "$Recycle.Bin",
                "System Volume Information",
                "config.msi",
                "boot",
                "recovery",
            ]
            .iter()
            .any(|name| {
                component
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(name)
            })
        })
}

#[cfg(windows)]
fn normalized_path_key(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

#[cfg(windows)]
fn is_same_or_child_key(path: &str, root: &str) -> bool {
    path == root || path.starts_with(&(root.trim_end_matches('\\').to_owned() + "\\"))
}

fn report_scan_progress(
    progress: &dyn Fn(CcleanerCacheScanProgress),
    completed: usize,
    total: usize,
    current_path: &str,
    message: &str,
) {
    progress(CcleanerCacheScanProgress {
        completed,
        total,
        current_path: current_path.to_owned(),
        message: message.to_owned(),
    });
}

fn report_migration_progress(
    progress: &dyn Fn(CcleanerCacheMigrationProgress),
    completed: usize,
    total: usize,
    preset_id: &str,
    current_path: &str,
    message: &str,
) {
    progress(CcleanerCacheMigrationProgress {
        completed,
        total,
        preset_id: preset_id.to_owned(),
        current_path: current_path.to_owned(),
        message: message.to_owned(),
    });
}

fn result_stub(
    preset_id: &str,
    name: &str,
    source: &str,
    target: &str,
    status: CcleanerCacheMigrationStatus,
    message: &str,
) -> CcleanerCacheMigrationItemResult {
    CcleanerCacheMigrationItemResult {
        preset_id: preset_id.to_owned(),
        name: name.to_owned(),
        source: source.to_owned(),
        target: target.to_owned(),
        status,
        message: message.to_owned(),
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{format_size, result_stub};
    use app_core::ccleaner_cache_migration::{
        CcleanerCacheCandidateStatus, CcleanerCacheMigrationStatus,
    };

    #[test]
    fn migration_rows_keep_independent_results_and_human_sizes() {
        let result = result_stub(
            "chrome_cache",
            "Chrome 缓存",
            r"C:\Fixture\Cache",
            r"D:\Fixture\C\Fixture\Cache",
            CcleanerCacheMigrationStatus::Failed,
            "fixture failure",
        );
        assert_eq!(result.status, CcleanerCacheMigrationStatus::Failed);
        assert_eq!(result.source, r"C:\Fixture\Cache");
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1024), "1.00 KiB");
    }

    #[cfg(windows)]
    #[test]
    fn fixture_tree_size_scans_only_an_isolated_temp_directory() {
        use super::{scan_one_preset, CcleanerCachePreset};
        use app_core::cancellation::CancellationToken;
        use std::fs;
        use std::io::Write;
        use std::time::{SystemTime, UNIX_EPOCH};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("antidefender-cache-fixture-{unique}"));
        fs::create_dir_all(&root).unwrap();
        let nested = root.join("nested");
        fs::create_dir_all(&nested).unwrap();
        let mut file = fs::File::create(nested.join("cache.bin")).unwrap();
        file.write_all(b"isolated cache fixture").unwrap();
        file.flush().unwrap();
        let preset = CcleanerCachePreset {
            id: "fixture".to_owned(),
            category: "fixture".to_owned(),
            name: "fixture".to_owned(),
            template_path: String::new(),
            reason: String::new(),
        };
        let candidate = scan_one_preset(&preset, &root, 0, &CancellationToken::default())
            .unwrap()
            .unwrap();
        assert_eq!(candidate.size_bytes, b"isolated cache fixture".len() as u64);
        assert_eq!(candidate.status, CcleanerCacheCandidateStatus::Migratable);
        fs::remove_dir_all(root).unwrap();
    }
}
