use app_core::cancellation::CancellationToken;
use app_core::kudu_privacy_trace_candidate::KuduPrivacyTraceCandidate;
use app_core::kudu_privacy_trace_clean_result::KuduPrivacyTraceCleanResult;
use app_core::kudu_privacy_trace_kind::KuduPrivacyTraceKind;
use app_core::kudu_privacy_trace_provider::KuduPrivacyTraceProvider;
use app_core::kudu_privacy_trace_scan::KuduPrivacyTraceScan;
use app_core::kudu_registry_backup::KuduRegistryBackupProvider;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

const MAX_GROUPS: usize = 8;
const MAX_VALUES_PER_KEY: usize = 4096;
const MAX_CHILD_KEYS_PER_GROUP: usize = 512;
const MAX_VALUE_BYTES: usize = 1024 * 1024;
const MAX_GROUP_BYTES: usize = 8 * 1024 * 1024;
const MAX_SCAN_BYTES: usize = 32 * 1024 * 1024;
const MAX_SELECTED_GROUPS: usize = 8;

#[derive(Clone, Copy)]
enum EntryMatcher {
    DecimalBinary,
    SingleLetterString,
    UrlNumberString,
    RemoteDesktopNumberString,
}

#[derive(Clone, Copy)]
enum OrderMatcher {
    MruListString,
    MruListExBinary,
}

#[derive(Clone, Copy)]
struct RegistryListDefinition {
    key: &'static str,
    kind: KuduPrivacyTraceKind,
    entries: EntryMatcher,
    order: Option<OrderMatcher>,
    include_subkey_lists: bool,
}

const REGISTRY_LISTS: [RegistryListDefinition; MAX_GROUPS] = [
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\RecentDocs",
        kind: KuduPrivacyTraceKind::WindowsRecentDocuments,
        entries: EntryMatcher::DecimalBinary,
        order: Some(OrderMatcher::MruListExBinary),
        include_subkey_lists: true,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\RunMRU",
        kind: KuduPrivacyTraceKind::WindowsRunHistory,
        entries: EntryMatcher::SingleLetterString,
        order: Some(OrderMatcher::MruListString),
        include_subkey_lists: false,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\TypedPaths",
        kind: KuduPrivacyTraceKind::WindowsTypedPaths,
        entries: EntryMatcher::UrlNumberString,
        order: None,
        include_subkey_lists: false,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\WordWheelQuery",
        kind: KuduPrivacyTraceKind::WindowsSearchHistory,
        entries: EntryMatcher::DecimalBinary,
        order: Some(OrderMatcher::MruListExBinary),
        include_subkey_lists: false,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ComDlg32\\OpenSavePidlMRU",
        kind: KuduPrivacyTraceKind::WindowsOpenSaveHistory,
        entries: EntryMatcher::DecimalBinary,
        order: Some(OrderMatcher::MruListExBinary),
        include_subkey_lists: true,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\ComDlg32\\LastVisitedPidlMRU",
        kind: KuduPrivacyTraceKind::WindowsOpenSaveFolders,
        entries: EntryMatcher::DecimalBinary,
        order: Some(OrderMatcher::MruListExBinary),
        include_subkey_lists: false,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Map Network Drive MRU",
        kind: KuduPrivacyTraceKind::WindowsNetworkDriveHistory,
        entries: EntryMatcher::SingleLetterString,
        order: Some(OrderMatcher::MruListString),
        include_subkey_lists: false,
    },
    RegistryListDefinition {
        key: "HKEY_CURRENT_USER\\Software\\Microsoft\\Terminal Server Client\\Default",
        kind: KuduPrivacyTraceKind::WindowsRemoteDesktopHistory,
        entries: EntryMatcher::RemoteDesktopNumberString,
        order: None,
        include_subkey_lists: false,
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
struct RegistryValueSnapshot {
    name: String,
    value_type: u32,
    data: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RegistryKeySnapshot {
    values: Vec<RegistryValueSnapshot>,
    subkeys: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RegistryTreeSnapshot {
    root: RegistryKeySnapshot,
    children: Vec<(String, RegistryKeySnapshot)>,
    bytes: usize,
}

#[derive(Clone)]
struct CachedRegistryGroup {
    definition: RegistryListDefinition,
    snapshot: RegistryTreeSnapshot,
    entry_names: Vec<String>,
    order_names: Vec<String>,
    deletable_subkeys: Vec<String>,
    entry_count: usize,
}

struct ScanSession {
    id: String,
    groups: HashMap<String, CachedRegistryGroup>,
}

#[derive(Default)]
pub struct WindowsKuduPrivacyTraces {
    session: Mutex<Option<ScanSession>>,
}

impl WindowsKuduPrivacyTraces {
    pub fn new() -> Self {
        Self::default()
    }
}

pub(crate) fn is_allowed_privacy_trace_key(key: &str) -> bool {
    REGISTRY_LISTS
        .iter()
        .any(|definition| definition.key.eq_ignore_ascii_case(key))
}

pub(crate) fn privacy_trace_backup_category(key: &str) -> Option<&'static str> {
    REGISTRY_LISTS
        .iter()
        .find(|definition| definition.key.eq_ignore_ascii_case(key))
        .map(|definition| match definition.kind {
            KuduPrivacyTraceKind::WindowsRecentDocuments => "recent-documents",
            KuduPrivacyTraceKind::WindowsRunHistory => "run-history",
            KuduPrivacyTraceKind::WindowsTypedPaths => "typed-paths",
            KuduPrivacyTraceKind::WindowsSearchHistory => "search-history",
            KuduPrivacyTraceKind::WindowsOpenSaveHistory => "open-save-history",
            KuduPrivacyTraceKind::WindowsOpenSaveFolders => "open-save-folders",
            KuduPrivacyTraceKind::WindowsNetworkDriveHistory => "network-drive-history",
            KuduPrivacyTraceKind::WindowsRemoteDesktopHistory => "remote-desktop-history",
            _ => "unsupported",
        })
        .filter(|category| *category != "unsupported")
}

impl KuduPrivacyTraceProvider for WindowsKuduPrivacyTraces {
    fn is_supported(&self) -> bool {
        cfg!(windows)
    }

    fn can_clean(&self) -> bool {
        cfg!(windows)
    }

    fn scan(&self, cancellation: &CancellationToken) -> Result<KuduPrivacyTraceScan, String> {
        #[cfg(windows)]
        {
            scan_registry_lists(&self.session, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = cancellation;
            Err("Windows privacy trace cleanup is unavailable on this platform.".to_owned())
        }
    }

    fn clean_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        explicitly_confirmed: bool,
        cancellation: &CancellationToken,
    ) -> Result<KuduPrivacyTraceCleanResult, String> {
        #[cfg(windows)]
        {
            clean_registry_lists(
                &self.session,
                scan_id,
                ids,
                explicitly_confirmed,
                cancellation,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (scan_id, ids, explicitly_confirmed, cancellation);
            Err("Windows privacy trace cleanup is unavailable on this platform.".to_owned())
        }
    }
}

#[cfg(windows)]
fn scan_registry_lists(
    session: &Mutex<Option<ScanSession>>,
    cancellation: &CancellationToken,
) -> Result<KuduPrivacyTraceScan, String> {
    use app_core::operation_id::OperationId;

    *session
        .lock()
        .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())? = None;
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }
    let mut budget = MAX_SCAN_BYTES;
    let mut groups = Vec::new();
    for definition in REGISTRY_LISTS {
        if cancellation.is_cancelled() {
            return Err("Privacy trace scan was cancelled.".to_owned());
        }
        let Some(snapshot) = capture_registry_tree(definition.key, &mut budget)? else {
            continue;
        };
        let Some(group) = build_group(definition, snapshot) else {
            continue;
        };
        groups.push(group);
    }
    if cancellation.is_cancelled() {
        return Err("Privacy trace scan was cancelled.".to_owned());
    }

    let scan_id = OperationId::new().to_string();
    let mut cached = HashMap::with_capacity(groups.len());
    let candidates = groups
        .into_iter()
        .enumerate()
        .map(|(index, group)| {
            let id = format!("{scan_id}-{index}");
            let candidate = KuduPrivacyTraceCandidate {
                id: id.clone(),
                kind: group.definition.kind,
                size_bytes: group.snapshot.bytes as u64,
                entry_count: Some(group.entry_count),
            };
            cached.insert(id, group);
            candidate
        })
        .collect();
    *session
        .lock()
        .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())? = Some(ScanSession {
        id: scan_id.clone(),
        groups: cached,
    });
    Ok(KuduPrivacyTraceScan {
        scan_id,
        candidates,
        read_only_summaries: Vec::new(),
    })
}

#[cfg(windows)]
fn build_group(
    definition: RegistryListDefinition,
    snapshot: RegistryTreeSnapshot,
) -> Option<CachedRegistryGroup> {
    let entry_names = snapshot
        .root
        .values
        .iter()
        .filter(|value| is_entry_value(definition.entries, value))
        .map(|value| value.name.clone())
        .collect::<Vec<_>>();
    let order_names = snapshot
        .root
        .values
        .iter()
        .filter(|value| is_order_value(definition.order, value))
        .map(|value| value.name.clone())
        .collect::<Vec<_>>();

    let mut deletable_subkeys = Vec::new();
    let mut subkey_entry_count = 0usize;
    if definition.include_subkey_lists {
        for (name, child) in &snapshot.children {
            let entries = child
                .values
                .iter()
                .filter(|value| is_entry_value(definition.entries, value))
                .count();
            let only_allowlisted_values = child.values.iter().all(|value| {
                is_entry_value(definition.entries, value) || is_order_value(definition.order, value)
            });
            if entries > 0 && only_allowlisted_values && child.subkeys.is_empty() {
                deletable_subkeys.push(name.clone());
                subkey_entry_count = subkey_entry_count.max(entries);
            }
        }
    }
    if entry_names.is_empty() && deletable_subkeys.is_empty() {
        return None;
    }
    let entry_count = entry_names.len().max(subkey_entry_count);
    Some(CachedRegistryGroup {
        definition,
        snapshot,
        entry_names,
        order_names,
        deletable_subkeys,
        entry_count,
    })
}

#[cfg(windows)]
fn is_entry_value(matcher: EntryMatcher, value: &RegistryValueSnapshot) -> bool {
    use windows::Win32::System::Registry::{REG_BINARY, REG_EXPAND_SZ, REG_SZ};
    match matcher {
        EntryMatcher::DecimalBinary => {
            value.value_type == REG_BINARY.0 && is_ascii_decimal(&value.name)
        }
        EntryMatcher::SingleLetterString => {
            value.value_type == REG_SZ.0 && is_single_ascii_letter(&value.name)
        }
        EntryMatcher::UrlNumberString => {
            (value.value_type == REG_SZ.0 || value.value_type == REG_EXPAND_SZ.0)
                && value
                    .name
                    .get(..3)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("url"))
                && is_ascii_decimal(&value.name[3..])
        }
        EntryMatcher::RemoteDesktopNumberString => {
            value.value_type == REG_SZ.0
                && value
                    .name
                    .get(..3)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("mru"))
                && value.name.len() == 4
                && value.name.as_bytes()[3].is_ascii_digit()
        }
    }
}

#[cfg(windows)]
fn is_order_value(matcher: Option<OrderMatcher>, value: &RegistryValueSnapshot) -> bool {
    use windows::Win32::System::Registry::{REG_BINARY, REG_SZ};
    match matcher {
        Some(OrderMatcher::MruListString) => {
            value.name.eq_ignore_ascii_case("MRUList") && value.value_type == REG_SZ.0
        }
        Some(OrderMatcher::MruListExBinary) => {
            value.name.eq_ignore_ascii_case("MRUListEx") && value.value_type == REG_BINARY.0
        }
        None => false,
    }
}

#[cfg(windows)]
fn is_ascii_decimal(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(windows)]
fn is_single_ascii_letter(value: &str) -> bool {
    value.len() == 1 && value.as_bytes()[0].is_ascii_alphabetic()
}

#[cfg(windows)]
fn clean_registry_lists(
    session: &Mutex<Option<ScanSession>>,
    scan_id: &str,
    ids: &[String],
    explicitly_confirmed: bool,
    cancellation: &CancellationToken,
) -> Result<KuduPrivacyTraceCleanResult, String> {
    if !explicitly_confirmed
        || scan_id.is_empty()
        || ids.is_empty()
        || ids.len() > MAX_SELECTED_GROUPS
    {
        return Err("Review and explicitly confirm selected privacy traces first.".to_owned());
    }
    let session = session
        .lock()
        .map_err(|_| "Privacy trace scan state is unavailable.".to_owned())?;
    let session = session
        .as_ref()
        .filter(|session| session.id == scan_id)
        .ok_or_else(|| "Privacy trace scan expired. Scan again before cleaning.".to_owned())?;
    let unique_ids = ids.iter().map(String::as_str).collect::<HashSet<_>>();
    if unique_ids.len() != ids.len() || ids.iter().any(|id| !session.groups.contains_key(id)) {
        return Err("Privacy trace selection is invalid. Scan again before cleaning.".to_owned());
    }

    let mut result = KuduPrivacyTraceCleanResult::default();
    for id in ids {
        if cancellation.is_cancelled() {
            result.cancelled = true;
            result.skipped_count = result.skipped_count.saturating_add(1);
            continue;
        }
        let Some(group) = session.groups.get(id) else {
            result.skipped_count = result.skipped_count.saturating_add(1);
            continue;
        };
        match clean_one_group(group, cancellation) {
            GroupCleanResult::Cleaned => {
                result.removed_count = result.removed_count.saturating_add(1);
                result.removed_ids.push(id.clone());
            }
            GroupCleanResult::Skipped => {
                result.skipped_count = result.skipped_count.saturating_add(1);
            }
            GroupCleanResult::Cancelled => {
                result.cancelled = true;
                result.skipped_count = result.skipped_count.saturating_add(1);
            }
        }
    }
    Ok(result)
}

#[cfg(windows)]
enum GroupCleanResult {
    Cleaned,
    Skipped,
    Cancelled,
}

#[cfg(windows)]
fn clean_one_group(
    group: &CachedRegistryGroup,
    cancellation: &CancellationToken,
) -> GroupCleanResult {
    let mut budget = MAX_GROUP_BYTES;
    let Ok(Some(current)) = capture_registry_tree(group.definition.key, &mut budget) else {
        return GroupCleanResult::Skipped;
    };
    if current != group.snapshot {
        return GroupCleanResult::Skipped;
    }
    if cancellation.is_cancelled() {
        return GroupCleanResult::Cancelled;
    }
    let backup = crate::WindowsKuduRegistryBackup;
    if backup
        .create_privacy_trace_backup(group.definition.key, cancellation)
        .is_err()
    {
        return if cancellation.is_cancelled() {
            GroupCleanResult::Cancelled
        } else {
            GroupCleanResult::Skipped
        };
    }
    if cancellation.is_cancelled() {
        return GroupCleanResult::Cancelled;
    }
    let mut budget = MAX_GROUP_BYTES;
    let Ok(Some(after_backup)) = capture_registry_tree(group.definition.key, &mut budget) else {
        return GroupCleanResult::Skipped;
    };
    if after_backup != group.snapshot {
        return GroupCleanResult::Skipped;
    }

    let mut all_entries_removed = true;
    for name in &group.entry_names {
        if cancellation.is_cancelled() {
            return GroupCleanResult::Cancelled;
        }
        let Some(expected) = find_value(&group.snapshot.root, name) else {
            all_entries_removed = false;
            continue;
        };
        if delete_verified_value(group.definition.key, expected).is_err() {
            all_entries_removed = false;
        }
    }

    let mut all_subkeys_removed = true;
    for name in &group.deletable_subkeys {
        if cancellation.is_cancelled() {
            return GroupCleanResult::Cancelled;
        }
        let Some((_, expected)) = group
            .snapshot
            .children
            .iter()
            .find(|(child_name, _)| child_name.eq_ignore_ascii_case(name))
        else {
            all_subkeys_removed = false;
            continue;
        };
        if delete_verified_subkey(group.definition.key, name, expected).is_err() {
            all_subkeys_removed = false;
        }
    }

    if !all_entries_removed || !all_subkeys_removed || cancellation.is_cancelled() {
        return if cancellation.is_cancelled() {
            GroupCleanResult::Cancelled
        } else {
            GroupCleanResult::Skipped
        };
    }

    let mut budget = MAX_GROUP_BYTES;
    let Ok(Some(current)) = capture_registry_tree(group.definition.key, &mut budget) else {
        return GroupCleanResult::Skipped;
    };
    let has_new_root_entries = current
        .root
        .values
        .iter()
        .any(|value| is_entry_value(group.definition.entries, value))
        || group
            .entry_names
            .iter()
            .any(|name| find_value(&current.root, name).is_some());
    let mut expected_remaining_subkeys = group
        .snapshot
        .root
        .subkeys
        .iter()
        .filter(|name| {
            !group
                .deletable_subkeys
                .iter()
                .any(|removed| removed.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect::<Vec<_>>();
    expected_remaining_subkeys.sort_by_key(|name| name.to_ascii_lowercase());
    if has_new_root_entries || current.root.subkeys != expected_remaining_subkeys {
        return GroupCleanResult::Skipped;
    }

    if !group.order_names.is_empty() {
        for name in &group.order_names {
            if cancellation.is_cancelled() {
                return GroupCleanResult::Cancelled;
            }
            let Some(expected) = find_value(&group.snapshot.root, name) else {
                return GroupCleanResult::Skipped;
            };
            if delete_verified_value(group.definition.key, expected).is_err() {
                return GroupCleanResult::Skipped;
            }
        }
    }
    if cancellation.is_cancelled() {
        GroupCleanResult::Cancelled
    } else {
        GroupCleanResult::Cleaned
    }
}

#[cfg(windows)]
fn find_value<'a>(
    snapshot: &'a RegistryKeySnapshot,
    name: &str,
) -> Option<&'a RegistryValueSnapshot> {
    snapshot
        .values
        .iter()
        .find(|value| value.name.eq_ignore_ascii_case(name))
}

#[cfg(windows)]
fn delete_verified_value(key_path: &str, expected: &RegistryValueSnapshot) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    };
    let current = read_registry_value(key_path, &expected.name)?;
    if current.as_ref() != Some(expected) {
        return Err("Privacy trace value changed after review.".to_owned());
    }
    let subkey = registry_subkey(key_path)?;
    let wide_path = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status.0 != 0 {
        return Err(format!(
            "Open registry list failed: Windows error {}.",
            status.0
        ));
    }
    let _guard = RegistryKeyGuard(key);
    let value_name = wide(&expected.name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(value_name.as_ptr())) };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!(
            "Delete registry list value failed: Windows error {}.",
            status.0
        ))
    }
}

#[cfg(windows)]
fn delete_verified_subkey(
    parent_path: &str,
    child_name: &str,
    expected: &RegistryKeySnapshot,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegDeleteKeyW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    };
    let child_path = format!("{parent_path}\\{child_name}");
    let mut budget = MAX_GROUP_BYTES;
    let current = capture_registry_key(&child_path, &mut budget)?
        .ok_or_else(|| "Privacy trace sublist disappeared after review.".to_owned())?;
    if current != *expected || !current.subkeys.is_empty() {
        return Err("Privacy trace sublist changed after review.".to_owned());
    }
    let subkey = registry_subkey(parent_path)?;
    let wide_path = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut key,
        )
    };
    if status.0 != 0 {
        return Err(format!(
            "Open registry list failed: Windows error {}.",
            status.0
        ));
    }
    let _guard = RegistryKeyGuard(key);
    let child = wide(child_name);
    let status = unsafe { RegDeleteKeyW(key, PCWSTR::from_raw(child.as_ptr())) };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!(
            "Delete registry sublist failed: Windows error {}.",
            status.0
        ))
    }
}

#[cfg(windows)]
fn read_registry_value(
    key_path: &str,
    value_name: &str,
) -> Result<Option<RegistryValueSnapshot>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE,
        REG_VALUE_TYPE,
    };
    let subkey = registry_subkey(key_path)?;
    let wide_path = wide(subkey);
    let name = wide(value_name);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "Open registry list failed: Windows error {}.",
            status.0
        ));
    }
    let _guard = RegistryKeyGuard(key);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut length = MAX_VALUE_BYTES as u32;
    let mut data = vec![0u8; MAX_VALUE_BYTES];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "Read registry list value failed: Windows error {}.",
            status.0
        ));
    }
    data.truncate(length as usize);
    Ok(Some(RegistryValueSnapshot {
        name: value_name.to_owned(),
        value_type: value_type.0,
        data,
    }))
}

#[cfg(windows)]
fn capture_registry_tree(
    key_path: &str,
    budget: &mut usize,
) -> Result<Option<RegistryTreeSnapshot>, String> {
    let mut group_budget = MAX_GROUP_BYTES.min(*budget);
    let mut value_data = vec![0u8; MAX_VALUE_BYTES];
    let Some(root) =
        capture_registry_key_with_buffer(key_path, &mut group_budget, &mut value_data)?
    else {
        return Ok(None);
    };
    let mut children = Vec::new();
    for child_name in &root.subkeys {
        let child_path = format!("{key_path}\\{child_name}");
        let child =
            capture_registry_key_with_buffer(&child_path, &mut group_budget, &mut value_data)?
                .ok_or_else(|| {
                    "Privacy trace registry sublist changed during scanning.".to_owned()
                })?;
        children.push((child_name.clone(), child));
    }
    let bytes = MAX_GROUP_BYTES.min(*budget).saturating_sub(group_budget);
    *budget = (*budget)
        .checked_sub(bytes)
        .ok_or_else(|| "Privacy trace registry scan exceeded its size limit.".to_owned())?;
    Ok(Some(RegistryTreeSnapshot {
        root,
        children,
        bytes,
    }))
}

#[cfg(windows)]
fn capture_registry_key(
    key_path: &str,
    budget: &mut usize,
) -> Result<Option<RegistryKeySnapshot>, String> {
    let mut value_data = vec![0u8; MAX_VALUE_BYTES];
    capture_registry_key_with_buffer(key_path, budget, &mut value_data)
}

#[cfg(windows)]
fn capture_registry_key_with_buffer(
    key_path: &str,
    budget: &mut usize,
    value_data: &mut [u8],
) -> Result<Option<RegistryKeySnapshot>, String> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };
    let subkey = registry_subkey(key_path)?;
    let wide_path = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "Read privacy trace registry list failed: Windows error {}.",
            status.0
        ));
    }
    let _guard = RegistryKeyGuard(key);

    let mut values = Vec::new();
    let mut value_name = vec![0u16; 16_384];
    for index in 0..=MAX_VALUES_PER_KEY {
        let mut name_length = value_name.len() as u32;
        let mut value_type = 0u32;
        let mut data_length = value_data.len() as u32;
        let status = unsafe {
            RegEnumValueW(
                key,
                index as u32,
                PWSTR::from_raw(value_name.as_mut_ptr()),
                &mut name_length,
                None,
                Some(&mut value_type),
                Some(value_data.as_mut_ptr()),
                Some(&mut data_length),
            )
        };
        if status.0 == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        if status.0 != 0 {
            return Err(format!(
                "Enumerate privacy trace registry values failed: Windows error {}.",
                status.0
            ));
        }
        let value_name_string = String::from_utf16_lossy(&value_name[..name_length as usize]);
        *budget = (*budget)
            .checked_sub(data_length as usize + value_name_string.len().saturating_mul(2))
            .ok_or_else(|| "Privacy trace registry scan exceeded its size limit.".to_owned())?;
        values.push(RegistryValueSnapshot {
            name: value_name_string,
            value_type,
            data: value_data[..data_length as usize].to_vec(),
        });
        if index == MAX_VALUES_PER_KEY {
            return Err("Privacy trace registry key exceeded its value-count limit.".to_owned());
        }
    }
    values.sort_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then(left.value_type.cmp(&right.value_type))
    });

    let mut subkeys = Vec::new();
    for index in 0..=MAX_CHILD_KEYS_PER_GROUP {
        let mut name = vec![0u16; 512];
        let mut name_length = name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                key,
                index as u32,
                PWSTR::from_raw(name.as_mut_ptr()),
                &mut name_length,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        if status.0 != 0 {
            return Err(format!(
                "Enumerate privacy trace registry sublists failed: Windows error {}.",
                status.0
            ));
        }
        let child_name = String::from_utf16_lossy(&name[..name_length as usize]);
        *budget = (*budget)
            .checked_sub(child_name.len().saturating_mul(2))
            .ok_or_else(|| "Privacy trace registry scan exceeded its size limit.".to_owned())?;
        subkeys.push(child_name);
        if index == MAX_CHILD_KEYS_PER_GROUP {
            return Err("Privacy trace registry list exceeded its subkey-count limit.".to_owned());
        }
    }
    subkeys.sort_by_key(|name| name.to_ascii_lowercase());
    Ok(Some(RegistryKeySnapshot { values, subkeys }))
}

#[cfg(windows)]
fn registry_subkey(path: &str) -> Result<&str, String> {
    path.strip_prefix("HKEY_CURRENT_USER\\").ok_or_else(|| {
        "Privacy trace target is outside the current user's registry hive.".to_owned()
    })
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}
