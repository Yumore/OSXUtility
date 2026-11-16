use crate::ccleaner_rules::{CcleanerRule, CcleanerRuleManagerPreferences};

pub trait CcleanerRuleManagementProvider: Send + Sync {
    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        preferences: &CcleanerRuleManagerPreferences,
    ) -> Result<(), String>;
}
