use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_execution::{
    CCLEANER_RULE_EXECUTION_MAX_RULES, CcleanerRuleCleanupCandidate, CcleanerRuleDeleteMode,
    CcleanerRuleExecutionProgress, CcleanerRuleExecutionProvider, CcleanerRuleExecutionReport,
    CcleanerRuleRiskKind, CcleanerRuleRiskWarning, CcleanerRuleScanProgress,
    CcleanerRuleScanReport,
};
use app_core::ccleaner_rules::{CcleanerRule, CleanupRuleKind};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_VISITED_ENTRIES: usize = 100_000;
const MAX_CANDIDATES: usize = 50_000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(90);
const MAX_SCAN_ERRORS: usize = 200;
const RESTORE_POINT_DESCRIPTION: &str = "CleanTool_Backup";

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleExecutionProvider;

impl CcleanerRuleExecutionProvider for WindowsCcleanerRuleExecutionProvider {
    fn scan(
        &self,
        rules: &[CcleanerRule],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleScanProgress),
    ) -> Result<CcleanerRuleScanReport, String> {
        #[cfg(windows)]
        {
            scan_windows_rules(rules, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (rules, cancellation, progress);
            Err("C Cleaner Plus 规则清理目前仅支持 Windows。".to_owned())
        }
    }

    fn create_restore_point(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            crate::create_system_restore_point(RESTORE_POINT_DESCRIPTION)
                .map_err(|error| error.to_string())
        }
        #[cfg(not(windows))]
        {
            Err("创建 Windows 系统还原点目前仅支持 Windows。".to_owned())
        }
    }

    fn execute(
        &self,
        candidates: &[CcleanerRuleCleanupCandidate],
        mode: CcleanerRuleDeleteMode,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleExecutionProgress),
    ) -> Result<CcleanerRuleExecutionReport, String> {
        #[cfg(windows)]
        {
            execute_windows_candidates(candidates, mode, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (candidates, mode, cancellation, progress);
            Err("C Cleaner Plus 规则清理目前仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
struct ScanBudget<'a> {
    started: Instant,
    visited_entries: usize,
    cancellation: &'a CancellationToken,
    exhausted: bool,
    cancelled: bool,
}

#[cfg(windows)]
impl ScanBudget<'_> {
    fn visit(&mut self) -> bool {
        if self.cancellation.is_cancelled() {
            self.cancelled = true;
            return false;
        }
        if self.started.elapsed() >= MAX_SCAN_DURATION
            || self.visited_entries >= MAX_VISITED_ENTRIES
        {
            self.exhausted = true;
            return false;
        }
        self.visited_entries += 1;
        true
    }
}

#[cfg(windows)]
fn scan_windows_rules(
    rules: &[CcleanerRule],
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerRuleScanProgress),
) -> Result<CcleanerRuleScanReport, String> {
    let selected = rules.iter().filter(|rule| rule.enabled).collect::<Vec<_>>();
    if selected.len() > CCLEANER_RULE_EXECUTION_MAX_RULES {
        return Err(format!(
            "规则数量超过 {} 条上限。",
            CCLEANER_RULE_EXECUTION_MAX_RULES
        ));
    }

    let started = Instant::now();
    let mut budget = ScanBudget {
        started,
        visited_entries: 0,
        cancellation,
        exhausted: false,
        cancelled: false,
    };
    let mut report = CcleanerRuleScanReport::default();
    let mut seen_rule_targets = std::collections::BTreeSet::new();
    let mut seen_paths = std::collections::BTreeSet::new();
    for (index, rule) in selected.iter().enumerate() {
        if cancellation.is_cancelled() {
            report.cancelled = true;
            break;
        }
        if started.elapsed() >= MAX_SCAN_DURATION {
            report.budget_exhausted = true;
            push_scan_error(&mut report, "扫描已达到 90 秒安全上限。".to_owned());
            break;
        }
        let expanded = super::cleanup_audit::expand_windows_environment(&rule.path);
        let Some(normalized) = super::cleanup_audit::normalize_path(&expanded) else {
            push_scan_error(&mut report, format!("规则“{}”路径无法解析。", rule.name));
            progress(CcleanerRuleScanProgress {
                completed_rules: index + 1,
                total_rules: selected.len(),
                visited_entries: budget.visited_entries,
                current_rule: rule.name.clone(),
            });
            continue;
        };
        let rule_key = rule_target_key(rule, &normalized);
        if !seen_rule_targets.insert(rule_key) {
            push_scan_error(&mut report, format!("重复目标规则“{}”已跳过。", rule.name));
            progress(CcleanerRuleScanProgress {
                completed_rules: index + 1,
                total_rules: selected.len(),
                visited_entries: budget.visited_entries,
                current_rule: rule.name.clone(),
            });
            continue;
        }

        if let Some(warning) = rule_risk_warning(rule, &normalized) {
            report.risk_warnings.push(warning);
        }
        scan_rule(rule, &normalized, &mut report, &mut budget, &mut seen_paths);
        report.visited_entries = budget.visited_entries;
        progress(CcleanerRuleScanProgress {
            completed_rules: index + 1,
            total_rules: selected.len(),
            visited_entries: budget.visited_entries,
            current_rule: rule.name.clone(),
        });
        if budget.cancelled {
            report.cancelled = true;
            break;
        }
        if budget.exhausted {
            report.budget_exhausted = true;
            push_scan_error(
                &mut report,
                "扫描已达到 90 秒、100,000 个目录项或 50,000 个候选上限。".to_owned(),
            );
            break;
        }
    }
    report.visited_entries = budget.visited_entries;
    if budget.cancelled {
        report.cancelled = true;
    }
    if budget.exhausted {
        report.budget_exhausted = true;
    }
    Ok(report)
}

#[cfg(windows)]
fn scan_rule(
    rule: &CcleanerRule,
    normalized_rule_path: &str,
    report: &mut CcleanerRuleScanReport,
    budget: &mut ScanBudget<'_>,
    seen_paths: &mut std::collections::BTreeSet<String>,
) {
    let rule_path = PathBuf::from(normalized_rule_path);
    if !super::cleanup_audit::is_supported_local_volume_path(normalized_rule_path) {
        push_scan_error(
            report,
            format!("规则“{}”不是受支持的本地卷路径。", rule.name),
        );
        return;
    }
    if rule_path.file_name().is_none() {
        push_scan_error(
            report,
            format!("规则“{}”指向磁盘根目录，已拒绝扫描。", rule.name),
        );
        return;
    }

    match rule.kind {
        CleanupRuleKind::File => {
            let Some(root) = rule_path.parent() else {
                push_scan_error(report, format!("文件规则“{}”缺少父目录。", rule.name));
                return;
            };
            if let Err(error) = add_candidate(
                rule,
                normalized_rule_path,
                root,
                &rule_path,
                budget,
                report,
                seen_paths,
            ) {
                push_scan_error(report, format!("规则“{}”：{error}", rule.name));
            }
        }
        CleanupRuleKind::Directory | CleanupRuleKind::Glob => {
            if let Err(error) = super::cleanup_audit::has_reparse_ancestor(&rule_path) {
                push_scan_error(report, format!("读取规则“{}”路径失败：{error}", rule.name));
                return;
            }
            if super::cleanup_audit::has_reparse_ancestor(&rule_path).unwrap_or(true) {
                push_scan_error(
                    report,
                    format!("规则“{}”路径包含重解析点，已拒绝扫描。", rule.name),
                );
                return;
            }
            if !rule_path.is_dir() {
                return;
            }
            let entries = match std::fs::read_dir(&rule_path) {
                Ok(entries) => entries,
                Err(error) => {
                    push_scan_error(report, format!("读取规则“{}”目录失败：{error}", rule.name));
                    return;
                }
            };
            for entry in entries {
                if !budget.visit() {
                    return;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        push_scan_error(
                            report,
                            format!("读取规则“{}”目录项失败：{error}", rule.name),
                        );
                        continue;
                    }
                };
                let path = entry.path();
                if rule.kind == CleanupRuleKind::Glob
                    && !super::cleanup_audit::wildcard_matches(
                        &rule.pattern,
                        &entry.file_name().to_string_lossy(),
                    )
                {
                    continue;
                }
                if let Err(error) = add_candidate(
                    rule,
                    normalized_rule_path,
                    &rule_path,
                    &path,
                    budget,
                    report,
                    seen_paths,
                ) {
                    push_scan_error(report, format!("规则“{}”：{error}", rule.name));
                    if budget.cancelled || budget.exhausted {
                        return;
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn add_candidate(
    rule: &CcleanerRule,
    normalized_rule_path: &str,
    root: &Path,
    path: &Path,
    budget: &mut ScanBudget<'_>,
    report: &mut CcleanerRuleScanReport,
    seen_paths: &mut std::collections::BTreeSet<String>,
) -> Result<(), String> {
    if report.candidates.len() >= MAX_CANDIDATES {
        budget.exhausted = true;
        return Err("候选数量超过 50,000 条上限。".to_owned());
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() && !metadata.is_dir() {
        return Ok(());
    }
    if metadata.file_type().is_symlink() || is_reparse_point(path)? {
        return Err(format!(
            "目标是符号链接或重解析点，已跳过：{}",
            path.display()
        ));
    }
    if super::cleanup_audit::has_reparse_ancestor(path)? {
        return Err(format!("目标路径包含重解析点，已跳过：{}", path.display()));
    }
    let path_text = path.to_string_lossy().into_owned();
    if is_protected_rule_path(path) {
        return Err(format!("目标位于受保护路径，已跳过：{path_text}"));
    }
    let key = canonical_key(path);
    if !seen_paths.insert(key) {
        return Ok(());
    }
    if rule.kind == CleanupRuleKind::File && !budget.visit() {
        return Err("扫描收到取消请求或达到安全上限。".to_owned());
    }
    let byte_count = if metadata.is_dir() {
        directory_size(path, 0, budget)?
    } else {
        metadata.len()
    };
    let relative_path = path
        .strip_prefix(root)
        .map_err(|_| "候选目标不在规则根目录内。".to_owned())?
        .to_string_lossy()
        .into_owned();
    validate_single_relative_path(&relative_path)?;
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
    report.candidates.push(CcleanerRuleCleanupCandidate {
        rule_name: rule.name.clone(),
        rule_path: normalized_rule_path.to_owned(),
        rule_kind: rule.kind,
        pattern: rule.pattern.clone(),
        is_custom: rule.is_custom,
        root_path: root.to_string_lossy().into_owned(),
        path: path_text,
        relative_path,
        kind: if metadata.is_dir() {
            app_core::ccleaner_rule_execution::CcleanerRuleCandidateKind::Directory
        } else {
            app_core::ccleaner_rule_execution::CcleanerRuleCandidateKind::File
        },
        byte_count,
        last_modified_unix_seconds: modified
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    });
    Ok(())
}

#[cfg(windows)]
fn directory_size(
    directory: &Path,
    depth: usize,
    budget: &mut ScanBudget<'_>,
) -> Result<u64, String> {
    if depth > MAX_TREE_DEPTH {
        budget.exhausted = true;
        return Err("目标目录深度超过 64 层上限。".to_owned());
    }
    let entries = std::fs::read_dir(directory).map_err(|error| error.to_string())?;
    let mut bytes = 0_u64;
    for entry in entries {
        if !budget.visit() {
            return Err(if budget.cancelled {
                "扫描已取消。".to_owned()
            } else {
                "扫描已达到时间或目录项上限。".to_owned()
            });
        }
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() || is_reparse_point(&path)? {
            return Err(format!("目录包含重解析目标：{}", path.display()));
        }
        if metadata.is_dir() {
            let nested = directory_size(&path, depth + 1, budget)?;
            bytes = bytes.saturating_add(nested);
        } else if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
        }
    }
    Ok(bytes)
}

#[cfg(windows)]
fn execute_windows_candidates(
    candidates: &[CcleanerRuleCleanupCandidate],
    mode: CcleanerRuleDeleteMode,
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerRuleExecutionProgress),
) -> Result<CcleanerRuleExecutionReport, String> {
    if candidates.len() > MAX_CANDIDATES {
        return Err("处置目标超过 50,000 条上限。".to_owned());
    }
    let mut report = CcleanerRuleExecutionReport {
        mode: Some(mode),
        ..Default::default()
    };
    for (index, candidate) in candidates.iter().enumerate() {
        if cancellation.is_cancelled() {
            report.cancelled = true;
            break;
        }
        let disposition = super::cleanup_operation::dispose_ccleaner_rule_candidate(
            candidate,
            mode,
            cancellation,
        );
        match disposition {
            Ok(message) => report.items.push(
                app_core::ccleaner_rule_execution::CcleanerRuleExecutionItemResult {
                    path: candidate.path.clone(),
                    byte_count: candidate.byte_count,
                    succeeded: true,
                    message,
                },
            ),
            Err(error) => report.items.push(
                app_core::ccleaner_rule_execution::CcleanerRuleExecutionItemResult {
                    path: candidate.path.clone(),
                    byte_count: 0,
                    succeeded: false,
                    message: error.to_string(),
                },
            ),
        }
        progress(CcleanerRuleExecutionProgress {
            completed_items: index + 1,
            total_items: candidates.len(),
            current_path: candidate.path.clone(),
        });
        if cancellation.is_cancelled() {
            report.cancelled = true;
            break;
        }
    }
    Ok(report)
}

#[cfg(windows)]
fn rule_target_key(rule: &CcleanerRule, normalized_path: &str) -> String {
    format!(
        "{}\0{}\0{}",
        normalized_path.to_lowercase(),
        rule.kind.as_str(),
        rule.pattern.to_lowercase()
    )
}

#[cfg(windows)]
fn canonical_key(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

#[cfg(windows)]
fn validate_single_relative_path(value: &str) -> Result<(), String> {
    let path = Path::new(value);
    let mut components = path.components();
    if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
        return Err("候选路径不是规则根目录下的直接子项。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(path: &Path) -> Result<bool, String> {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetFileAttributesW};
    use windows::core::PCWSTR;
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err(format!("读取路径属性失败：{}", path.display()));
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
pub(super) fn is_protected_rule_path(path: &Path) -> bool {
    let mut candidates = vec![path.to_string_lossy().into_owned()];
    if let Ok(canonical) = std::fs::canonicalize(path) {
        candidates.push(canonical.to_string_lossy().into_owned());
    }
    let candidates = candidates
        .into_iter()
        .map(|path| normalize_windows_comparison_path(&path))
        .collect::<Vec<_>>();
    let environment = |name: &str| std::env::var(name).ok();
    let system_root = environment("SystemRoot")
        .or_else(|| environment("windir"))
        .or_else(|| Some(r"C:\Windows".to_owned()));
    let system_drive = environment("SystemDrive").or_else(|| Some("C:".to_owned()));
    let program_data = environment("ProgramData").or_else(|| Some(r"C:\ProgramData".to_owned()));
    let program_files =
        environment("ProgramFiles").or_else(|| Some(r"C:\Program Files".to_owned()));
    let program_files_x86 =
        environment("ProgramFiles(x86)").or_else(|| Some(r"C:\Program Files (x86)".to_owned()));
    let mut exact_roots = vec![
        system_root.clone(),
        system_root.as_ref().map(|root| format!("{root}\\System32")),
        system_root.as_ref().map(|root| format!("{root}\\SysWOW64")),
        program_data.clone(),
        program_files.clone(),
        program_files_x86.clone(),
        system_drive.as_ref().map(|drive| format!("{drive}\\Users")),
        environment("PUBLIC").or_else(|| Some(r"C:\Users\Public".to_owned())),
        environment("USERPROFILE"),
        environment("LOCALAPPDATA"),
    ]
    .into_iter()
    .flatten()
    .map(|path| normalize_windows_comparison_path(&path))
    .collect::<std::collections::BTreeSet<_>>();
    let mut descendants = vec![
        system_root.clone(),
        program_data.clone(),
        program_files,
        program_files_x86,
    ]
    .into_iter()
    .flatten()
    .map(|path| normalize_windows_comparison_path(&path))
    .collect::<Vec<_>>();
    let mut allowed_directories = Vec::new();
    let mut allowed_files = Vec::new();
    if let Some(root) = system_root {
        for relative in [
            "Temp",
            "Prefetch",
            "Logs\\CBS",
            "Logs\\DISM",
            "LiveKernelReports",
            "System32\\config\\systemprofile\\AppData\\Local\\Microsoft\\Windows\\WER",
            "Minidump",
            "SoftwareDistribution\\Download",
            "SoftwareDistribution\\DeliveryOptimization",
        ] {
            allowed_directories.push(normalize_windows_comparison_path(&format!(
                "{root}\\{relative}"
            )));
        }
        allowed_files.push(normalize_windows_comparison_path(&format!(
            "{root}\\MEMORY.DMP"
        )));
    }
    if let Some(program_data) = program_data {
        allowed_directories.push(normalize_windows_comparison_path(&format!(
            "{program_data}\\NVIDIA Corporation\\NV_Cache"
        )));
    }
    let mut recycle_roots = Vec::new();
    if let Some(drive) = system_drive {
        recycle_roots.push(normalize_windows_comparison_path(&format!(
            "{drive}\\$Recycle.Bin"
        )));
    }
    for letter in b'A'..=b'Z' {
        recycle_roots.push(normalize_windows_comparison_path(&format!(
            "{}:\\$Recycle.Bin",
            char::from(letter)
        )));
    }
    exact_roots.extend(recycle_roots.iter().cloned());
    descendants.extend(recycle_roots);

    candidates.iter().any(|candidate| {
        if exact_roots.contains(candidate) {
            return true;
        }
        if allowed_files.contains(candidate) {
            return false;
        }
        let allowed = allowed_directories
            .iter()
            .any(|root| candidate != root && is_same_or_child(candidate, root));
        descendants
            .iter()
            .any(|root| is_same_or_child(candidate, root))
            && !allowed
    })
}

#[cfg(windows)]
fn normalize_windows_comparison_path(value: &str) -> String {
    PathBuf::from(value)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

#[cfg(windows)]
fn is_same_or_child(candidate: &str, root: &str) -> bool {
    candidate == root || candidate.starts_with(&(root.to_owned() + "\\"))
}

#[cfg(windows)]
fn rule_risk_warning(
    rule: &CcleanerRule,
    normalized_path: &str,
) -> Option<CcleanerRuleRiskWarning> {
    let name = rule.name.trim().to_lowercase();
    let path = Path::new(normalized_path);
    let drive_root = path.file_name().is_none();
    let kind = if ["livekernelreports", "minidump", "memory.dmp"].contains(&name.as_str()) {
        Some(CcleanerRuleRiskKind::DiagnosticDump)
    } else if drive_root {
        Some(CcleanerRuleRiskKind::DriveRoot)
    } else if is_exact_sensitive_root(normalized_path) {
        Some(CcleanerRuleRiskKind::ProtectedDirectory)
    } else if rule.kind == CleanupRuleKind::Glob
        && [
            ".exe", ".dll", ".sys", ".msi", ".bat", ".cmd", ".com", ".ps1",
        ]
        .iter()
        .any(|extension| rule.pattern.to_lowercase().contains(extension))
    {
        Some(CcleanerRuleRiskKind::ExecutableGlob)
    } else {
        None
    }?;
    Some(CcleanerRuleRiskWarning {
        rule_name: rule.name.clone(),
        target: if rule.kind == CleanupRuleKind::Glob {
            format!("{} | {}", normalized_path, rule.pattern)
        } else {
            normalized_path.to_owned()
        },
        kind,
    })
}

#[cfg(windows)]
fn is_exact_sensitive_root(path: &str) -> bool {
    let path = normalize_windows_comparison_path(path);
    let system_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("windir"))
        .unwrap_or_else(|_| r"C:\Windows".to_owned());
    [
        system_root,
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_owned()),
        std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_owned()),
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_owned()),
        std::env::var("USERPROFILE").unwrap_or_default(),
    ]
    .into_iter()
    .any(|root| normalize_windows_comparison_path(&root) == path)
}

#[cfg(windows)]
fn push_scan_error(report: &mut CcleanerRuleScanReport, error: String) {
    if report.scan_errors.len() < MAX_SCAN_ERRORS {
        report.scan_errors.push(error);
    }
}
