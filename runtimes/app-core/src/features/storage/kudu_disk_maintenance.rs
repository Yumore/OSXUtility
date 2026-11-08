use serde::{Deserialize, Serialize};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const SEVEN_DAYS_MS: i64 = 7 * DAY_MS;
const THIRTY_DAYS_MS: i64 = 30 * DAY_MS;
const RECOMMEND_DISCARD_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrimMediaType {
    Ssd,
    Nvme,
    Hdd,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrimSupport {
    Supported,
    Disabled,
    Unsupported,
    MacosManaged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrimStatus {
    RecentlyTrimmed,
    Ok,
    Recommended,
    NotApplicable,
    Disabled,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrimEncryptionStatus {
    On,
    Off,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimDriveInfo {
    pub id: String,
    pub letter: Option<char>,
    pub label: String,
    pub total_size: u64,
    pub free_space: u64,
    pub media_type: TrimMediaType,
    pub bus_type: Option<String>,
    pub filesystem: Option<String>,
    #[serde(default)]
    pub is_fixed: bool,
    pub is_removable: bool,
    pub is_encrypted: bool,
    #[serde(default)]
    pub bitlocker_status: TrimEncryptionStatus,
    pub trim_support: TrimSupport,
    pub status: TrimStatus,
    pub status_reason: String,
    pub last_trim_at: Option<i64>,
    pub estimated_discard_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimRunResult {
    pub drive_id: String,
    pub success: bool,
    pub needs_admin: bool,
    pub throttled: bool,
    pub duration_ms: u64,
    pub exit_code: Option<i32>,
    pub summary: String,
    pub log: String,
    pub timestamp: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimProgress {
    pub drive_id: String,
    pub phase: TrimProgressPhase,
    pub percent: i16,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TrimProgressPhase {
    Starting,
    Running,
    Done,
    Failed,
}

pub trait KuduDiskMaintenanceProvider: Send + Sync {
    fn list_drives(&self) -> Result<Vec<TrimDriveInfo>, String>;
    fn run_trim_batch(
        &self,
        drive_ids: &[String],
        progress: &dyn Fn(TrimProgress),
    ) -> Result<Vec<TrimRunResult>, String>;
}

pub fn is_selectable(drive: &TrimDriveInfo) -> bool {
    matches!(drive.media_type, TrimMediaType::Ssd | TrimMediaType::Nvme)
        && drive.trim_support == TrimSupport::Supported
        && drive.is_fixed
        && !drive.is_removable
}

pub fn compute_status(
    trim_support: TrimSupport,
    media_type: TrimMediaType,
    is_removable: bool,
    last_trim_at: Option<i64>,
    estimated_discard_bytes: Option<u64>,
    now: i64,
) -> (TrimStatus, String) {
    if trim_support == TrimSupport::MacosManaged {
        return (
            TrimStatus::NotApplicable,
            "Managed by macOS — TRIM runs automatically on Apple SSDs.".to_owned(),
        );
    }
    if media_type == TrimMediaType::Hdd {
        return (
            TrimStatus::NotApplicable,
            "HDDs do not benefit from TRIM.".to_owned(),
        );
    }
    if is_removable {
        return (
            TrimStatus::NotApplicable,
            "Removable drive — TRIM is not recommended.".to_owned(),
        );
    }
    if trim_support == TrimSupport::Unsupported {
        return (
            TrimStatus::Disabled,
            "The filesystem or device does not support TRIM/DISCARD.".to_owned(),
        );
    }
    if trim_support == TrimSupport::Disabled {
        return (
            TrimStatus::Disabled,
            "TRIM is disabled on this drive.".to_owned(),
        );
    }
    if media_type == TrimMediaType::Unknown {
        return (
            TrimStatus::Unknown,
            "Unable to confirm the physical media type; TRIM is unavailable.".to_owned(),
        );
    }
    if let Some(last) = last_trim_at {
        if now.saturating_sub(last) < SEVEN_DAYS_MS {
            let days = (now.saturating_sub(last) as f64 / DAY_MS as f64).round() as i64;
            let days = days.max(1);
            return (
                TrimStatus::RecentlyTrimmed,
                format!(
                    "Trimmed {days} day{} ago — no action needed.",
                    if days == 1 { "" } else { "s" }
                ),
            );
        }
    }
    if let Some(bytes) = estimated_discard_bytes.filter(|bytes| *bytes > RECOMMEND_DISCARD_BYTES) {
        return (
            TrimStatus::Recommended,
            format!(
                "{:.1} GiB of unused blocks waiting to be trimmed.",
                bytes as f64 / 1_073_741_824.0
            ),
        );
    }
    if last_trim_at.is_some_and(|last| now.saturating_sub(last) > THIRTY_DAYS_MS) {
        return (
            TrimStatus::Recommended,
            "Last TRIM was over 30 days ago.".to_owned(),
        );
    }
    if last_trim_at.is_none() {
        return (
            TrimStatus::Unknown,
            "No TRIM history recorded — the OS may already be handling it on a schedule."
                .to_owned(),
        );
    }
    (
        TrimStatus::Ok,
        "Healthy — last TRIM is recent enough.".to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_matches_trim_recency_and_recommendation_thresholds() {
        let now = 1_000_000_000;
        assert_eq!(
            compute_status(
                TrimSupport::Supported,
                TrimMediaType::Ssd,
                false,
                None,
                None,
                now
            )
            .0,
            TrimStatus::Unknown
        );
        assert_eq!(
            compute_status(
                TrimSupport::Supported,
                TrimMediaType::Ssd,
                false,
                Some(now - DAY_MS),
                None,
                now
            )
            .0,
            TrimStatus::RecentlyTrimmed
        );
        assert_eq!(
            compute_status(
                TrimSupport::Supported,
                TrimMediaType::Ssd,
                false,
                Some(now - 31 * DAY_MS),
                None,
                now
            )
            .0,
            TrimStatus::Recommended
        );
        assert_eq!(
            compute_status(
                TrimSupport::Supported,
                TrimMediaType::Ssd,
                false,
                None,
                Some(RECOMMEND_DISCARD_BYTES + 1),
                now
            )
            .0,
            TrimStatus::Recommended
        );
        assert_eq!(
            compute_status(
                TrimSupport::Supported,
                TrimMediaType::Unknown,
                false,
                Some(now - DAY_MS),
                None,
                now
            ),
            (
                TrimStatus::Unknown,
                "Unable to confirm the physical media type; TRIM is unavailable.".to_owned()
            )
        );
    }

    #[test]
    fn only_confirmed_fixed_ssd_and_nvme_devices_are_selectable() {
        let mut drive = TrimDriveInfo {
            id: "C".to_owned(),
            letter: Some('C'),
            label: "System".to_owned(),
            total_size: 1,
            free_space: 1,
            media_type: TrimMediaType::Ssd,
            bus_type: None,
            filesystem: Some("NTFS".to_owned()),
            is_fixed: true,
            is_removable: false,
            is_encrypted: false,
            bitlocker_status: TrimEncryptionStatus::Unknown,
            trim_support: TrimSupport::Supported,
            status: TrimStatus::Unknown,
            status_reason: String::new(),
            last_trim_at: None,
            estimated_discard_bytes: None,
        };
        assert!(is_selectable(&drive));
        drive.media_type = TrimMediaType::Nvme;
        assert!(is_selectable(&drive));
        drive.media_type = TrimMediaType::Hdd;
        assert!(!is_selectable(&drive));
        drive.media_type = TrimMediaType::Unknown;
        assert!(!is_selectable(&drive));
        drive.media_type = TrimMediaType::Ssd;
        drive.is_removable = true;
        assert!(!is_selectable(&drive));
        drive.is_removable = false;
        drive.trim_support = TrimSupport::Disabled;
        assert!(!is_selectable(&drive));
    }

    #[test]
    fn older_drive_snapshots_default_bitlocker_status_to_unknown() {
        let snapshot = serde_json::json!({
            "id": "C",
            "letter": "C",
            "label": "System",
            "totalSize": 100,
            "freeSpace": 50,
            "mediaType": "ssd",
            "busType": null,
            "filesystem": "NTFS",
            "isFixed": true,
            "isRemovable": false,
            "isEncrypted": true,
            "trimSupport": "supported",
            "status": "ok",
            "statusReason": "",
            "lastTrimAt": null,
            "estimatedDiscardBytes": null
        });
        let drive: TrimDriveInfo = serde_json::from_value(snapshot).unwrap();
        assert!(drive.is_encrypted);
        assert_eq!(drive.bitlocker_status, TrimEncryptionStatus::Unknown);
    }
}
