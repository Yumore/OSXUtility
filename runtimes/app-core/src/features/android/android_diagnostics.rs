use crate::android_status::{
    AndroidStatusBuildMatch, AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch,
    AndroidStatusScreenSize, AndroidStatusUnconfirmedField,
};
use std::fmt;

const MAX_ANDROID_UI_LIST_ITEMS: usize = 128;
const MAX_ANDROID_UI_LIST_ITEM_BYTES: usize = 512;
const MAX_ANDROID_UI_LIST_TOTAL_BYTES: usize = 32 * 1024;
pub const MAX_ANDROID_UI_SCAN_PAGES: usize = 60;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidDeviceLockState {
    Locked,
    Unlocked,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidInputInjectionStatus {
    NotApplicable,
    NoDenialObserved,
    Blocked,
    Unknown,
}

/// A bounded device and recipe summary for the read-only `android check` command.
///
/// Device properties that could not be read are represented as `None`. Lock state is tri-state
/// and comes only from explicit keyguard booleans. Fold state is a screen-geometry estimate, not a
/// hinge sensor. Xiaomi input permission is reported only from the bounded KEYCODE_UNKNOWN probe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidDeviceCheckSummary {
    pub brand: Option<String>,
    pub model: Option<String>,
    pub android_release: Option<String>,
    pub build: Option<String>,
    pub vendor_os_version: Option<String>,
    pub lock_state: AndroidDeviceLockState,
    pub screen_size: Option<AndroidStatusScreenSize>,
    pub input_injection_status: AndroidInputInjectionStatus,
    pub stay_on_while_plugged_in: Option<u8>,
    pub developer_options_enabled: Option<bool>,
    pub recipe_catalog_available: bool,
    pub recipe_match: AndroidStatusRecipeMatch,
    pub build_match: AndroidStatusBuildMatch,
    pub implementation: Option<AndroidStatusRecipeImplementation>,
    pub source_step_count: usize,
    pub mapped_action_count: usize,
    pub recipe_coverage: Option<crate::android_recipe_runner::AndroidRecipeCoverageReport>,
    pub safe_mode: bool,
    pub unconfirmed_fields: Vec<AndroidStatusUnconfirmedField>,
}

impl AndroidDeviceCheckSummary {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_optional_text(&self.brand, 64)
            || !valid_optional_text(&self.model, 128)
            || !valid_optional_text(&self.android_release, 64)
            || !valid_optional_text(&self.build, 256)
            || !valid_optional_text(&self.vendor_os_version, 256)
            || self.source_step_count > 32
            || self.mapped_action_count > 256
            || self.recipe_coverage.as_ref().is_some_and(|report| {
                !self.recipe_catalog_available
                    || report.steps.len() != self.source_step_count
                    || report.executable_step_count.checked_add(report.unsupported_step_count)
                        != Some(self.source_step_count)
            })
            || self.screen_size.is_some_and(|screen| {
                screen.width == 0
                    || screen.height == 0
                    || screen.width > 16_384
                    || screen.height > 16_384
            })
            || self.stay_on_while_plugged_in.is_some_and(|value| value > 7)
            || self.unconfirmed_fields.len() > 1
            || self
                .unconfirmed_fields
                .contains(&AndroidStatusUnconfirmedField::InputBlocked)
                != (self.input_injection_status == AndroidInputInjectionStatus::Unknown)
            || (!self.recipe_catalog_available
                && (self.recipe_match != AndroidStatusRecipeMatch::Unsupported
                    || self.build_match != AndroidStatusBuildMatch::DeviceVersionUnavailable
                    || self.implementation.is_some()
                    || self.source_step_count != 0
                    || self.mapped_action_count != 0
                    || !self.safe_mode))
        {
            return Err("Android 检查摘要字段无效或超出限制。".to_owned());
        }
        Ok(())
    }
}

/// Parses only explicit keyguard booleans from `dumpsys window policy` output.
/// Missing, malformed, oversized, or conflicting fields are never guessed.
pub fn parse_android_device_lock_state(output: &str) -> AndroidDeviceLockState {
    const MAX_WINDOW_POLICY_BYTES: usize = 4 * 1024 * 1024;
    const FIELDS: [&str; 2] = ["mShowingLockscreen", "mKeyguardShowing"];
    if output.is_empty() || output.len() > MAX_WINDOW_POLICY_BYTES {
        return AndroidDeviceLockState::Unknown;
    }

    let mut observed = None;
    let mut found_field = false;
    for line in output.lines() {
        for field in FIELDS {
            for (offset, _) in line.match_indices(field) {
                let before_is_boundary = offset == 0
                    || !line[..offset].chars().next_back().is_some_and(|character| {
                        character.is_ascii_alphanumeric() || character == '_'
                    });
                if !before_is_boundary {
                    continue;
                }
                found_field = true;
                let suffix = line[offset + field.len()..].trim_start();
                let Some(value) = suffix
                    .strip_prefix('=')
                    .or_else(|| suffix.strip_prefix(':'))
                    .map(str::trim_start)
                else {
                    return AndroidDeviceLockState::Unknown;
                };
                let parsed = if let Some(rest) = value.strip_prefix("true") {
                    (is_boolean_value_boundary(rest)).then_some(true)
                } else if let Some(rest) = value.strip_prefix("false") {
                    (is_boolean_value_boundary(rest)).then_some(false)
                } else {
                    None
                };
                let Some(parsed) = parsed else {
                    return AndroidDeviceLockState::Unknown;
                };
                if observed.is_some_and(|previous| previous != parsed) {
                    return AndroidDeviceLockState::Unknown;
                }
                observed = Some(parsed);
            }
        }
    }

    if !found_field {
        return AndroidDeviceLockState::Unknown;
    }
    match observed {
        Some(true) => AndroidDeviceLockState::Locked,
        Some(false) => AndroidDeviceLockState::Unlocked,
        None => AndroidDeviceLockState::Unknown,
    }
}

fn is_boolean_value_boundary(rest: &str) -> bool {
    rest.chars().next().map_or(true, |character| {
        character.is_whitespace() || matches!(character, ',' | '}' | ']' | ';')
    })
}

/// A privacy-reduced result for parsing the currently visible Android UI hierarchy.
/// It contains aggregate counts only; node text, IDs, packages and raw XML are omitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidUiCheckSummary {
    pub screen_width: u32,
    pub screen_height: u32,
    pub node_count: usize,
    pub visible_node_count: usize,
    pub enabled_node_count: usize,
    pub toggle_like_node_count: usize,
}

impl AndroidUiCheckSummary {
    pub fn validate(&self) -> Result<(), String> {
        if self.screen_width == 0
            || self.screen_height == 0
            || self.screen_width > 16_384
            || self.screen_height > 16_384
            || self.node_count == 0
            || self.node_count > 20_000
            || self.visible_node_count > self.node_count
            || self.enabled_node_count > self.node_count
            || self.toggle_like_node_count > self.node_count
        {
            return Err("Android 页面检查摘要字段无效或超过限制。".to_owned());
        }
        Ok(())
    }
}

/// One explicitly requested, in-memory visible label from the current Android page.
/// Debug output is redacted because labels can contain personal information.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUiTextEntry {
    pub text: String,
}

impl fmt::Debug for AndroidUiTextEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiTextEntry")
            .field("text", &"<redacted>")
            .finish()
    }
}

/// Read-only state for a standard, accessible toggle on the current Android page.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUiToggleEntry {
    pub label: Option<String>,
    pub checked: Option<bool>,
    pub enabled: bool,
}

impl fmt::Debug for AndroidUiToggleEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiToggleEntry")
            .field("label", &self.label.as_ref().map(|_| "<redacted>"))
            .field("checked", &self.checked)
            .field("enabled", &self.enabled)
            .finish()
    }
}

/// Bounded current-page content for an explicit CLI request. Never persisted by this model.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUiContentSummary {
    pub screen_width: u32,
    pub screen_height: u32,
    pub visible_text: Vec<AndroidUiTextEntry>,
    pub toggles: Vec<AndroidUiToggleEntry>,
    pub hidden_system_ui_text_count: usize,
    pub hidden_unknown_package_text_count: usize,
    pub omitted_text_count: usize,
    pub omitted_toggle_count: usize,
}

impl fmt::Debug for AndroidUiContentSummary {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiContentSummary")
            .field("screen_width", &self.screen_width)
            .field("screen_height", &self.screen_height)
            .field("visible_text_count", &self.visible_text.len())
            .field("toggle_count", &self.toggles.len())
            .field(
                "hidden_system_ui_text_count",
                &self.hidden_system_ui_text_count,
            )
            .field(
                "hidden_unknown_package_text_count",
                &self.hidden_unknown_package_text_count,
            )
            .field("omitted_text_count", &self.omitted_text_count)
            .field("omitted_toggle_count", &self.omitted_toggle_count)
            .field("content", &"<redacted>")
            .finish()
    }
}

impl AndroidUiContentSummary {
    pub fn validate(&self) -> Result<(), String> {
        if self.screen_width == 0
            || self.screen_height == 0
            || self.screen_width > 16_384
            || self.screen_height > 16_384
            || self.visible_text.len() > MAX_ANDROID_UI_LIST_ITEMS
            || self.toggles.len() > MAX_ANDROID_UI_LIST_ITEMS
            || self.hidden_system_ui_text_count > 20_000
            || self.hidden_unknown_package_text_count > 20_000
            || self.omitted_text_count > 20_000
            || self.omitted_toggle_count > 20_000
        {
            return Err("Android 页面内容摘要字段无效或超过限制。".to_owned());
        }
        let mut total_bytes = 0usize;
        for entry in &self.visible_text {
            if !valid_ui_label(&entry.text) {
                return Err("Android 页面文字条目无效或超过限制。".to_owned());
            }
            total_bytes = total_bytes.saturating_add(entry.text.len());
        }
        for entry in &self.toggles {
            if entry
                .label
                .as_ref()
                .is_some_and(|label| !valid_ui_label(label))
            {
                return Err("Android 页面开关标签无效或超过限制。".to_owned());
            }
            total_bytes = total_bytes.saturating_add(entry.label.as_ref().map_or(0, String::len));
        }
        if total_bytes > MAX_ANDROID_UI_LIST_TOTAL_BYTES {
            return Err("Android 页面内容摘要超过 32 KiB 限制。".to_owned());
        }
        Ok(())
    }
}

/// Bounded results from explicitly scanning the visible scrollable page.
/// Labels are retained only in memory and their Debug representation is redacted by the entry type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidUiScanSummary {
    pub pages_scanned: usize,
    pub reached_end: bool,
    pub output_truncated: bool,
    pub toggles: Vec<AndroidUiToggleEntry>,
}

impl AndroidUiScanSummary {
    pub fn validate(&self) -> Result<(), String> {
        if self.pages_scanned == 0
            || self.pages_scanned > MAX_ANDROID_UI_SCAN_PAGES
            || self.toggles.len() > MAX_ANDROID_UI_LIST_ITEMS
        {
            return Err("Android 页面扫描摘要字段无效或超过限制。".to_owned());
        }
        let mut total_bytes = 0usize;
        for entry in &self.toggles {
            if entry
                .label
                .as_ref()
                .is_some_and(|label| !valid_ui_label(label))
            {
                return Err("Android 页面扫描开关标签无效或超过限制。".to_owned());
            }
            total_bytes = total_bytes.saturating_add(entry.label.as_ref().map_or(0, String::len));
        }
        if total_bytes > MAX_ANDROID_UI_LIST_TOTAL_BYTES {
            return Err("Android 页面扫描摘要超过 32 KiB 限制。".to_owned());
        }
        Ok(())
    }
}

fn valid_ui_label(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= MAX_ANDROID_UI_LIST_ITEM_BYTES
        && !value.chars().any(char::is_control)
}

fn valid_optional_text(value: &Option<String>, max_bytes: usize) -> bool {
    value.as_ref().map_or(true, |value| {
        value.len() <= max_bytes && !value.trim().is_empty() && !value.chars().any(char::is_control)
    })
}
