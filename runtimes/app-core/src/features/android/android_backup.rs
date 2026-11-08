use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;

pub const ANDROID_BACKUP_SCHEMA_VERSION: u32 = 3;
pub const ANDROID_BACKUP_PREVIOUS_SCHEMA_VERSION: u32 = 2;
pub const ANDROID_BACKUP_LEGACY_SCHEMA_VERSION: u32 = 1;
pub const MAX_ANDROID_BACKUP_ENTRIES: usize = 4096;
pub const MAX_ANDROID_BACKUP_BYTES: usize = 4 * 1024 * 1024;

/// Coarse local-backup state for an explicitly selected device.
///
/// This intentionally does not carry a backup ID, model, path, or device identifier.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidBackupAvailability {
    AvailableForDevice,
    NoIndexedBackups,
    Unknown,
}

#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidBackupManifest {
    pub schema_version: u32,
    pub backup_id: String,
    /// One-way SHA-256 digest of the device serial. The serial itself is never persisted.
    pub device_identity_digest: String,
    pub model: String,
    pub android_release: String,
    pub created_at_unix_ms: u64,
    pub entries: Vec<AndroidBackupEntry>,
}

impl fmt::Debug for AndroidBackupManifest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidBackupManifest")
            .field("schema_version", &self.schema_version)
            .field("backup_id", &self.backup_id)
            .field("device_identity_digest", &"<redacted>")
            .field("model", &self.model)
            .field("android_release", &self.android_release)
            .field("created_at_unix_ms", &self.created_at_unix_ms)
            .field("entries", &self.entries.len())
            .finish()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "snake_case")]
pub enum AndroidBackupEntry {
    UiToggle {
        page_id: String,
        target_id: String,
        enabled: bool,
    },
    NotificationChannel {
        package_name: String,
        channel_id: String,
        enabled: bool,
    },
    PackageSuspension {
        package_name: String,
        suspended: bool,
    },
    PackageNetworkAccess {
        package_name: String,
        enabled: bool,
    },
    QuickAppService {
        setting_key: String,
        enabled: bool,
    },
    GlobalSetting {
        key: AndroidBackupGlobalSetting,
        value: u8,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidBackupGlobalSetting {
    StayOnWhilePluggedIn,
}

impl AndroidBackupGlobalSetting {
    fn identifier(self) -> &'static str {
        match self {
            Self::StayOnWhilePluggedIn => "stay_on_while_plugged_in",
        }
    }
}

impl AndroidBackupManifest {
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.schema_version,
            ANDROID_BACKUP_LEGACY_SCHEMA_VERSION
                | ANDROID_BACKUP_PREVIOUS_SCHEMA_VERSION
                | ANDROID_BACKUP_SCHEMA_VERSION
        ) || !is_backup_id(&self.backup_id)
            || !is_sha256_hex(&self.device_identity_digest)
            || !is_safe_text(&self.model, 128)
            || self.model.trim().is_empty()
            || !is_safe_text(&self.android_release, 64)
            || self.android_release.trim().is_empty()
            || self.created_at_unix_ms == 0
            || self.entries.is_empty()
            || self.entries.len() > MAX_ANDROID_BACKUP_ENTRIES
        {
            return Err("Android 备份清单字段无效或超出限制。".to_owned());
        }
        let mut targets = HashSet::with_capacity(self.entries.len());
        for entry in &self.entries {
            let target = match entry {
                AndroidBackupEntry::UiToggle {
                    page_id, target_id, ..
                } if is_safe_text_identifier(page_id, 128)
                    && is_safe_text_identifier(target_id, 256) =>
                {
                    format!(
                        "ui:{}:{page_id}:{}:{target_id}",
                        page_id.len(),
                        target_id.len()
                    )
                }
                AndroidBackupEntry::NotificationChannel {
                    package_name,
                    channel_id,
                    ..
                } if is_android_package_name(package_name)
                    && is_safe_identifier(channel_id, 256) =>
                {
                    format!("channel:{}:{channel_id}", package_name.to_ascii_lowercase())
                }
                AndroidBackupEntry::PackageSuspension { package_name, .. }
                    if is_android_package_name(package_name) =>
                {
                    format!("package:{}", package_name.to_ascii_lowercase())
                }
                AndroidBackupEntry::PackageNetworkAccess { package_name, .. }
                    if self.schema_version == ANDROID_BACKUP_SCHEMA_VERSION
                        && is_android_msa_package_name(package_name) =>
                {
                    format!("package_network:{}", package_name.to_ascii_lowercase())
                }
                AndroidBackupEntry::QuickAppService { setting_key, .. }
                    if is_safe_identifier(setting_key, 128) =>
                {
                    format!("quickapp:{setting_key}")
                }
                AndroidBackupEntry::GlobalSetting { key, value }
                    if self.schema_version >= ANDROID_BACKUP_PREVIOUS_SCHEMA_VERSION
                        && *value <= 7
                        && *key == AndroidBackupGlobalSetting::StayOnWhilePluggedIn =>
                {
                    format!("global:{}", key.identifier())
                }
                _ => return Err("Android 备份包含无效的恢复目标。".to_owned()),
            };
            if !targets.insert(target) {
                return Err("Android 备份包含重复的恢复目标。".to_owned());
            }
        }
        for entry in &self.entries {
            if let AndroidBackupEntry::PackageNetworkAccess { package_name, .. } = entry {
                let package_target = format!("package:{}", package_name.to_ascii_lowercase());
                if !targets.contains(&package_target) {
                    return Err("Android 组件联网记录缺少对应的挂起状态记录。".to_owned());
                }
            }
        }
        let bytes =
            serde_json::to_vec(self).map_err(|_| "Android 备份清单无法编码。".to_owned())?;
        if bytes.len() > MAX_ANDROID_BACKUP_BYTES {
            return Err("Android 备份清单超过大小限制。".to_owned());
        }
        Ok(())
    }
}

pub fn android_device_identity_digest(serial: &str) -> Result<String, String> {
    let serial = serial.trim();
    if serial.is_empty()
        || serial.len() > 256
        || !serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
    {
        return Err("Android 设备标识无效；拒绝生成备份身份。".to_owned());
    }
    let digest = Sha256::digest(serial.as_bytes());
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Returns opaque, stable IDs for a reviewed UI toggle backup. Raw page and control labels are
/// intentionally excluded from the persisted backup identifiers.
pub fn android_ui_toggle_backup_ids(
    owner_package: &str,
    owner_component: &str,
    page_title: &str,
    control_package: &str,
    resource_id: &str,
    class_name: &str,
    label: &str,
) -> (String, String) {
    fn digest_parts(parts: &[&str]) -> String {
        let mut digest = Sha256::new();
        for part in parts {
            digest.update((part.len() as u64).to_be_bytes());
            digest.update(part.as_bytes());
        }
        digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    let page_id = digest_parts(&[
        "antidefender-android-ui-page-v1",
        owner_package,
        owner_component,
        page_title,
    ]);
    let target_id = digest_parts(&[
        "antidefender-android-ui-toggle-v1",
        control_package,
        resource_id,
        class_name,
        label,
    ]);
    (page_id, target_id)
}

fn is_safe_identifier(value: &str, max_len: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max_len
        && !value.chars().any(char::is_control)
        && !value.contains('/')
        && !value.contains('\\')
}

fn is_backup_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

fn is_safe_text(value: &str, max_len: usize) -> bool {
    value.len() <= max_len && !value.chars().any(char::is_control)
}

fn is_safe_text_identifier(value: &str, max_len: usize) -> bool {
    !value.trim().is_empty() && is_safe_text(value, max_len)
}

fn is_android_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn is_android_msa_package_name(value: &str) -> bool {
    value.eq_ignore_ascii_case("com.miui.systemAdSolution")
        || value.eq_ignore_ascii_case("com.miui.msa.global")
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
