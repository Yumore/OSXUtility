use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;

pub const ANDROID_QUICKAPP_SERVICE_SETTING_KEY: &str = "switch_quick_app_service";
pub const ANDROID_QUICKAPP_SERVICE_CONFIRMATION: &str =
    "我已查看预览，确认切换 Vivo 快应用服务；若目标为关闭，同时停止 com.vivo.hybrid。";
pub const MAX_LEGACY_QUICKAPP_BACKUP_BYTES: usize = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyQuickAppBackupWire {
    serial: String,
    key: String,
    original: String,
}

/// Validated, memory-only representation of the upstream quick-app setting backup.
/// It deliberately cannot be serialized, and its debug output never reveals source data.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidLegacyQuickAppSettingBackup {
    desired_enabled: bool,
    source_digest: [u8; 32],
    serial_digest: [u8; 32],
}

impl fmt::Debug for AndroidLegacyQuickAppSettingBackup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidLegacyQuickAppSettingBackup")
            .field("desired_enabled", &self.desired_enabled)
            .field("source_digest", &"<redacted>")
            .field("serial_digest", &"<redacted>")
            .finish()
    }
}

impl AndroidLegacyQuickAppSettingBackup {
    /// Parses only the exact three-field format emitted by the legacy AndroidAdCleaner tool.
    pub fn parse(bytes: &[u8], expected_serial: &str) -> Result<Self, &'static str> {
        if bytes.is_empty() || bytes.len() > MAX_LEGACY_QUICKAPP_BACKUP_BYTES {
            return Err("旧版快应用备份为空或超过大小限制。");
        }
        if expected_serial.is_empty()
            || expected_serial.len() > 256
            || expected_serial.chars().any(char::is_control)
        {
            return Err("设备序列号参数无效；未读取或恢复旧版备份。");
        }
        let backup: LegacyQuickAppBackupWire =
            serde_json::from_slice(bytes).map_err(|_| "旧版快应用备份字段不符合受支持格式。")?;
        if backup.serial.is_empty()
            || backup.serial.len() > 256
            || backup.serial.chars().any(char::is_control)
        {
            return Err("旧版快应用备份缺少有效设备绑定。");
        }
        if backup.serial != expected_serial {
            return Err("旧版快应用备份与指定设备不匹配；未生成恢复计划。");
        }
        if backup.key != ANDROID_QUICKAPP_SERVICE_SETTING_KEY {
            return Err("旧版快应用备份不是受支持的设置项；未生成恢复计划。");
        }
        let desired_enabled = match backup.original.as_str() {
            "0" => false,
            "1" => true,
            _ => return Err("旧版快应用备份的原值无效；未生成恢复计划。"),
        };
        Ok(Self {
            desired_enabled,
            source_digest: Sha256::digest(bytes).into(),
            serial_digest: Sha256::digest(expected_serial.as_bytes()).into(),
        })
    }

    pub fn desired_enabled(&self) -> bool {
        self.desired_enabled
    }

    fn source_digest(&self) -> [u8; 32] {
        self.source_digest
    }

    pub fn is_bound_to_serial(&self, serial: &str) -> bool {
        self.serial_digest == <[u8; 32]>::from(Sha256::digest(serial.as_bytes()))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidQuickAppHandlerRecognition {
    Recognized,
    NotRecognized,
    Unknown,
}

impl AndroidQuickAppHandlerRecognition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recognized => "识别到固定清单处理器",
            Self::NotRecognized => "未识别到固定清单处理器",
            Self::Unknown => "未知",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidQuickAppServiceState {
    Enabled,
    Disabled,
    ComponentNotInstalled,
    UnsupportedBrand,
    Unknown,
}

impl AndroidQuickAppServiceState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enabled => "快应用服务已开启",
            Self::Disabled => "快应用服务已关闭",
            Self::ComponentNotInstalled => "未安装 Vivo 快应用组件",
            Self::UnsupportedBrand => "该品牌没有受支持的快应用服务开关",
            Self::Unknown => "快应用服务状态未知",
        }
    }

    pub fn enabled(self) -> Option<bool> {
        match self {
            Self::Enabled => Some(true),
            Self::Disabled => Some(false),
            Self::ComponentNotInstalled | Self::UnsupportedBrand | Self::Unknown => None,
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidQuickAppServicePlan {
    /// One-way digest binding the preview to the explicitly selected device.
    device_identity_digest: String,
    /// State observed when the plan was created.
    expected_enabled: bool,
    /// Desired state comes from a fixed disable operation or a validated backup entry.
    desired_enabled: bool,
    /// Restore plans retain their source backup ID for audit and revalidation.
    source_backup_id: Option<String>,
    /// Legacy restore plans are bound to the validated source bytes in memory only.
    legacy_source_digest: Option<[u8; 32]>,
}

impl fmt::Debug for AndroidQuickAppServicePlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidQuickAppServicePlan")
            .field("device_identity_digest", &"<redacted>")
            .field("expected_enabled", &self.expected_enabled)
            .field("desired_enabled", &self.desired_enabled)
            .field("source_backup_id", &self.source_backup_id)
            .field(
                "legacy_source_digest",
                &self.legacy_source_digest.map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl AndroidQuickAppServicePlan {
    pub fn for_disable(device_identity_digest: String, expected_enabled: bool) -> Self {
        Self {
            device_identity_digest,
            expected_enabled,
            desired_enabled: false,
            source_backup_id: None,
            legacy_source_digest: None,
        }
    }

    pub fn for_restore(
        device_identity_digest: String,
        expected_enabled: bool,
        desired_enabled: bool,
        source_backup_id: String,
    ) -> Self {
        Self {
            device_identity_digest,
            expected_enabled,
            desired_enabled,
            source_backup_id: Some(source_backup_id),
            legacy_source_digest: None,
        }
    }

    pub fn for_legacy_restore(
        device_identity_digest: String,
        expected_enabled: bool,
        source: &AndroidLegacyQuickAppSettingBackup,
    ) -> Self {
        Self {
            device_identity_digest,
            expected_enabled,
            desired_enabled: source.desired_enabled(),
            source_backup_id: None,
            legacy_source_digest: Some(source.source_digest()),
        }
    }

    pub fn requires_confirmation(&self) -> bool {
        self.expected_enabled != self.desired_enabled
    }

    /// Disabling the Vivo service also force-stops its fixed package after state verification.
    pub fn force_stop_required(&self) -> bool {
        self.expected_enabled && !self.desired_enabled
    }

    pub fn expected_enabled(&self) -> bool {
        self.expected_enabled
    }

    pub fn desired_enabled(&self) -> bool {
        self.desired_enabled
    }

    pub fn source_backup_id(&self) -> Option<&str> {
        self.source_backup_id.as_deref()
    }

    pub fn is_bound_to_legacy_source(&self, source: &AndroidLegacyQuickAppSettingBackup) -> bool {
        self.legacy_source_digest == Some(source.source_digest())
    }

    pub fn requires_legacy_source(&self) -> bool {
        self.legacy_source_digest.is_some()
    }

    pub fn is_bound_to(&self, device_identity_digest: &str) -> bool {
        self.device_identity_digest == device_identity_digest
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidQuickAppServiceResult {
    pub backup_id: Option<String>,
    pub service_enabled: bool,
    /// `Some(false)` means the switch was verified but force-stop was not confirmed successful.
    pub force_stopped: Option<bool>,
}

/// Ephemeral, read-only usage data. This type intentionally does not implement `Serialize`.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidQuickAppUsageItem {
    /// Package name comes only from the bundled quick-app allowlist.
    pub package_name: String,
    /// `None` means no matching event was observed and must not be interpreted as zero.
    pub activity_resumed_count: Option<u32>,
}

impl fmt::Debug for AndroidQuickAppUsageItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidQuickAppUsageItem")
            .field("package_name", &"<redacted>")
            .field("activity_resumed_count", &"<redacted>")
            .finish()
    }
}

/// A single in-memory snapshot of fixed-allowlist usage events.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidQuickAppUsageReport {
    pub items: Vec<AndroidQuickAppUsageItem>,
}

impl AndroidQuickAppUsageReport {
    pub fn has_observed_events(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.activity_resumed_count.is_some())
    }
}

#[cfg(test)]
mod legacy_quickapp_backup_tests {
    use super::{AndroidLegacyQuickAppSettingBackup, MAX_LEGACY_QUICKAPP_BACKUP_BYTES};

    const VALID_ENABLED: &[u8] =
        br#"{"serial":"device-123","key":"switch_quick_app_service","original":"1"}"#;

    #[test]
    fn parses_exact_supported_schema_and_binds_serial() {
        let backup =
            AndroidLegacyQuickAppSettingBackup::parse(VALID_ENABLED, "device-123").unwrap();

        assert!(backup.desired_enabled());
        assert!(backup.is_bound_to_serial("device-123"));
        assert!(!backup.is_bound_to_serial("device-456"));
        assert!(!format!("{backup:?}").contains("device-123"));
    }

    #[test]
    fn restore_plan_is_bound_to_the_exact_legacy_source_bytes() {
        let backup =
            AndroidLegacyQuickAppSettingBackup::parse(VALID_ENABLED, "device-123").unwrap();
        let changed = AndroidLegacyQuickAppSettingBackup::parse(
            br#"{"serial":"device-123","key":"switch_quick_app_service","original":"0"}"#,
            "device-123",
        )
        .unwrap();
        let plan = super::AndroidQuickAppServicePlan::for_legacy_restore(
            "device-digest".to_owned(),
            false,
            &backup,
        );

        assert!(plan.is_bound_to_legacy_source(&backup));
        assert!(!plan.is_bound_to_legacy_source(&changed));
        assert!(plan.requires_legacy_source());
        assert!(!format!("{plan:?}").contains("device-123"));
    }

    #[test]
    fn rejects_wrong_serial_key_value_and_unknown_fields() {
        assert!(AndroidLegacyQuickAppSettingBackup::parse(VALID_ENABLED, "other-device").is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(
            br#"{"serial":"device-123","key":"other","original":"1"}"#,
            "device-123"
        )
        .is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(
            br#"{"serial":"device-123","key":"switch_quick_app_service","original":"2"}"#,
            "device-123"
        )
        .is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(
            br#"{"serial":"device-123","key":"switch_quick_app_service","original":"1","extra":true}"#,
            "device-123"
        )
        .is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(
            br#"{"serial":"device-123","serial":"device-123","key":"switch_quick_app_service","original":"1"}"#,
            "device-123"
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_or_oversized_input_without_debugging_source() {
        assert!(AndroidLegacyQuickAppSettingBackup::parse(b"", "device-123").is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(
            &vec![b' '; MAX_LEGACY_QUICKAPP_BACKUP_BYTES + 1],
            "device-123"
        )
        .is_err());
        assert!(AndroidLegacyQuickAppSettingBackup::parse(VALID_ENABLED, "device\n123").is_err());
    }
}

impl fmt::Debug for AndroidQuickAppUsageReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidQuickAppUsageReport")
            .field("item_count", &self.items.len())
            .field("usage_data", &"<redacted>")
            .finish()
    }
}
