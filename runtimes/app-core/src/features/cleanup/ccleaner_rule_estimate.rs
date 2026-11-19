use crate::cancellation::CancellationToken;
use crate::ccleaner_rules::{CcleanerRule, CleanupRuleKind};

pub const CCLEANER_RULE_ESTIMATE_MAX_RULES: usize = 1_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CcleanerRuleEstimateStatus {
    Complete,
    Partial,
    Missing,
    Skipped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcleanerRuleSizeEstimate {
    /// Exact identity of the input rule, retained before the provider normalizes its path.
    pub rule_identity: String,
    pub name: String,
    pub path: String,
    pub kind: CleanupRuleKind,
    pub file_count: usize,
    pub byte_count: u64,
    pub status: CcleanerRuleEstimateStatus,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleEstimateProgress {
    pub completed_rules: usize,
    pub total_rules: usize,
    pub visited_entries: usize,
    pub current_rule: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerRuleEstimateReport {
    pub estimates: Vec<CcleanerRuleSizeEstimate>,
    pub visited_entries: usize,
    pub cancelled: bool,
    pub budget_exhausted: bool,
}

impl CcleanerRuleEstimateReport {
    pub fn total_bytes(&self) -> u64 {
        self.estimates
            .iter()
            .fold(0_u64, |total, item| total.saturating_add(item.byte_count))
    }
}

pub trait CcleanerRuleEstimateProvider: Send + Sync {
    fn estimate(
        &self,
        rules: &[CcleanerRule],
        cancellation: &CancellationToken,
        progress: &dyn Fn(CcleanerRuleEstimateProgress),
    ) -> Result<CcleanerRuleEstimateReport, String>;
}

#[cfg(test)]
mod tests {
    use super::{CcleanerRuleEstimateReport, CcleanerRuleEstimateStatus, CcleanerRuleSizeEstimate};
    use crate::ccleaner_rules::CleanupRuleKind;

    #[test]
    fn report_sums_estimates_without_overflowing() {
        let report = CcleanerRuleEstimateReport {
            estimates: vec![
                CcleanerRuleSizeEstimate {
                    rule_identity: "first".to_owned(),
                    name: "first".to_owned(),
                    path: "C:\\Temp".to_owned(),
                    kind: CleanupRuleKind::Directory,
                    file_count: 2,
                    byte_count: u64::MAX,
                    status: CcleanerRuleEstimateStatus::Complete,
                    detail: None,
                },
                CcleanerRuleSizeEstimate {
                    rule_identity: "second".to_owned(),
                    name: "second".to_owned(),
                    path: "C:\\Temp\\item.tmp".to_owned(),
                    kind: CleanupRuleKind::File,
                    file_count: 1,
                    byte_count: 1,
                    status: CcleanerRuleEstimateStatus::Complete,
                    detail: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(report.total_bytes(), u64::MAX);
    }
}
