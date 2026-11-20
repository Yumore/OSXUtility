use std::collections::HashSet;

pub const MAX_ANDROID_ACCESSIBILITY_SERVICES: usize = 256;
pub const MAX_ANDROID_ACCESSIBILITY_SERVICE_SETTING_BYTES: usize = 16 * 1024;

/// Privacy-reduced state from Android's global accessibility settings.
/// Service component identifiers are validated and counted, but never retained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidAccessibilityServiceSummary {
    pub accessibility_enabled: bool,
    pub configured_service_count: usize,
}

impl AndroidAccessibilityServiceSummary {
    pub fn validate(&self) -> Result<(), String> {
        if self.configured_service_count > MAX_ANDROID_ACCESSIBILITY_SERVICES {
            return Err("Android 无障碍服务数量超过限制。".to_owned());
        }
        Ok(())
    }
}

/// Parses the two `settings get secure` values without retaining service names.
/// Invalid, oversized or ambiguous output is rejected rather than guessed.
pub fn parse_android_accessibility_service_summary(
    enabled_setting: &str,
    services_setting: &str,
) -> Result<AndroidAccessibilityServiceSummary, String> {
    if enabled_setting.len() > 16
        || services_setting.len() > MAX_ANDROID_ACCESSIBILITY_SERVICE_SETTING_BYTES
    {
        return Err("Android 无障碍服务状态输出超过限制。".to_owned());
    }

    let accessibility_enabled = match enabled_setting.trim() {
        "0" => false,
        "1" => true,
        _ => return Err("Android 无障碍总开关状态格式无效。".to_owned()),
    };

    let services_setting = services_setting.trim();
    let mut unique_services = HashSet::new();
    if !services_setting.is_empty() && services_setting != "null" {
        for service in services_setting.split(':') {
            if !valid_service_component(service) {
                return Err("Android 无障碍服务列表格式无效。".to_owned());
            }
            unique_services.insert(service);
            if unique_services.len() > MAX_ANDROID_ACCESSIBILITY_SERVICES {
                return Err("Android 无障碍服务数量超过限制。".to_owned());
            }
        }
    }

    let summary = AndroidAccessibilityServiceSummary {
        accessibility_enabled,
        configured_service_count: unique_services.len(),
    };
    summary.validate()?;
    Ok(summary)
}

fn valid_service_component(value: &str) -> bool {
    let Some((package, class)) = value.split_once('/') else {
        return false;
    };
    !package.is_empty()
        && !class.is_empty()
        && !class.contains('/')
        && package
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.'))
        && class
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'$'))
}
