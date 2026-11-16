use app_core::ccleaner_rule_manager::CcleanerRuleManagementProvider;
use app_core::ccleaner_rules::{CcleanerRule, CcleanerRuleManagerPreferences};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleManager;

impl CcleanerRuleManagementProvider for WindowsCcleanerRuleManager {
    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        preferences: &CcleanerRuleManagerPreferences,
    ) -> Result<(), String> {
        let builtin = crate::save_default_ccleaner_rule_state(builtin_rules);
        let custom = crate::save_custom_ccleaner_rules(custom_rules);
        let preferences_result = crate::save_ccleaner_rule_manager_preferences(preferences);
        match (builtin, custom, preferences_result) {
            (Ok(()), Ok(()), Ok(())) => Ok(()),
            (builtin, custom, preferences) => {
                let mut failures = Vec::new();
                if let Err(error) = builtin {
                    failures.push(format!("内置规则状态保存失败：{error}"));
                }
                if let Err(error) = custom {
                    failures.push(format!("自定义规则保存失败：{error}"));
                }
                if let Err(error) = preferences {
                    failures.push(format!("内置规则偏好保存失败：{error}"));
                }
                Err(failures.join("；"))
            }
        }
    }
}
