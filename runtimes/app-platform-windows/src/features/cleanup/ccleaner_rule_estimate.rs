use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_estimate::{
    CcleanerRuleEstimateProgress, CcleanerRuleEstimateProvider, CcleanerRuleEstimateReport,
};
#[cfg(windows)]
use app_core::ccleaner_rule_estimate::{CcleanerRuleEstimateStatus, CcleanerRuleSizeEstimate};
#[cfg(windows)]
use app_core::ccleaner_rules::CleanupRuleKind;
use app_core::ccleaner_rules::{ccleaner_rule_identity, CcleanerRule};
#[cfg(windows)]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
const MAX_RULES: usize = app_core::ccleaner_rule_estimate::CCLEANER_RULE_ESTIMATE_MAX_RULES;
#[cfg(windows)]
const MAX_VISITED_ENTRIES: usize = 150_000;
#[cfg(windows)]
const MAX_TREE_DEPTH: usize = 64;
#[cfg(windows)]
const MAX_SCAN_DURATION: Duration = Duration::from_secs(90);
#[cfg(windows)]
const MAX_ERRORS_PER_RULE: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleEstimator;

impl CcleanerRuleEstimateProvider for WindowsCcleanerRuleEstimator {
    fn estimate(
        &self,
        rules: &[CcleanerRule],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleEstimateProgress),
    ) -> Result<CcleanerRuleEstimateReport, String> {
        #[cfg(windows)]
        {
            estimate_windows_rules(rules, cancellation, progress)
        }
        #[cfg(not(windows))]
        {
            let _ = (rules, cancellation, progress);
            Err("C Cleaner Plus 规则估算目前仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn estimate_windows_rules(
    rules: &[CcleanerRule],
    cancellation: &CancellationToken,
    progress: &dyn Fn(CcleanerRuleEstimateProgress),
) -> Result<CcleanerRuleEstimateReport, String> {
    if rules.len() > MAX_RULES {
        return Err(format!("规则数量超过 {MAX_RULES} 条上限；请缩小估算范围。"));
    }

    let started = Instant::now();
    let mut report = CcleanerRuleEstimateReport::default();
    for (index, rule) in rules.iter().enumerate() {
        if cancellation.is_cancelled() {
            report.cancelled = true;
            report.estimates.extend(
                rules[index..]
                    .iter()
                    .map(|remaining| skipped_estimate(remaining, "估算已取消。".to_owned())),
            );
            break;
        }
        if report.budget_exhausted || started.elapsed() >= MAX_SCAN_DURATION {
            report.budget_exhausted = true;
            report
                .estimates
                .extend(rules[index..].iter().map(|remaining| {
                    skipped_estimate(
                        remaining,
                        "扫描已达到 90 秒或 150,000 项安全上限。".to_owned(),
                    )
                }));
            break;
        }

        let mut budget = ScanBudget {
            started,
            visited_entries: report.visited_entries,
            cancellation,
            progress,
            completed_rules: index + 1,
            total_rules: rules.len(),
            current_rule: rule.name.clone(),
            exhausted: false,
            cancelled: false,
        };
        let mut estimate = estimate_one_rule(rule, &mut budget);
        if cancellation.is_cancelled() {
            budget.cancelled = true;
            estimate.status = CcleanerRuleEstimateStatus::Partial;
            estimate.detail = Some("估算期间收到取消请求；当前大小可能不完整。".to_owned());
        }
        if started.elapsed() >= MAX_SCAN_DURATION {
            budget.exhausted = true;
            mark_budget_partial(&mut estimate, budget.visited_entries);
        }
        report.visited_entries = budget.visited_entries;
        if budget.exhausted {
            report.budget_exhausted = true;
        }
        if budget.cancelled {
            report.cancelled = true;
        }
        report.estimates.push(estimate);
        progress(CcleanerRuleEstimateProgress {
            completed_rules: index + 1,
            total_rules: rules.len(),
            visited_entries: report.visited_entries,
            current_rule: rule.name.clone(),
        });
        if report.cancelled || report.budget_exhausted {
            for remaining in &rules[index + 1..] {
                report.estimates.push(skipped_estimate(
                    remaining,
                    if report.cancelled {
                        "扫描已取消。".to_owned()
                    } else {
                        "扫描已达到安全上限。".to_owned()
                    },
                ));
            }
            break;
        }
    }
    if cancellation.is_cancelled() {
        report.cancelled = true;
        if let Some(last) = report.estimates.last_mut() {
            if last.status != CcleanerRuleEstimateStatus::Skipped {
                last.status = CcleanerRuleEstimateStatus::Partial;
                last.detail = Some("估算期间收到取消请求；当前大小可能不完整。".to_owned());
            }
        }
    }
    if started.elapsed() >= MAX_SCAN_DURATION {
        report.budget_exhausted = true;
        if let Some(last) = report.estimates.last_mut() {
            if last.status != CcleanerRuleEstimateStatus::Skipped {
                mark_budget_partial(last, report.visited_entries);
            }
        }
    }
    Ok(report)
}

#[cfg(windows)]
struct ScanBudget<'a> {
    started: Instant,
    visited_entries: usize,
    cancellation: &'a CancellationToken,
    progress: &'a dyn Fn(CcleanerRuleEstimateProgress),
    completed_rules: usize,
    total_rules: usize,
    current_rule: String,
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
        if self.visited_entries >= MAX_VISITED_ENTRIES
            || self.started.elapsed() >= MAX_SCAN_DURATION
        {
            self.exhausted = true;
            return false;
        }
        self.visited_entries += 1;
        if self.visited_entries & 511 == 0 {
            (self.progress)(CcleanerRuleEstimateProgress {
                completed_rules: self.completed_rules,
                total_rules: self.total_rules,
                visited_entries: self.visited_entries,
                current_rule: self.current_rule.clone(),
            });
        }
        true
    }
}

#[cfg(windows)]
#[derive(Default)]
struct RuleScan {
    file_count: usize,
    byte_count: u64,
    errors: Vec<String>,
    missing: bool,
}

#[cfg(windows)]
fn estimate_one_rule(rule: &CcleanerRule, budget: &mut ScanBudget<'_>) -> CcleanerRuleSizeEstimate {
    let expanded = super::cleanup_audit::expand_windows_environment(&rule.path);
    let Some(normalized) = super::cleanup_audit::normalize_path(&expanded) else {
        return skipped_estimate(rule, "规则路径无法解析。".to_owned());
    };
    if !super::cleanup_audit::is_supported_local_volume_path(&normalized) {
        return skipped_estimate(rule, "仅支持固定或可移动本地磁盘路径。".to_owned());
    }
    let target = PathBuf::from(&normalized);
    match std::fs::symlink_metadata(&target) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return missing_estimate(rule, normalized);
        }
        Err(error) => {
            return skipped_estimate(rule, format!("读取目标属性失败：{error}"));
        }
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return skipped_estimate(rule, "目标是符号链接，已跳过。".to_owned());
        }
        Ok(metadata)
            if (rule.kind == CleanupRuleKind::File && !metadata.is_file())
                || (rule.kind != CleanupRuleKind::File && !metadata.is_dir()) =>
        {
            return skipped_estimate(rule, "规则目标类型与路径不匹配。".to_owned());
        }
        Ok(_) => {}
    }
    if target.file_name().is_none() {
        return skipped_estimate(rule, "不允许估算整个磁盘根目录。".to_owned());
    }
    match super::cleanup_audit::has_reparse_ancestor(&target) {
        Ok(false) => {}
        Ok(true) => return skipped_estimate(rule, "目标路径包含重解析点。".to_owned()),
        Err(error) => return skipped_estimate(rule, error),
    }

    let mut scan = RuleScan::default();
    match rule.kind {
        CleanupRuleKind::File => estimate_file(&target, &mut scan, budget),
        CleanupRuleKind::Directory => estimate_directory(&target, &mut scan, budget),
        CleanupRuleKind::Glob => estimate_glob(rule, &target, &mut scan, budget),
    }
    let status = if scan.missing {
        CcleanerRuleEstimateStatus::Missing
    } else if !scan.errors.is_empty() || budget.exhausted || budget.cancelled {
        CcleanerRuleEstimateStatus::Partial
    } else {
        CcleanerRuleEstimateStatus::Complete
    };
    let detail = if scan.errors.is_empty() {
        if budget.cancelled {
            Some("已取消；显示停止前已统计的部分大小。".to_owned())
        } else if budget.exhausted {
            Some("达到扫描安全上限；显示已扫描部分的估算值。".to_owned())
        } else if scan.missing {
            Some("目标不存在。".to_owned())
        } else {
            None
        }
    } else {
        Some(
            scan.errors
                .into_iter()
                .take(MAX_ERRORS_PER_RULE)
                .collect::<Vec<_>>()
                .join("；"),
        )
    };
    CcleanerRuleSizeEstimate {
        rule_identity: ccleaner_rule_identity(rule),
        name: rule.name.clone(),
        path: normalized,
        kind: rule.kind,
        file_count: scan.file_count,
        byte_count: scan.byte_count,
        status,
        detail,
    }
}

#[cfg(windows)]
fn estimate_file(target: &Path, scan: &mut RuleScan, budget: &mut ScanBudget<'_>) {
    if !budget.visit() {
        return;
    }
    match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
            match is_reparse_point(target) {
                Ok(false) => add_file_size(scan, metadata.len()),
                Ok(true) => push_error(scan, "目标文件是重解析点，已跳过。".to_owned()),
                Err(error) => push_error(scan, error),
            }
        }
        Ok(_) => scan.missing = true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => scan.missing = true,
        Err(error) => push_error(scan, format!("读取文件属性失败：{error}")),
    }
}

#[cfg(windows)]
fn estimate_directory(target: &Path, scan: &mut RuleScan, budget: &mut ScanBudget<'_>) {
    match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            scan.missing = true;
            return;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            scan.missing = true;
            return;
        }
        Err(error) => {
            push_error(scan, format!("读取目录属性失败：{error}"));
            return;
        }
    }
    scan_directory_tree(target, scan, budget);
}

#[cfg(windows)]
fn estimate_glob(
    rule: &CcleanerRule,
    target: &Path,
    scan: &mut RuleScan,
    budget: &mut ScanBudget<'_>,
) {
    match std::fs::symlink_metadata(target) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            scan.missing = true;
            return;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            scan.missing = true;
            return;
        }
        Err(error) => {
            push_error(scan, format!("读取匹配目录失败：{error}"));
            return;
        }
    }
    let pattern = normalize_glob_pattern(rule);
    let entries = match std::fs::read_dir(target) {
        Ok(entries) => entries,
        Err(error) => {
            push_error(scan, format!("读取匹配目录失败：{error}"));
            return;
        }
    };
    for entry in entries {
        if !budget.visit() {
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                push_error(scan, format!("读取目录项失败：{error}"));
                continue;
            }
        };
        if !super::cleanup_audit::wildcard_matches(&pattern, &entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                match is_reparse_point(&path) {
                    Ok(false) => add_file_size(scan, metadata.len()),
                    Ok(true) => push_error(
                        scan,
                        format!("匹配文件是重解析点，已跳过：{}", path.display()),
                    ),
                    Err(error) => push_error(scan, error),
                }
            }
            Ok(_) => {}
            Err(error) => push_error(
                scan,
                format!("读取匹配文件属性失败 {}：{error}", path.display()),
            ),
        }
    }
}

#[cfg(windows)]
fn scan_directory_tree(target: &Path, scan: &mut RuleScan, budget: &mut ScanBudget<'_>) {
    let mut pending = vec![(target.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        if budget.cancelled || budget.exhausted {
            break;
        }
        if depth >= MAX_TREE_DEPTH {
            push_error(
                scan,
                format!(
                    "目录深度达到 {MAX_TREE_DEPTH} 层，已停止向下扫描：{}",
                    directory.display()
                ),
            );
            continue;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                push_error(
                    scan,
                    format!("读取目录失败 {}：{error}", directory.display()),
                );
                continue;
            }
        };
        for entry in entries {
            if !budget.visit() {
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    push_error(scan, format!("读取目录项失败：{error}"));
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    push_error(
                        scan,
                        format!("读取项目属性失败 {}：{error}", path.display()),
                    );
                    continue;
                }
            };
            if metadata.file_type().is_symlink() {
                continue;
            }
            match is_reparse_point(&path) {
                Ok(false) => {}
                Ok(true) => continue,
                Err(error) => {
                    push_error(scan, error);
                    continue;
                }
            }
            if metadata.is_dir() {
                pending.push((path, depth + 1));
            } else if metadata.is_file() {
                add_file_size(scan, metadata.len());
            }
        }
    }
}

#[cfg(windows)]
fn normalize_glob_pattern(rule: &CcleanerRule) -> String {
    let explicit = rule.pattern.trim();
    if !explicit.is_empty() {
        return explicit.to_owned();
    }
    if rule
        .note
        .chars()
        .any(|character| matches!(character, '*' | '?' | '['))
    {
        return rule.note.trim().to_owned();
    }
    "thumbcache*.db".to_owned()
}

#[cfg(windows)]
fn is_reparse_point(path: &Path) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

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
fn add_file_size(scan: &mut RuleScan, size: u64) {
    scan.file_count = scan.file_count.saturating_add(1);
    scan.byte_count = scan.byte_count.saturating_add(size);
}

#[cfg(windows)]
fn push_error(scan: &mut RuleScan, error: String) {
    if scan.errors.len() < MAX_ERRORS_PER_RULE {
        scan.errors.push(error);
    }
}

#[cfg(windows)]
fn skipped_estimate(rule: &CcleanerRule, detail: String) -> CcleanerRuleSizeEstimate {
    CcleanerRuleSizeEstimate {
        rule_identity: ccleaner_rule_identity(rule),
        name: rule.name.clone(),
        path: rule.path.clone(),
        kind: rule.kind,
        file_count: 0,
        byte_count: 0,
        status: CcleanerRuleEstimateStatus::Skipped,
        detail: Some(detail),
    }
}

#[cfg(windows)]
fn mark_budget_partial(estimate: &mut CcleanerRuleSizeEstimate, visited_entries: usize) {
    estimate.status = CcleanerRuleEstimateStatus::Partial;
    estimate.detail = Some(if visited_entries >= MAX_VISITED_ENTRIES {
        "达到 150,000 个目录项安全上限；估算可能不完整。".to_owned()
    } else {
        "文件系统调用返回时已超过 90 秒安全时限；估算可能不完整。".to_owned()
    });
}

#[cfg(windows)]
fn missing_estimate(rule: &CcleanerRule, path: String) -> CcleanerRuleSizeEstimate {
    CcleanerRuleSizeEstimate {
        rule_identity: ccleaner_rule_identity(rule),
        name: rule.name.clone(),
        path,
        kind: rule.kind,
        file_count: 0,
        byte_count: 0,
        status: CcleanerRuleEstimateStatus::Missing,
        detail: Some("目标不存在。".to_owned()),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::WindowsCcleanerRuleEstimator;
    use app_core::cancellation::CancellationToken;
    use app_core::ccleaner_rule_estimate::{
        CcleanerRuleEstimateProvider, CcleanerRuleEstimateStatus,
    };
    use app_core::ccleaner_rules::{CcleanerRule, CleanupRuleKind};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempTree(PathBuf);

    impl TempTree {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("ccleaner-estimate-{nonce:x}"));
            fs::create_dir_all(&path).expect("create isolated test directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn rule(name: &str, path: &Path, kind: CleanupRuleKind, pattern: &str) -> CcleanerRule {
        CcleanerRule {
            name: name.to_owned(),
            path: path.to_string_lossy().into_owned(),
            kind,
            enabled: true,
            is_custom: true,
            note: String::new(),
            pattern: pattern.to_owned(),
        }
    }

    #[test]
    fn estimates_directory_glob_and_file_rules_without_changing_files() {
        let tree = TempTree::new();
        let nested = tree.path().join("nested");
        fs::create_dir_all(&nested).expect("create nested directory");
        fs::write(tree.path().join("top-1.tmp"), [1_u8; 7]).expect("write glob match");
        fs::write(tree.path().join("other.bin"), [2_u8; 13]).expect("write non-match");
        fs::write(nested.join("top-2.tmp"), [3_u8; 11]).expect("write nested non-match");
        fs::write(nested.join("inner.bin"), [4_u8; 5]).expect("write nested file");
        let single_file = tree.path().join("top-1.tmp");
        let rules = [
            rule("directory", tree.path(), CleanupRuleKind::Directory, ""),
            rule("glob", tree.path(), CleanupRuleKind::Glob, "top-*.tmp"),
            rule("file", &single_file, CleanupRuleKind::File, ""),
        ];

        let report = WindowsCcleanerRuleEstimator
            .estimate(&rules, &CancellationToken::default(), &|_| {})
            .expect("estimate succeeds");

        assert_eq!(report.estimates.len(), 3);
        assert_eq!(report.estimates[0].file_count, 4);
        assert_eq!(report.estimates[0].byte_count, 36);
        assert_eq!(
            report.estimates[0].status,
            CcleanerRuleEstimateStatus::Complete
        );
        assert_eq!(report.estimates[1].file_count, 1);
        assert_eq!(report.estimates[1].byte_count, 7);
        assert_eq!(report.estimates[2].file_count, 1);
        assert_eq!(report.estimates[2].byte_count, 7);
        assert_eq!(
            fs::metadata(single_file)
                .expect("original file remains")
                .len(),
            7
        );
        assert_eq!(
            fs::read(tree.path().join("other.bin"))
                .expect("file remains")
                .len(),
            13
        );
    }

    #[test]
    fn reports_missing_rule_targets_as_empty_estimates() {
        let tree = TempTree::new();
        let missing = tree.path().join("missing");
        let report = WindowsCcleanerRuleEstimator
            .estimate(
                &[rule("missing", &missing, CleanupRuleKind::Directory, "")],
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("missing paths are reported, not fatal");
        assert_eq!(report.estimates[0].file_count, 0);
        assert_eq!(report.estimates[0].byte_count, 0);
        assert_eq!(
            report.estimates[0].status,
            CcleanerRuleEstimateStatus::Missing
        );
    }

    #[test]
    fn cancellation_before_start_does_not_read_rule_paths() {
        let tree = TempTree::new();
        fs::write(tree.path().join("file.bin"), [1_u8; 4]).expect("write test file");
        let cancellation = CancellationToken::default();
        cancellation.cancel();

        let report = WindowsCcleanerRuleEstimator
            .estimate(
                &[rule(
                    "cancelled",
                    tree.path(),
                    CleanupRuleKind::Directory,
                    "",
                )],
                &cancellation,
                &|_| {},
            )
            .expect("cancelled scan returns a report");

        assert!(report.cancelled);
        assert_eq!(report.visited_entries, 0);
        assert_eq!(
            report.estimates[0].status,
            CcleanerRuleEstimateStatus::Skipped
        );
        assert_eq!(
            fs::read(tree.path().join("file.bin"))
                .expect("file remains")
                .len(),
            4
        );
    }

    #[test]
    fn rejects_more_than_one_thousand_rules_before_scanning() {
        let rule = rule(
            "bounded",
            Path::new("C:\\path-that-is-not-scanned"),
            CleanupRuleKind::Directory,
            "",
        );
        let rules = vec![rule; super::MAX_RULES + 1];

        let result =
            WindowsCcleanerRuleEstimator.estimate(&rules, &CancellationToken::default(), &|_| {});

        assert!(result.is_err());
    }
}
