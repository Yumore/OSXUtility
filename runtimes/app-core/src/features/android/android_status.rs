use serde::Serialize;

use crate::android_backup::AndroidBackupAvailability;

pub const ANDROID_STATUS_SCHEMA_VERSION: u32 = 6;
pub const MAX_ANDROID_STATUS_COMPONENTS: usize = 128;
pub const MAX_ANDROID_STATUS_CHANNELS: usize = 20_000;
pub const MAX_ANDROID_STATUS_CHANNEL_COUNT: usize = 262_144;
pub const MAX_ANDROID_STATUS_JSON_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusConnectionState {
    Device,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusRecipeMatch {
    ExactModel,
    SameBrandFallback,
    Unsupported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusBuildMatch {
    Unspecified,
    Matched,
    Mismatch,
    DeviceVersionUnavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusRecipeImplementation {
    DiagnosticOnly,
    PartiallyMigrated,
    Executable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusRecipeSummary {
    pub match_kind: AndroidStatusRecipeMatch,
    pub build_match: AndroidStatusBuildMatch,
    pub implementation: Option<AndroidStatusRecipeImplementation>,
    pub source_step_count: usize,
    pub mapped_action_count: usize,
    pub safe_mode: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusComponentKind {
    SystemAds,
    QuickApp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusComponentState {
    Enabled,
    Suspended,
    Disabled,
    Unknown,
}

/// A fixed-policy component summary. Package names and raw device output are deliberately omitted.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusComponent {
    pub display_name: String,
    pub kind: AndroidStatusComponentKind,
    pub state: AndroidStatusComponentState,
    pub running: Option<bool>,
    pub suspension_supported: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusQuickAppService {
    Enabled,
    Disabled,
    ComponentNotInstalled,
    UnsupportedBrand,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusChannelSkipCounts {
    pub disabled: usize,
    pub deleted: usize,
    pub app_notifications_blocked: usize,
    pub not_marketing: usize,
    pub service_or_system: usize,
    pub protected: usize,
    pub system_locked: usize,
    pub foreground_service: usize,
    pub truncated_id: usize,
    pub unknown: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusNotificationChannels {
    pub candidate_count: usize,
    pub skipped: AndroidStatusChannelSkipCounts,
}

impl AndroidStatusChannelSkipCounts {
    fn total(self) -> usize {
        [
            self.disabled,
            self.deleted,
            self.app_notifications_blocked,
            self.not_marketing,
            self.service_or_system,
            self.protected,
            self.system_locked,
            self.foreground_service,
            self.truncated_id,
            self.unknown,
        ]
        .into_iter()
        .fold(0usize, usize::saturating_add)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusScreenSize {
    pub width: u32,
    pub height: u32,
}

impl AndroidStatusScreenSize {
    /// Mirrors the upstream fold-open heuristic: a near-square reported display is likely open.
    /// This is a geometry hint, not a hinge sensor or definitive fold-state observation.
    pub fn fold_open_likely(self) -> bool {
        let shorter = u64::from(self.width.min(self.height));
        let longer = u64::from(self.width.max(self.height));
        shorter * 5 > longer * 4
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusLockState {
    Locked,
    Unlocked,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidStatusSnapshot {
    pub schema_version: u32,
    pub brand: String,
    pub model: String,
    pub android_release: String,
    pub connection_state: AndroidStatusConnectionState,
    pub recipe: AndroidStatusRecipeSummary,
    /// `None` means the fixed allowlist scan was unavailable; the error text is not serialized.
    pub components: Option<Vec<AndroidStatusComponent>>,
    pub quick_app_service: Option<AndroidStatusQuickAppService>,
    /// Only aggregate counts are included; no package, channel, app label, or notification text.
    pub notification_channels: Option<AndroidStatusNotificationChannels>,
    pub screen: Option<AndroidStatusScreenSize>,
    /// Heuristic from reported display dimensions; `None` means the dimensions were unavailable.
    pub fold_open_likely: Option<bool>,
    /// Tri-state observation from explicit `dumpsys window policy` keyguard booleans.
    pub lock_state: AndroidStatusLockState,
    /// Android's bounded 0..=7 bitmask for staying awake while connected to power.
    pub stay_on_while_plugged_in: Option<u8>,
    /// `None` means the explicit global setting was unavailable or malformed.
    pub developer_options_enabled: Option<bool>,
    /// Coarse, same-device local backup availability; contains no ID, path, or manifest.
    pub backup_availability: AndroidBackupAvailability,
    /// Xiaomi-family input injection permission; `None` means the bounded probe was inconclusive.
    pub input_blocked: Option<bool>,
    /// Names the status sections that could not be read, without exposing device output/errors.
    pub unavailable_sections: Vec<AndroidStatusUnavailableSection>,
    /// States without an independently safe per-field observation remain unconfirmed.
    pub unconfirmed_fields: Vec<AndroidStatusUnconfirmedField>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusUnavailableSection {
    Components,
    QuickAppService,
    NotificationChannels,
    Screen,
    Recipe,
    StayAwake,
    DeveloperOptions,
    BackupAvailability,
}

/// Device states still omitted because the status snapshot has no safe observation for them.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidStatusUnconfirmedField {
    InputBlocked,
}

impl AndroidStatusSnapshot {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != ANDROID_STATUS_SCHEMA_VERSION
            || !valid_text(&self.brand, 64, true)
            || !valid_text(&self.model, 128, false)
            || !valid_text(&self.android_release, 64, true)
            || self.unavailable_sections.len() > 8
            || self.unconfirmed_fields.len() > 1
            || self
                .unconfirmed_fields
                .contains(&AndroidStatusUnconfirmedField::InputBlocked)
                != self.input_blocked.is_none()
            || self
                .components
                .as_ref()
                .is_some_and(|items| items.len() > MAX_ANDROID_STATUS_COMPONENTS)
            || self.notification_channels.is_some_and(|channels| {
                channels.candidate_count > MAX_ANDROID_STATUS_CHANNELS
                    || channels.skipped.total() > MAX_ANDROID_STATUS_CHANNEL_COUNT
            })
            || self.recipe.source_step_count > 32
            || self.recipe.mapped_action_count > 256
            || self.stay_on_while_plugged_in.is_some_and(|value| value > 7)
            || self
                .unavailable_sections
                .iter()
                .filter(|section| **section == AndroidStatusUnavailableSection::StayAwake)
                .count()
                > 1
            || self
                .unavailable_sections
                .contains(&AndroidStatusUnavailableSection::StayAwake)
                != self.stay_on_while_plugged_in.is_none()
            || self
                .unavailable_sections
                .iter()
                .filter(|section| **section == AndroidStatusUnavailableSection::DeveloperOptions)
                .count()
                > 1
            || self
                .unavailable_sections
                .contains(&AndroidStatusUnavailableSection::DeveloperOptions)
                != self.developer_options_enabled.is_none()
            || self
                .unavailable_sections
                .iter()
                .filter(|section| **section == AndroidStatusUnavailableSection::BackupAvailability)
                .count()
                > 1
            || self
                .unavailable_sections
                .contains(&AndroidStatusUnavailableSection::BackupAvailability)
                != (self.backup_availability == AndroidBackupAvailability::Unknown)
            || self
                .screen
                .is_some_and(|screen| screen.width == 0 || screen.height == 0)
            || self.fold_open_likely != self.screen.map(AndroidStatusScreenSize::fold_open_likely)
        {
            return Err("Android 状态摘要字段无效或超出限制。".to_owned());
        }
        if let Some(components) = &self.components {
            for component in components {
                if !valid_text(&component.display_name, 128, false) {
                    return Err("Android 状态摘要包含无效组件名称。".to_owned());
                }
            }
        }
        let json = serde_json::to_vec(self).map_err(|_| "Android 状态摘要无法编码。".to_owned())?;
        if json.len() > MAX_ANDROID_STATUS_JSON_BYTES {
            return Err("Android 状态摘要超过大小限制。".to_owned());
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(self).map_err(|_| "Android 状态摘要无法编码。".to_owned())
    }
}

/// Parses only the documented Android stay-awake bitmask. Unknown or malformed output is omitted.
pub fn parse_stay_on_while_plugged_in(output: &str) -> Option<u8> {
    const MAX_VALUE_BYTES: usize = 16;
    let value = output.trim();
    if value.is_empty()
        || value.len() > MAX_VALUE_BYTES
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let value = value.parse::<u8>().ok()?;
    (value <= 7).then_some(value)
}

fn valid_text(value: &str, max_bytes: usize, allow_empty: bool) -> bool {
    value.len() <= max_bytes
        && (allow_empty || !value.trim().is_empty())
        && !value.chars().any(char::is_control)
}
