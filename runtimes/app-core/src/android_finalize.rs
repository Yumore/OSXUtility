pub const ANDROID_FINISH_CONFIRMATION: &str = "我已核对手机和备份，确认恢复插电常亮并返回桌面。";
pub const ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION: &str =
    "我已核对手机和备份，确认仅恢复插电常亮，不返回桌面。";
pub const ANDROID_DEV_OFF_CONFIRMATION: &str =
    "我已确认关闭开发者选项和 USB 调试会断开电脑连接，且需在手机上重新开启。";

use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidFinalizeInspection {
    pub stay_on_while_plugged_in: Option<u8>,
    pub development_options_enabled: Option<bool>,
    pub usb_debugging_enabled: Option<bool>,
    pub wireless_debugging_enabled: Option<bool>,
}

impl AndroidFinalizeInspection {
    pub fn needs_manual_developer_options_review(&self) -> bool {
        self.development_options_enabled == Some(true)
            || self.usb_debugging_enabled == Some(true)
            || self.wireless_debugging_enabled == Some(true)
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidFinishPlan {
    device_identity_digest: String,
    source_backup_id: String,
    expected_stay_on: u8,
    desired_stay_on: u8,
}

impl fmt::Debug for AndroidFinishPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidFinishPlan")
            .field("device_identity_digest", &"<redacted>")
            .field("source_backup_id", &self.source_backup_id)
            .field("expected_stay_on", &self.expected_stay_on)
            .field("desired_stay_on", &self.desired_stay_on)
            .finish()
    }
}

impl AndroidFinishPlan {
    pub fn new(
        device_identity_digest: String,
        source_backup_id: String,
        expected_stay_on: u8,
        desired_stay_on: u8,
    ) -> Self {
        Self {
            device_identity_digest,
            source_backup_id,
            expected_stay_on,
            desired_stay_on,
        }
    }

    pub fn source_backup_id(&self) -> &str {
        &self.source_backup_id
    }

    pub fn expected_stay_on(&self) -> u8 {
        self.expected_stay_on
    }

    pub fn desired_stay_on(&self) -> u8 {
        self.desired_stay_on
    }

    pub fn is_bound_to(&self, device_identity_digest: &str) -> bool {
        self.device_identity_digest == device_identity_digest
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidStayAwakeRestorePlan {
    device_identity_digest: String,
    source_backup_id: String,
    expected_stay_on: u8,
    desired_stay_on: u8,
}

impl fmt::Debug for AndroidStayAwakeRestorePlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidStayAwakeRestorePlan")
            .field("device_identity_digest", &"<redacted>")
            .field("source_backup_id", &self.source_backup_id)
            .field("expected_stay_on", &self.expected_stay_on)
            .field("desired_stay_on", &self.desired_stay_on)
            .finish()
    }
}

impl AndroidStayAwakeRestorePlan {
    pub fn new(
        device_identity_digest: String,
        source_backup_id: String,
        expected_stay_on: u8,
        desired_stay_on: u8,
    ) -> Self {
        Self {
            device_identity_digest,
            source_backup_id,
            expected_stay_on,
            desired_stay_on,
        }
    }

    pub fn source_backup_id(&self) -> &str {
        &self.source_backup_id
    }

    pub fn expected_stay_on(&self) -> u8 {
        self.expected_stay_on
    }

    pub fn desired_stay_on(&self) -> u8 {
        self.desired_stay_on
    }

    pub fn is_bound_to(&self, device_identity_digest: &str) -> bool {
        self.device_identity_digest == device_identity_digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidStayAwakeRestoreResult {
    pub pre_restore_backup_id: Option<String>,
    pub restored_stay_on: u8,
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidDeveloperShutdownPlan {
    device_identity_digest: String,
    development_options_enabled: bool,
    usb_debugging_enabled: bool,
    wireless_debugging_enabled: bool,
}

impl fmt::Debug for AndroidDeveloperShutdownPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidDeveloperShutdownPlan")
            .field("device_identity_digest", &"<redacted>")
            .field(
                "development_options_enabled",
                &self.development_options_enabled,
            )
            .field("usb_debugging_enabled", &self.usb_debugging_enabled)
            .field(
                "wireless_debugging_enabled",
                &self.wireless_debugging_enabled,
            )
            .finish()
    }
}

impl AndroidDeveloperShutdownPlan {
    pub fn new(
        device_identity_digest: String,
        development_options_enabled: bool,
        usb_debugging_enabled: bool,
        wireless_debugging_enabled: bool,
    ) -> Self {
        Self {
            device_identity_digest,
            development_options_enabled,
            usb_debugging_enabled,
            wireless_debugging_enabled,
        }
    }

    pub fn development_options_enabled(&self) -> bool {
        self.development_options_enabled
    }

    pub fn usb_debugging_enabled(&self) -> bool {
        self.usb_debugging_enabled
    }

    pub fn wireless_debugging_enabled(&self) -> bool {
        self.wireless_debugging_enabled
    }

    pub fn has_changes(&self) -> bool {
        self.development_options_enabled
            || self.usb_debugging_enabled
            || self.wireless_debugging_enabled
    }

    pub fn is_bound_to(&self, device_identity_digest: &str) -> bool {
        self.device_identity_digest == device_identity_digest
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidUsbDebuggingShutdownState {
    AlreadyDisabledAtPreflight,
    SettingReadBackDisabledAfterWrite,
    StillEnabled,
    ConnectionUnavailableUnconfirmed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidDeveloperShutdownResult {
    pub wireless_debugging_disabled: bool,
    pub development_options_disabled: bool,
    pub usb_debugging_state: AndroidUsbDebuggingShutdownState,
}

impl AndroidDeveloperShutdownResult {
    pub fn all_reported_settings_disabled(&self) -> bool {
        self.wireless_debugging_disabled
            && self.development_options_disabled
            && matches!(
                self.usb_debugging_state,
                AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight
                    | AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite
            )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidFinishResult {
    pub pre_finish_backup_id: Option<String>,
    pub restored_stay_on: u8,
    /// Whether Android accepted the fixed HOME key event; the current API does not verify the
    /// foreground activity after sending it.
    pub home_event_sent: bool,
    pub developer_options_enabled: Option<bool>,
}
