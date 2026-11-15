use crate::ccleaner_rules::CcleanerRule;

pub trait CcleanerRuleManagementProvider: Send + Sync {
    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
    ) -> Result<(), String>;
}
