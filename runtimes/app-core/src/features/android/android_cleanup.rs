use std::collections::HashSet;
use std::fmt;

pub const MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES: usize = 64 * 1024;
const MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_PACKAGES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidCleanupComponentKind {
    SystemAds,
    QuickApp,
}

impl AndroidCleanupComponentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::SystemAds => "系统广告组件",
            Self::QuickApp => "快应用组件",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidObservedState {
    Enabled,
    Suspended,
    Disabled,
    Unknown,
}

impl AndroidObservedState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Enabled => "运行中 / 未挂起",
            Self::Suspended => "已挂起",
            Self::Disabled => "已停用",
            Self::Unknown => "状态未知",
        }
    }
}

/// Aggregate status for the fixed package names that policy forbids suspending.
/// Individual package names are intentionally not included in this report.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AndroidBlockedPackageSummary {
    pub package_count: usize,
    pub suspended_count: usize,
    pub not_suspended_count: usize,
    pub not_installed_for_user_0_count: usize,
    pub unknown_count: usize,
}

/// A bounded package list parsed from the legacy `suspended.txt` format.
/// Package names are exposed only through the explicit getter and are redacted in diagnostics.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidLegacySuspendedBackup {
    package_names: Vec<String>,
}

impl AndroidLegacySuspendedBackup {
    pub fn parse(input: &[u8]) -> Result<Self, String> {
        if input.len() > MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES {
            return Err("旧版 Android 挂起备份超过 64 KiB 限制。".to_owned());
        }

        let input = input.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(input);
        let text = std::str::from_utf8(input)
            .map_err(|_| "旧版 Android 挂起备份不是有效 UTF-8。".to_owned())?;
        let mut package_names = Vec::new();
        let mut seen = HashSet::new();

        for line in text.lines() {
            let package_name = line.trim();
            if package_name.is_empty() {
                continue;
            }
            if !is_android_package_name(package_name) {
                return Err("旧版 Android 挂起备份包含无效包名。".to_owned());
            }

            if seen.insert(package_name.to_ascii_lowercase()) {
                if package_names.len() >= MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_PACKAGES {
                    return Err("旧版 Android 挂起备份唯一包名超过 128 项限制。".to_owned());
                }
                package_names.push(package_name.to_owned());
            }
        }

        Ok(Self { package_names })
    }

    pub fn package_names(&self) -> &[String] {
        &self.package_names
    }
}

impl fmt::Debug for AndroidLegacySuspendedBackup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidLegacySuspendedBackup")
            .field("package_count", &self.package_names.len())
            .field("package_names", &"<redacted>")
            .finish()
    }
}

fn is_android_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
                && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

/// Package names are allowlisted by the bundled Android-cleanad policy. Unknown APKs are never
/// eligible for a bulk suspend operation.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidCleanupComponent {
    pub package_name: String,
    pub display_name: String,
    pub brand_family: String,
    pub kind: AndroidCleanupComponentKind,
    pub state: AndroidObservedState,
    pub running: Option<bool>,
    pub suspension_supported: bool,
    pub protected_reason: Option<String>,
}

impl fmt::Debug for AndroidCleanupComponent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidCleanupComponent")
            .field("package_name", &"<redacted>")
            .field("display_name", &self.display_name)
            .field("brand_family", &self.brand_family)
            .field("kind", &self.kind)
            .field("state", &self.state)
            .field("running", &self.running)
            .field("suspension_supported", &self.suspension_supported)
            .field("protected_reason", &self.protected_reason)
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidCleanupChange {
    pub package_name: String,
    pub display_name: String,
    pub expected_state: AndroidObservedState,
    pub desired_suspended: bool,
    /// Present only for Xiaomi MSA packages when the device exposes the complete connectivity
    /// interface and the current package-level network policy can be read exactly.
    pub network_access: Option<AndroidCleanupNetworkChange>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidCleanupNetworkChange {
    pub expected_enabled: bool,
    pub desired_enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidCleanupSkipReason {
    AlreadySuspended,
    Disabled,
    NotInCurrentPolicy,
    NotInstalled,
    NotTested,
    ProtectedByPolicy,
    BlockedByPolicy,
    AlreadyAtBackupState,
    UnsupportedBackupRecord,
    LegacyMsaNetworkStateUnknown,
}

impl AndroidCleanupSkipReason {
    pub fn label(self) -> &'static str {
        match self {
            Self::AlreadySuspended => "组件已经挂起",
            Self::Disabled => "组件当前已停用",
            Self::NotInCurrentPolicy => "不在当前受支持策略中",
            Self::NotInstalled => "备份中的组件当前未安装",
            Self::NotTested => "该组件未通过挂起行为验证",
            Self::ProtectedByPolicy => "组件受保护策略限制",
            Self::BlockedByPolicy => "组件位于禁止挂起名单",
            Self::AlreadyAtBackupState => "当前状态已与备份目标一致",
            Self::UnsupportedBackupRecord => "此恢复入口只处理组件挂起记录",
            Self::LegacyMsaNetworkStateUnknown => {
                "旧备份未记录 MSA 联网状态；为避免覆盖未知值，已跳过"
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidCleanupSkippedRecordKind {
    UiToggle,
    NotificationChannel,
    QuickAppService,
    GlobalSetting,
    PackageNetworkAccess,
}

impl AndroidCleanupSkippedRecordKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::UiToggle => "界面开关备份",
            Self::NotificationChannel => "通知渠道备份",
            Self::QuickAppService => "快应用服务备份",
            Self::GlobalSetting => "全局设置备份",
            Self::PackageNetworkAccess => "组件联网策略备份",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidCleanupSkippedItem {
    /// A fixed-policy package name when the skipped item is a package; no device serial or path.
    pub package_name: Option<String>,
    /// A policy display label where available. Otherwise the package name is shown.
    pub display_name: Option<String>,
    /// Identifies a non-package record that this component restore flow does not handle.
    pub record_kind: Option<AndroidCleanupSkippedRecordKind>,
    pub reason: AndroidCleanupSkipReason,
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidCleanupPlan {
    /// Binds this preview to one connected device without retaining its serial in logs.
    pub device_identity_digest: String,
    pub source_backup_id: Option<String>,
    /// True when a legacy source file has no device binding and needs a separate user assertion.
    pub unbound_legacy_source: bool,
    pub changes: Vec<AndroidCleanupChange>,
    pub skipped: Vec<AndroidCleanupSkippedItem>,
    pub warnings: Vec<String>,
}

impl fmt::Debug for AndroidCleanupPlan {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidCleanupPlan")
            .field("device_identity_digest", &"<redacted>")
            .field("source_backup_id", &self.source_backup_id)
            .field("unbound_legacy_source", &self.unbound_legacy_source)
            .field("changes", &self.changes.len())
            .field("skipped", &self.skipped.len())
            .field("warnings", &self.warnings.len())
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidCleanupActionResult {
    pub backup_id: String,
    pub completed: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub warnings: Vec<String>,
    pub cancelled: bool,
}

#[cfg(test)]
mod legacy_suspended_backup_tests {
    use super::{AndroidLegacySuspendedBackup, MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES};

    #[test]
    fn parses_utf8_bom_crlf_and_empty_lines() {
        let backup = AndroidLegacySuspendedBackup::parse(
            b"\xEF\xBB\xBFcom.example.first\r\n\r\ncom.example.second\r\n",
        )
        .expect("valid legacy package list");

        assert_eq!(
            backup.package_names(),
            &[
                "com.example.first".to_owned(),
                "com.example.second".to_owned()
            ][..]
        );
    }

    #[test]
    fn rejects_malformed_package_names_and_invalid_utf8() {
        let invalid_inputs: [&[u8]; 4] = [
            b"not-a-package",
            b"com..invalid",
            b"com.example/bad",
            b"com.example\n\xFF",
        ];
        for input in invalid_inputs {
            assert!(AndroidLegacySuspendedBackup::parse(input).is_err());
        }
        assert!(AndroidLegacySuspendedBackup::parse(b"com.2example.app").is_err());
    }

    #[test]
    fn accepts_64_kib_and_rejects_larger_input() {
        let mut at_limit = b"com.example.allowed\n".to_vec();
        at_limit.resize(MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES, b'\n');
        assert!(AndroidLegacySuspendedBackup::parse(&at_limit).is_ok());

        let input = vec![b'x'; MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES + 1];

        assert!(AndroidLegacySuspendedBackup::parse(&input).is_err());
    }

    #[test]
    fn accepts_128_unique_packages_and_rejects_129() {
        let names = (0..128)
            .map(|index| format!("com.example.pkg{index}"))
            .collect::<Vec<_>>();
        let input = names.join("\n");

        let backup = AndroidLegacySuspendedBackup::parse(input.as_bytes())
            .expect("128 unique packages are within the bound");
        assert_eq!(backup.package_names().len(), 128);

        let too_many = format!("{input}\ncom.example.pkg128");
        assert!(AndroidLegacySuspendedBackup::parse(too_many.as_bytes()).is_err());
    }

    #[test]
    fn deduplicates_package_names_case_insensitively_and_redacts_debug() {
        let backup = AndroidLegacySuspendedBackup::parse(
            b"com.example.PrivateApp\nCOM.EXAMPLE.privateapp\ncom.example.other",
        )
        .expect("valid package list");

        assert_eq!(
            backup.package_names(),
            &[
                "com.example.PrivateApp".to_owned(),
                "com.example.other".to_owned()
            ][..]
        );
        let debug = format!("{backup:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("PrivateApp"));
    }
}
