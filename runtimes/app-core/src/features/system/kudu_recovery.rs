use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const KUDU_RECOVERY_PAGE_SIZE: usize = 50;
pub const KUDU_RECOVERY_MAX_ENTRIES: usize = 5_000;

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum KuduRecoveryTarget {
    RegistryDword { key: String, name: String },
    RegistryString { key: String, name: String },
    TaskEnabled { name: String },
    ServiceStart { name: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub struct KuduRecoveryEntry {
    pub version: u8,
    pub id: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: String,
    pub source: String,
    pub label: String,
    pub target: KuduRecoveryTarget,
    pub before: Value,
    pub after: Value,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduRecoveryListing {
    pub entries: Vec<KuduRecoveryEntry>,
    pub unreadable_ids: Vec<String>,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduRecoveryDecision {
    AlreadyRestored,
    Restore,
    Conflict,
}

pub trait KuduRecoveryProvider: Send + Sync {
    fn list_page(&self, offset: usize) -> Result<KuduRecoveryListing, String>;
    fn list_all(&self) -> Result<Vec<KuduRecoveryEntry>, String>;
    fn remove_entry(&self, id: &str) -> Result<(), String>;
    fn restore_entry(&self, id: &str) -> Result<KuduRecoveryEntry, String>;
    /// For an actual value change, persist a validated `pending` entry before
    /// invoking `apply`, then save its `ready` or `failed` state. Implementations
    /// must not call `apply` if the initial journal write fails.
    fn record_change(
        &self,
        source: &str,
        label: &str,
        target: KuduRecoveryTarget,
        before: Value,
        after: Value,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String>;

    /// Journal a registry DWORD mutation before calling `apply`. `None` means
    /// the value is absent; a provider must refuse the mutation if it cannot
    /// persist the pending record first.
    #[allow(clippy::too_many_arguments)]
    fn record_dword_change(
        &self,
        source: &str,
        label: &str,
        key: &str,
        name: &str,
        before: Option<u32>,
        after: Option<u32>,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.record_change(
            source,
            label,
            KuduRecoveryTarget::RegistryDword {
                key: key.to_owned(),
                name: name.to_owned(),
            },
            serde_json::to_value(before).map_err(|error| error.to_string())?,
            serde_json::to_value(after).map_err(|error| error.to_string())?,
            apply,
        )
    }

    /// Journal a REG_SZ mutation before calling `apply`. `None` means absent.
    #[allow(clippy::too_many_arguments)]
    fn record_string_change(
        &self,
        source: &str,
        label: &str,
        key: &str,
        name: &str,
        before: Option<String>,
        after: Option<String>,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        self.record_change(
            source,
            label,
            KuduRecoveryTarget::RegistryString {
                key: key.to_owned(),
                name: name.to_owned(),
            },
            serde_json::to_value(before).map_err(|error| error.to_string())?,
            serde_json::to_value(after).map_err(|error| error.to_string())?,
            apply,
        )
    }
}

pub fn decide_kudu_recovery(
    current: &Value,
    before: &Value,
    after: &Value,
) -> KuduRecoveryDecision {
    if comparable_recovery_value(current) == comparable_recovery_value(before) {
        let service_runtime_pending = service_running(current)
            .zip(service_running(before))
            .is_some_and(|(current, before)| current != before);
        return if service_runtime_pending {
            KuduRecoveryDecision::Restore
        } else {
            KuduRecoveryDecision::AlreadyRestored
        };
    }
    if comparable_recovery_value(current) == comparable_recovery_value(after) {
        return KuduRecoveryDecision::Restore;
    }
    if let (Some(current), Some(before), Some(after)) = (
        service_configuration(current),
        service_configuration(before),
        service_configuration(after),
    ) {
        let partial = ["start", "delayed"].into_iter().all(|field| {
            current.get(field).is_some_and(|value| {
                before.get(field) == Some(value) || after.get(field) == Some(value)
            })
        });
        if partial {
            return KuduRecoveryDecision::Restore;
        }
    }
    KuduRecoveryDecision::Conflict
}

fn comparable_recovery_value(value: &Value) -> Value {
    service_configuration(value).unwrap_or_else(|| value.clone())
}

fn service_configuration(value: &Value) -> Option<Value> {
    service_running(value)?;
    Some(serde_json::json!({
        "start": value.get("start")?,
        "delayed": value.get("delayed")?
    }))
}

fn service_running(value: &Value) -> Option<bool> {
    value.get("running")?.as_bool()
}

pub fn validate_kudu_recovery_entry(entry: &KuduRecoveryEntry) -> bool {
    if entry.version != 1
        || !is_legacy_id(&entry.id)
        || !is_iso_timestamp(&entry.created_at)
        || !is_iso_timestamp(&entry.updated_at)
        || !matches!(entry.source.as_str(), "privacy" | "services" | "registry")
        || entry.label.encode_utf16().count() > 512
        || !matches!(
            entry.status.as_str(),
            "pending" | "ready" | "restored" | "failed" | "conflict"
        )
    {
        return false;
    }

    match &entry.target {
        KuduRecoveryTarget::RegistryDword { key, name } => {
            let valid_root = key.starts_with("HKCU\\") || key.starts_with("HKLM\\");
            let suffix = key.split_once('\\').map(|(_, suffix)| suffix);
            valid_root
                && suffix.is_some_and(|suffix| {
                    (1..=512).contains(&suffix.len()) && suffix.bytes().all(is_registry_key_byte)
                })
                && (1..=128).contains(&name.len())
                && name.bytes().all(is_registry_value_name_byte)
                && [&entry.before, &entry.after]
                    .iter()
                    .all(|value| is_optional_dword(value))
        }
        KuduRecoveryTarget::RegistryString { key, name } => {
            let valid_root = key.starts_with("HKCU\\") || key.starts_with("HKLM\\");
            let suffix = key.split_once('\\').map(|(_, suffix)| suffix);
            valid_root
                && suffix.is_some_and(|suffix| {
                    (1..=512).contains(&suffix.len()) && suffix.bytes().all(is_registry_key_byte)
                })
                && (1..=128).contains(&name.len())
                && name.bytes().all(is_registry_value_name_byte)
                && [&entry.before, &entry.after]
                    .iter()
                    .all(|value| is_optional_registry_string(value))
        }
        KuduRecoveryTarget::TaskEnabled { name } => {
            is_valid_task_path(name) && entry.before.is_boolean() && entry.after.is_boolean()
        }
        KuduRecoveryTarget::ServiceStart { name } => {
            (1..=256).contains(&name.len())
                && name.bytes().all(is_service_name_byte)
                && is_service_value(&entry.before)
                && is_service_value(&entry.after)
        }
    }
}

fn is_legacy_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'-')
}

fn is_iso_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 24
        || ![4, 7, 10, 13, 16, 19, 23]
            .into_iter()
            .zip(*b"--T::.Z")
            .all(|(index, expected)| bytes[index] == expected)
        || !bytes.iter().enumerate().all(|(index, byte)| {
            [4, 7, 10, 13, 16, 19, 23].contains(&index) || byte.is_ascii_digit()
        })
    {
        return false;
    }
    let parse = |start: usize, end: usize| {
        std::str::from_utf8(&bytes[start..end])
            .ok()
            .and_then(|part| part.parse::<u32>().ok())
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute), Some(second)) = (
        parse(0, 4),
        parse(5, 7),
        parse(8, 10),
        parse(11, 13),
        parse(14, 16),
        parse(17, 19),
    ) else {
        return false;
    };
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return false;
    }
    let days_in_month = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days_in_month).contains(&day)
}

fn is_registry_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_ .()-\\{}".contains(&byte)
}

fn is_registry_value_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_ .()-".contains(&byte)
}

fn is_task_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_ .()-\\".contains(&byte)
}

fn is_valid_task_path(name: &str) -> bool {
    name.starts_with('\\')
        && (2..=513).contains(&name.len())
        && name[1..].bytes().all(is_task_name_byte)
        && name[1..].split('\\').all(|segment| {
            !segment.is_empty() && segment != "." && segment != ".." && !segment.trim().is_empty()
        })
}

fn is_service_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)
}

fn is_optional_dword(value: &Value) -> bool {
    value.is_null()
        || value
            .as_u64()
            .is_some_and(|number| number <= u32::MAX as u64)
}

fn is_optional_registry_string(value: &Value) -> bool {
    value.is_null()
        || value
            .as_str()
            .is_some_and(|text| text.encode_utf16().count() <= 4_096 && !text.contains('\0'))
}

fn is_service_value(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let Some(start) = object.get("start").and_then(Value::as_u64) else {
        return false;
    };
    let delayed_valid = match object.get("delayed") {
        Some(Value::Null) => true,
        Some(value) => value.as_u64().is_some_and(|number| number <= 1),
        None => false,
    };
    (0..=4).contains(&start)
        && delayed_valid
        && object.get("running").is_some_and(Value::is_boolean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(target: KuduRecoveryTarget, before: Value, after: Value) -> KuduRecoveryEntry {
        KuduRecoveryEntry {
            version: 1,
            id: "12345678-1234-1234-1234-123456789abc".to_owned(),
            created_at: "2026-10-23T12:34:56.789Z".to_owned(),
            updated_at: "2026-10-23T12:34:56.789Z".to_owned(),
            source: "privacy".to_owned(),
            label: "Camera access".to_owned(),
            target,
            before,
            after,
            status: "ready".to_owned(),
            error: None,
        }
    }

    #[test]
    fn validates_registry_dword_recovery_entry() {
        let item = entry(
            KuduRecoveryTarget::RegistryDword {
                key: "HKCU\\Software\\Example".to_owned(),
                name: "Enabled".to_owned(),
            },
            json!(1),
            Value::Null,
        );
        assert!(validate_kudu_recovery_entry(&item));
    }

    #[test]
    fn validates_task_and_service_recovery_entries() {
        let task = entry(
            KuduRecoveryTarget::TaskEnabled {
                name: "\\Vendor\\Task".to_owned(),
            },
            json!(true),
            json!(false),
        );
        assert!(validate_kudu_recovery_entry(&task));

        let service = entry(
            KuduRecoveryTarget::ServiceStart {
                name: "ExampleSvc".to_owned(),
            },
            json!({"start": 2, "delayed": null, "running": true}),
            json!({"start": 4, "delayed": 0, "running": false}),
        );
        assert!(validate_kudu_recovery_entry(&service));
    }

    #[test]
    fn rejects_untrusted_or_out_of_range_recovery_values() {
        let bad_key = entry(
            KuduRecoveryTarget::RegistryDword {
                key: "HKCU\\Software\\bad$key".to_owned(),
                name: "Enabled".to_owned(),
            },
            json!(1),
            json!(0),
        );
        assert!(!validate_kudu_recovery_entry(&bad_key));

        let bad_task = entry(
            KuduRecoveryTarget::TaskEnabled {
                name: "\\Vendor\\bad:Task".to_owned(),
            },
            json!(true),
            json!(false),
        );
        assert!(!validate_kudu_recovery_entry(&bad_task));

        let bad_service = entry(
            KuduRecoveryTarget::ServiceStart {
                name: "ExampleSvc".to_owned(),
            },
            json!({"start": 5, "delayed": null, "running": true}),
            json!({"start": 4, "delayed": 0, "running": false}),
        );
        assert!(!validate_kudu_recovery_entry(&bad_service));
    }

    #[test]
    fn rejects_invalid_metadata() {
        let mut item = entry(
            KuduRecoveryTarget::TaskEnabled {
                name: "\\Vendor\\Task".to_owned(),
            },
            json!(true),
            json!(false),
        );
        item.status = "unknown".to_owned();
        assert!(!validate_kudu_recovery_entry(&item));

        item.status = "ready".to_owned();
        item.id = "not-an-id".to_owned();
        assert!(!validate_kudu_recovery_entry(&item));

        item.id = "12345678-1234-1234-1234-123456789abc".to_owned();
        item.created_at = "2026-02-29T12:34:56.789Z".to_owned();
        assert!(!validate_kudu_recovery_entry(&item));
        item.created_at = "2024-02-29T12:34:56.789Z".to_owned();
        assert!(validate_kudu_recovery_entry(&item));
    }

    #[test]
    fn recovery_export_keeps_legacy_json_field_names_and_omits_absent_error() {
        let item = entry(
            KuduRecoveryTarget::TaskEnabled {
                name: "\\Vendor\\Task".to_owned(),
            },
            json!(true),
            json!(false),
        );
        let exported = serde_json::to_value(item).expect("serialize recovery export");
        assert!(exported.get("createdAt").is_some());
        assert!(exported.get("updatedAt").is_some());
        assert!(exported.get("created_at").is_none());
        assert!(exported.get("error").is_none());
    }

    #[test]
    fn recovery_decision_preserves_newer_values_and_detects_already_restored_values() {
        assert_eq!(
            decide_kudu_recovery(&json!(2), &json!(3), &json!(1)),
            KuduRecoveryDecision::Conflict
        );
        assert_eq!(
            decide_kudu_recovery(&json!(3), &json!(3), &json!(1)),
            KuduRecoveryDecision::AlreadyRestored
        );
        assert_eq!(
            decide_kudu_recovery(&json!(1), &json!(3), &json!(1)),
            KuduRecoveryDecision::Restore
        );
    }

    #[test]
    fn service_recovery_decision_ignores_volatile_state_and_finishes_partial_updates() {
        let before = json!({ "start": 2, "delayed": 1, "running": true });
        let after = json!({ "start": 4, "delayed": 1, "running": false });
        assert_eq!(
            decide_kudu_recovery(
                &json!({ "start": 2, "delayed": 1, "running": false }),
                &before,
                &after
            ),
            KuduRecoveryDecision::Restore
        );
        assert_eq!(
            decide_kudu_recovery(&before, &before, &after),
            KuduRecoveryDecision::AlreadyRestored
        );
        assert_eq!(
            decide_kudu_recovery(
                &json!({ "start": 4, "delayed": 0, "running": true }),
                &json!({ "start": 4, "delayed": 1, "running": false }),
                &json!({ "start": 2, "delayed": 0, "running": true })
            ),
            KuduRecoveryDecision::Restore
        );
        assert_eq!(
            decide_kudu_recovery(
                &json!({ "start": 3, "delayed": 0, "running": false }),
                &before,
                &after
            ),
            KuduRecoveryDecision::Conflict
        );
    }
}
