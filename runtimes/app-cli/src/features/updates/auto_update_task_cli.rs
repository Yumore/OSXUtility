use std::collections::BTreeMap;

use super::Mode;

pub(super) fn run(
    mode: Mode,
    params: &BTreeMap<String, Option<String>>,
) -> Result<(), (u8, String)> {
    validate(mode, params)?;

    let manager = app_platform_windows::WindowsAutoUpdateTaskManager;
    let result = match mode {
        Mode::RegisterAutoUpdate => manager.register_current_executable(),
        Mode::UnregisterAutoUpdate => manager.unregister(),
        _ => return Err((2, "内部错误：请求的模式不是自动更新任务操作。".to_owned())),
    }
    .map_err(|error| (2, error.to_string()))?;
    println!("{result}");
    Ok(())
}

fn validate(mode: Mode, params: &BTreeMap<String, Option<String>>) -> Result<(), (u8, String)> {
    if !matches!(mode, Mode::RegisterAutoUpdate | Mode::UnregisterAutoUpdate) {
        return Err((2, "内部错误：请求的模式不是自动更新任务操作。".to_owned()));
    }
    if !params.is_empty() {
        return Err((2, format!("{} 不接受附加参数。", mode.as_str())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{run, validate};
    use crate::Mode;
    use std::collections::BTreeMap;

    #[test]
    fn auto_update_operations_reject_additional_parameters_with_legacy_failure_code() {
        let params = BTreeMap::from([("Unexpected".to_owned(), Some("value".to_owned()))]);

        for mode in [Mode::RegisterAutoUpdate, Mode::UnregisterAutoUpdate] {
            let (code, message) = validate(mode, &params).unwrap_err();
            assert_eq!(code, 2);
            assert!(message.contains(mode.as_str()));
        }
    }

    #[test]
    fn auto_update_route_rejects_non_auto_update_modes_without_side_effects() {
        let params = BTreeMap::new();

        let (code, message) = run(Mode::Audit, &params).unwrap_err();

        assert_eq!(code, 2);
        assert!(message.contains("不是自动更新任务操作"));
    }

    #[test]
    fn auto_update_operations_accept_empty_parameters() {
        let params = BTreeMap::new();

        assert!(validate(Mode::RegisterAutoUpdate, &params).is_ok());
        assert!(validate(Mode::UnregisterAutoUpdate, &params).is_ok());
    }
}
