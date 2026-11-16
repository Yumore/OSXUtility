use crate::ccleaner_rules::{CcleanerRule, CcleanerRuleManagerPreferences};

pub trait CcleanerRuleManagementProvider: Send + Sync {
    fn load_default_builtin_rules(&self) -> Result<Vec<CcleanerRule>, String>;

    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        preferences: &CcleanerRuleManagerPreferences,
    ) -> Result<(), String>;
}
