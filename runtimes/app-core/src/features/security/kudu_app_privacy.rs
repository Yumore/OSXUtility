#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum KuduPrivacyCapability {
    Webcam,
    Microphone,
    Location,
}

impl KuduPrivacyCapability {
    pub const ALL: [Self; 3] = [Self::Webcam, Self::Microphone, Self::Location];

    pub fn key(self) -> &'static str {
        match self {
            Self::Webcam => "webcam",
            Self::Microphone => "microphone",
            Self::Location => "location",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Webcam => "摄像头",
            Self::Microphone => "麦克风",
            Self::Location => "位置",
        }
    }

    pub fn settings_uri(self) -> &'static str {
        match self {
            Self::Webcam => "ms-settings:privacy-webcam",
            Self::Microphone => "ms-settings:privacy-microphone",
            Self::Location => "ms-settings:privacy-location",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KuduPrivacyCapabilityStatus {
    Available,
    Missing,
    Partial,
    #[default]
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KuduPrivacyConsent {
    Allow,
    Deny,
    Prompt,
    #[default]
    Unknown,
}

impl KuduPrivacyConsent {
    pub fn parse(value: Option<&str>) -> Self {
        match value.unwrap_or_default().to_ascii_lowercase().as_str() {
            "allow" => Self::Allow,
            "deny" => Self::Deny,
            "prompt" => Self::Prompt,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Allow => "允许",
            Self::Deny => "拒绝",
            Self::Prompt => "询问",
            Self::Unknown => "未知",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyCapabilitySummary {
    pub capability: KuduPrivacyCapability,
    pub status: KuduPrivacyCapabilityStatus,
    pub user_consent: KuduPrivacyConsent,
    pub desktop_consent: KuduPrivacyConsent,
    pub device_consent: KuduPrivacyConsent,
    pub truncated: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacyRecordKind {
    Desktop,
    Packaged,
}

impl KuduPrivacyRecordKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Desktop => "桌面应用",
            Self::Packaged => "打包应用",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduPrivacyUsage {
    Recorded,
    Unfinished,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPrivacyRecord {
    pub id: String,
    pub capability: KuduPrivacyCapability,
    pub kind: KuduPrivacyRecordKind,
    pub name: String,
    pub identity: String,
    pub consent: KuduPrivacyConsent,
    pub last_access_unix_ms: Option<u64>,
    pub last_end_unix_ms: Option<u64>,
    pub usage: KuduPrivacyUsage,
}

impl KuduPrivacyRecord {
    pub fn last_use_unix_ms(&self) -> Option<u64> {
        self.last_end_unix_ms.or(self.last_access_unix_ms)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduAppPrivacyReport {
    pub scanned_at_unix_ms: u64,
    pub account: String,
    pub capabilities: Vec<KuduPrivacyCapabilitySummary>,
    pub records: Vec<KuduPrivacyRecord>,
}

pub trait KuduAppPrivacyProvider: Send + Sync {
    fn scan(&self) -> Result<KuduAppPrivacyReport, String>;
    fn open_settings(&self, capability: KuduPrivacyCapability) -> Result<(), String>;
}

pub fn parse_filetime_unix_ms(value: Option<u64>, now_unix_ms: u64) -> Option<u64> {
    let ticks = value?;
    if ticks == 0 {
        return None;
    }
    let milliseconds = ticks.checked_div(10_000)?.checked_sub(11_644_473_600_000)?;
    (milliseconds <= now_unix_ms).then_some(milliseconds)
}

pub fn record_usage(
    last_access_unix_ms: Option<u64>,
    last_end_unix_ms: Option<u64>,
    raw_end: Option<u64>,
) -> KuduPrivacyUsage {
    if last_end_unix_ms.is_some() {
        KuduPrivacyUsage::Recorded
    } else if last_access_unix_ms.is_some() && raw_end == Some(0) {
        KuduPrivacyUsage::Unfinished
    } else {
        KuduPrivacyUsage::Unknown
    }
}

pub fn normalize_identity(kind: KuduPrivacyRecordKind, identity: &str) -> Option<(String, String)> {
    if identity.is_empty() || identity.len() > 32 * 1024 || identity.chars().any(char::is_control) {
        return None;
    }
    let normalized = match kind {
        KuduPrivacyRecordKind::Desktop => identity.replace('#', "\\"),
        KuduPrivacyRecordKind::Packaged => identity.to_owned(),
    };
    let name = match kind {
        KuduPrivacyRecordKind::Desktop => normalized
            .split(['\\', '/'])
            .rfind(|part| !part.is_empty())
            .unwrap_or(&normalized),
        KuduPrivacyRecordKind::Packaged => normalized.split('_').next().unwrap_or(&normalized),
    }
    .to_owned();
    Some((normalized, name))
}

pub fn merge_duplicate_records(mut records: Vec<KuduPrivacyRecord>) -> Vec<KuduPrivacyRecord> {
    records.sort_by(|left, right| {
        right
            .last_use_unix_ms()
            .cmp(&left.last_use_unix_ms())
            .then_with(|| left.identity.cmp(&right.identity))
    });
    let mut merged: Vec<KuduPrivacyRecord> = Vec::with_capacity(records.len());
    for record in records {
        if let Some(existing) = merged.iter_mut().find(|existing| {
            existing.capability == record.capability
                && existing.kind == record.kind
                && existing.identity.eq_ignore_ascii_case(&record.identity)
        }) {
            if existing.consent != record.consent {
                existing.consent = KuduPrivacyConsent::Unknown;
            }
            let consent_conflicts = existing.consent == KuduPrivacyConsent::Unknown;
            if record.last_use_unix_ms() > existing.last_use_unix_ms() {
                let merged_consent = if consent_conflicts {
                    KuduPrivacyConsent::Unknown
                } else {
                    record.consent
                };
                *existing = record;
                existing.consent = merged_consent;
            }
        } else {
            merged.push(record);
        }
    }
    merged.sort_by(|left, right| {
        right
            .last_use_unix_ms()
            .cmp(&left.last_use_unix_ms())
            .then_with(|| left.identity.cmp(&right.identity))
    });
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_nonzero_current_filetimes() {
        const EPOCH_OFFSET_MS: u64 = 11_644_473_600_000;
        assert_eq!(
            parse_filetime_unix_ms(Some(EPOCH_OFFSET_MS * 10_000), 100),
            Some(0)
        );
        assert_eq!(parse_filetime_unix_ms(Some(0), 100), None);
        assert_eq!(
            parse_filetime_unix_ms(Some((EPOCH_OFFSET_MS + 101) * 10_000), 100),
            None
        );
        assert_eq!(parse_filetime_unix_ms(None, 100), None);
    }

    #[test]
    fn desktop_and_packaged_identities_are_labeled_without_partial_path_matches() {
        assert_eq!(
            normalize_identity(
                KuduPrivacyRecordKind::Desktop,
                "C:#Program Files#App#app.exe"
            ),
            Some((
                "C:\\Program Files\\App\\app.exe".to_owned(),
                "app.exe".to_owned()
            ))
        );
        assert_eq!(
            normalize_identity(KuduPrivacyRecordKind::Packaged, "Vendor.App_123!Main"),
            Some(("Vendor.App_123!Main".to_owned(), "Vendor.App".to_owned()))
        );
        assert!(normalize_identity(KuduPrivacyRecordKind::Desktop, "bad\nidentity").is_none());
    }

    #[test]
    fn duplicate_case_variants_merge_without_fabricating_consent() {
        let mut first = record("C:\\Apps\\Camera.exe", KuduPrivacyConsent::Allow, Some(2));
        let second = record("c:\\apps\\camera.exe", KuduPrivacyConsent::Deny, Some(1));
        first.id = "first".to_owned();
        let merged = merge_duplicate_records(vec![first, second]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].consent, KuduPrivacyConsent::Unknown);
        assert_eq!(merged[0].last_access_unix_ms, Some(2));
    }

    fn record(
        identity: &str,
        consent: KuduPrivacyConsent,
        accessed: Option<u64>,
    ) -> KuduPrivacyRecord {
        KuduPrivacyRecord {
            id: identity.to_owned(),
            capability: KuduPrivacyCapability::Webcam,
            kind: KuduPrivacyRecordKind::Desktop,
            name: "camera.exe".to_owned(),
            identity: identity.to_owned(),
            consent,
            last_access_unix_ms: accessed,
            last_end_unix_ms: None,
            usage: KuduPrivacyUsage::Unknown,
        }
    }
}
