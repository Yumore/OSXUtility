use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryEntryType {
    Obsolete,
    Invalid,
    Orphaned,
    Broken,
    Vulnerability,
    Privacy,
    Performance,
    Network,
    Service,
    Task,
}

impl RegistryEntryType {
    pub fn key(self) -> &'static str {
        match self {
            Self::Obsolete => "obsolete",
            Self::Invalid => "invalid",
            Self::Orphaned => "orphaned",
            Self::Broken => "broken",
            Self::Vulnerability | Self::Privacy => "vulnerability",
            Self::Performance => "performance",
            Self::Network => "network",
            Self::Service => "service",
            Self::Task => "task",
        }
    }

    pub fn is_persistent_tweak(self) -> bool {
        matches!(
            self,
            Self::Vulnerability
                | Self::Privacy
                | Self::Performance
                | Self::Network
                | Self::Service
                | Self::Task
        )
    }

    pub fn card_index(self) -> usize {
        match self {
            Self::Obsolete | Self::Invalid | Self::Orphaned | Self::Broken => 0,
            Self::Vulnerability | Self::Privacy => 1,
            Self::Performance => 2,
            Self::Network => 3,
            Self::Service => 4,
            Self::Task => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Obsolete => "过时项",
            Self::Invalid => "无效项",
            Self::Orphaned => "孤立项",
            Self::Broken => "损坏项",
            Self::Vulnerability | Self::Privacy => "安全检查",
            Self::Performance => "性能建议",
            Self::Network => "网络安全",
            Self::Service => "服务",
            Self::Task => "计划任务",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryRisk {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RegistryFixOperation {
    #[serde(rename = "delete-value")]
    DeleteValue,
    #[serde(rename = "delete-key")]
    DeleteKey,
    #[serde(rename = "set-value")]
    SetValue,
    #[serde(rename = "disable-task")]
    DisableTask,
    #[serde(rename = "delete-task")]
    DeleteTask,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFixAction {
    pub op: RegistryFixOperation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reg_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub entry_type: RegistryEntryType,
    pub key_path: String,
    pub value_name: String,
    pub issue: String,
    pub risk: RegistryRisk,
    pub selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<RegistryFixAction>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFixFailure {
    pub issue: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryFixResult {
    pub fixed: usize,
    pub failed: usize,
    pub failures: Vec<RegistryFixFailure>,
}

/// Page/IPC boundary for the Kudu registry cleaner. `fix` must resolve ids
/// against the provider's most recent scan sessions; callers never send a
/// registry path or an executable action across the boundary.
pub trait KuduRegistryCleanerProvider: Send + Sync {
    fn is_available(&self) -> bool;
    fn scan(&self) -> Result<Vec<RegistryEntry>, String>;
    fn cancel_scan(&self);
    fn fix(
        &self,
        entry_ids: &[String],
        progress: &mut dyn FnMut(usize, usize, &str),
    ) -> Result<RegistryFixResult, String>;
    fn cancel_fix(&self);
    fn set_tweaks_ignored(&self, signatures: &[String], ignored: bool) -> Result<(), String>;
}

/// Shared backup and recovery storage hooks for the Registry Cleaner. The
/// registry cleaner owns target selection and the actual mutation; existing
/// Kudu backup/recovery stores own persistence, seals, and journal transitions.
/// `create_backup` must fail if the complete requested backup cannot be made;
/// the caller must not mutate registry state after that failure. Implementations
/// must journal a recovery entry before invoking `apply` and persist its final
/// state afterwards.
pub trait KuduRegistryCleanerSafetyProvider: Send + Sync {
    /// Mirrors Kudu's `backupMode`: `full` selects a full backup, otherwise the
    /// implementation should create a targeted backup of the supplied rows.
    fn create_backup(
        &self,
        entries: &[RegistryEntry],
        full: bool,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String>;

    /// Journal a REG_DWORD mutation before invoking `apply`, then persist its
    /// ready/failed state. `after = None` represents deletion. `before = None`
    /// means the value was confirmed absent (not unreadable or a different
    /// registry type); this still needs journaling when creating a new value.
    fn record_dword_change(
        &self,
        key: &str,
        name: &str,
        label: &str,
        before: Option<u32>,
        after: Option<u32>,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String>;
}

/// Stable identity matches the upstream Kudu cleaner: lower-case registry
/// path, a vertical bar, then lower-case value name. Scan-local IDs are random
/// and intentionally not used for persistence.
pub fn registry_tweak_signature(key_path: &str, value_name: &str) -> String {
    format!("{}|{}", key_path.to_lowercase(), value_name.to_lowercase())
}

/// Applies saved opt-outs only to recurring advisory checks. One-off orphan
/// findings retain their per-scan selection state, matching `registry-tweaks.ts`.
pub fn apply_ignored_registry_tweaks(entries: &mut [RegistryEntry], ignored_signatures: &[String]) {
    if ignored_signatures.is_empty() {
        return;
    }
    let ignored = ignored_signatures.iter().collect::<HashSet<_>>();
    for entry in entries {
        if entry.entry_type.is_persistent_tweak()
            && ignored.contains(&registry_tweak_signature(
                &entry.key_path,
                &entry.value_name,
            ))
        {
            entry.selected = false;
        }
    }
}

/// Registry key deletion protects the hives and every query-container key the
/// upstream scanner enumerates. Leaf targets remain eligible, and key/value
/// writes are not affected by this guard.
pub fn is_protected_registry_delete_key(key: &str) -> bool {
    const PROTECTED: &[&str] = &[
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\SharedDLLs",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\RunOnce",
        "HKLM\\SYSTEM\\CurrentControlSet\\Services",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Installer\\Folders",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\AutoplayHandlers\\Handlers",
        "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects",
        "HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Browser Helper Objects",
        "HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts",
        "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts",
        "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
        "HKCU\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers",
        "HKCU\\SOFTWARE\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\Shell\\MuiCache",
        "HKLM\\SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application",
        "HKLM\\SYSTEM\\CurrentControlSet\\Services\\SharedAccess\\Parameters\\FirewallPolicy\\FirewallRules",
        "HKLM\\SOFTWARE\\Clients",
        "HKLM\\SOFTWARE\\WOW6432Node\\Clients",
        "HKCU\\SOFTWARE\\Clients",
        "HKCR\\CLSID",
        "HKCR\\WOW6432Node\\CLSID",
        "HKCR\\Interface",
        "HKCR\\TypeLib",
        "HKCR\\MIME",
        "HKCR\\MIME\\Database\\Content Type",
        "HKCR\\*\\shellex\\ContextMenuHandlers",
        "HKCR\\Directory\\shellex\\ContextMenuHandlers",
        "HKCR\\Folder\\shellex\\ContextMenuHandlers",
    ];
    let normalized_key = normalize_registry_hive(key.trim());
    let normalized = normalized_key.trim_end_matches('\\');
    if normalized.is_empty() || !normalized.contains('\\') {
        return true;
    }
    PROTECTED
        .iter()
        .any(|container| normalized.eq_ignore_ascii_case(container))
}

pub fn normalize_registry_hive(key: &str) -> String {
    let trimmed = key.trim();
    for (long, short) in [
        ("HKEY_LOCAL_MACHINE", "HKLM"),
        ("HKEY_CURRENT_USER", "HKCU"),
        ("HKEY_CLASSES_ROOT", "HKCR"),
        ("HKEY_USERS", "HKU"),
        ("HKEY_CURRENT_CONFIG", "HKCC"),
    ] {
        if trimmed.eq_ignore_ascii_case(long) {
            return short.to_owned();
        }
        if trimmed
            .get(..long.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(long))
            && trimmed.as_bytes().get(long.len()) == Some(&b'\\')
        {
            return format!("{}{}", short, &trimmed[long.len()..]);
        }
    }
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(entry_type: RegistryEntryType, key_path: &str, value_name: &str) -> RegistryEntry {
        RegistryEntry {
            id: "entry-1".to_owned(),
            entry_type,
            key_path: key_path.to_owned(),
            value_name: value_name.to_owned(),
            issue: "test finding".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: None,
        }
    }

    #[test]
    fn serializes_registry_entry_with_upstream_ipc_field_names() {
        let entry = entry(
            RegistryEntryType::Vulnerability,
            "HKLM\\Software\\Policy",
            "Enabled",
        );
        let value = serde_json::to_value(entry).unwrap();
        assert_eq!(value["type"], "vulnerability");
        assert_eq!(value["keyPath"], "HKLM\\Software\\Policy");
        assert!(value.get("entryType").is_none());
    }

    #[test]
    fn persists_only_recurring_advisory_deselections() {
        assert_eq!(
            registry_tweak_signature("HKLM\\SOFTWARE\\Policy", "Enabled"),
            "hklm\\software\\policy|enabled"
        );
        let mut entries = vec![
            entry(RegistryEntryType::Network, "HKLM\\Policy", "A"),
            entry(RegistryEntryType::Orphaned, "HKCU\\Stale", "B"),
        ];
        apply_ignored_registry_tweaks(
            &mut entries,
            &[registry_tweak_signature("HKLM\\Policy", "A")],
        );
        assert!(!entries[0].selected);
        assert!(entries[1].selected);
    }

    #[test]
    fn protects_hives_and_query_containers_but_allows_leaf_keys() {
        for key in [
            "HKLM",
            "HKEY_LOCAL_MACHINE",
            "HKCR\\CLSID",
            "HKEY_CLASSES_ROOT\\CLSID\\",
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths",
        ] {
            assert!(is_protected_registry_delete_key(key), "{key}");
        }
        for key in [
            "HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\ghost.exe",
            "HKCR\\CLSID\\{abc}",
            "HKLM\\SYSTEM\\CurrentControlSet\\Services\\Example",
        ] {
            assert!(!is_protected_registry_delete_key(key), "{key}");
        }
    }

    #[test]
    fn normalizes_long_hives_without_rewriting_value_data() {
        assert_eq!(
            normalize_registry_hive("HKEY_LOCAL_MACHINE\\SOFTWARE\\Foo"),
            "HKLM\\SOFTWARE\\Foo"
        );
        assert_eq!(normalize_registry_hive("HKEY_LOCAL_MACHINE"), "HKLM");
        assert_eq!(
            normalize_registry_hive("    HKEY_MADE_UP\\Foo"),
            "HKEY_MADE_UP\\Foo"
        );
    }
}
