use crate::cancellation::CancellationToken;
use crate::ccleaner_rules::{CcleanerRule, CleanupRuleKind};

pub const CCLEANER_RULE_EXECUTION_MAX_RULES: usize = 1_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CcleanerRuleDeleteMode {
    RecycleBin,
    Permanent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CcleanerRuleCandidateKind {
    File,
    Directory,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CcleanerRuleRiskKind {
    DiagnosticDump,
    DriveRoot,
    ProtectedDirectory,
    ExecutableGlob,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleRiskWarning {
    pub rule_name: String,
    pub target: String,
    pub kind: CcleanerRuleRiskKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleCleanupCandidate {
    pub rule_name: String,
    pub rule_path: String,
    pub rule_kind: CleanupRuleKind,
    pub pattern: String,
    pub is_custom: bool,
    pub root_path: String,
    pub path: String,
    pub relative_path: String,
    pub kind: CcleanerRuleCandidateKind,
    pub byte_count: u64,
    pub last_modified_unix_seconds: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleScanProgress {
    pub completed_rules: usize,
    pub total_rules: usize,
    pub visited_entries: usize,
    pub current_rule: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleScanReport {
    pub candidates: Vec<CcleanerRuleCleanupCandidate>,
    pub risk_warnings: Vec<CcleanerRuleRiskWarning>,
    pub scan_errors: Vec<String>,
    pub visited_entries: usize,
    pub cancelled: bool,
    pub budget_exhausted: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleExecutionProgress {
    pub completed_items: usize,
    pub total_items: usize,
    pub current_path: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleExecutionItemResult {
    pub path: String,
    pub byte_count: u64,
    pub succeeded: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleExecutionReport {
    pub mode: Option<CcleanerRuleDeleteMode>,
    pub items: Vec<CcleanerRuleExecutionItemResult>,
    pub restore_point_created: bool,
    pub restore_point_error: Option<String>,
    pub cancelled: bool,
}

impl CcleanerRuleExecutionReport {
    pub fn succeeded_count(&self) -> usize {
        self.items.iter().filter(|item| item.succeeded).count()
    }

    pub fn failed_count(&self) -> usize {
        self.items.iter().filter(|item| !item.succeeded).count()
    }

    pub fn succeeded_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|item| item.succeeded)
            .fold(0_u64, |total, item| total.saturating_add(item.byte_count))
    }
}

pub trait CcleanerRuleExecutionProvider: Send + Sync {
    fn scan(
        &self,
        rules: &[CcleanerRule],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleScanProgress),
    ) -> Result<CcleanerRuleScanReport, String>;

    fn create_restore_point(&self) -> Result<(), String>;

    fn execute(
        &self,
        candidates: &[CcleanerRuleCleanupCandidate],
        mode: CcleanerRuleDeleteMode,
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleExecutionProgress),
    ) -> Result<CcleanerRuleExecutionReport, String>;
}
