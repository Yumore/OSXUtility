use app_core::ccleaner_rule_manager::CcleanerRuleManagementProvider;
use app_core::ccleaner_rules::CcleanerRule;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsCcleanerRuleManager;

impl CcleanerRuleManagementProvider for WindowsCcleanerRuleManager {
    fn save_rule_set(
        &self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
    ) -> Result<(), String> {
        let builtin = crate::save_default_ccleaner_rule_state(builtin_rules);
        let custom = crate::save_custom_ccleaner_rules(custom_rules);
        match (builtin, custom) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(builtin_error), Ok(())) => Err(format!(
                "自定义规则已保存，但内置规则状态保存失败：{builtin_error}"
            )),
            (Ok(()), Err(custom_error)) => Err(format!(
                "内置规则状态已保存，但自定义规则保存失败：{custom_error}"
            )),
            (Err(builtin_error), Err(custom_error)) => Err(format!(
                "内置规则状态和自定义规则均保存失败：{builtin_error}；{custom_error}"
            )),
        }
    }
}
