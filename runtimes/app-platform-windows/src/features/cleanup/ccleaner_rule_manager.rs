use app_core::ccleaner_rule_manager::CcleanerRuleManagementProvider;
use app_core::ccleaner_rules::{CcleanerRule, CcleanerRuleManagerPreferences};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleManager;

impl CcleanerRuleManagementProvider for WindowsCcleanerRuleManager {
    fn load_default_builtin_rules(&self) -> Result<Vec<CcleanerRule>, String> {
        crate::load_default_ccleaner_rules().map_err(|error| error.to_string())
    }

    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        preferences: &CcleanerRuleManagerPreferences,
    ) -> Result<(), String> {
        let preferences_result = crate::save_ccleaner_rule_manager_preferences(preferences);
        let builtin = crate::save_default_ccleaner_rule_state(builtin_rules);
        let mut failures = Vec::new();
        if let Err(error) = preferences_result {
            failures.push(format!("内置规则偏好保存失败：{error}"));
        }
        if let Err(error) = builtin {
            failures.push(format!("内置规则状态保存失败：{error}"));
        }
        if !failures.is_empty() {
            return Err(failures.join("；"));
        }
        // Publish custom rules last so an earlier state/preferences error cannot
        // erase a user's rules during a confirmed reset.
        crate::save_custom_ccleaner_rules(custom_rules)
            .map_err(|error| format!("自定义规则保存失败：{error}"))
    }
}
