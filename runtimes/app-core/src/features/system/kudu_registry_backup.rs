use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const KUDU_REGISTRY_BACKUP_MAX_BYTES: usize = 32 * 1024 * 1024;
pub const KUDU_REGISTRY_BACKUP_MAX_SECTIONS: usize = 10_000;
pub const KUDU_REGISTRY_BACKUP_MAX_LISTED: usize = 100;
pub const KUDU_REGISTRY_BACKUP_MAX_KEYS_SHOWN: usize = 50;

const REG_HEADER: &str = "Windows Registry Editor Version 5.00";
const HIVE_LOCAL_MACHINE: &str = "HKEY_LOCAL_MACHINE";
const HIVE_CURRENT_USER: &str = "HKEY_CURRENT_USER";
const HIVE_CLASSES_ROOT: &str = "HKEY_CLASSES_ROOT";
const REGISTRY_SCOPES: &[&str] = &[
    "HKEY_LOCAL_MACHINE\\SOFTWARE",
    "HKEY_CURRENT_USER\\SOFTWARE",
    "HKEY_CLASSES_ROOT",
    "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services",
    "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Terminal Server",
];
const CONTEXT_MENU_SCOPES: &[&str] = &["HKEY_CLASSES_ROOT", "HKEY_CURRENT_USER\\SOFTWARE\\Classes"];
const PRIVACY_TRACE_SCOPES: &[&str] = &["HKEY_CURRENT_USER\\SOFTWARE"];
const PRE_RESTORE_SCOPES: &[&str] = &[
    "HKEY_LOCAL_MACHINE\\SOFTWARE",
    "HKEY_CURRENT_USER\\SOFTWARE",
    "HKEY_CLASSES_ROOT",
    "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services",
    "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Terminal Server",
    "HKEY_CURRENT_USER\\SOFTWARE\\Classes",
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegistryBackupSource {
    Registry,
    ContextMenu,
    PrivacyTraces,
    PreRestore,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegistryBackupBlock {
    FullExport,
    TooLarge,
    Format,
    Deletion,
    ForbiddenKey,
    Empty,
    Unreadable,
    Unverified,
    ClassesRoot,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryBackup {
    pub name: String,
    pub source: RegistryBackupSource,
    pub size: u64,
    pub modified_at: String,
    pub keys: Vec<String>,
    pub key_count: usize,
    pub restorable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<RegistryBackupBlock>,
    pub requires_admin: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryRestoreResult {
    pub name: String,
    pub keys: Vec<String>,
    pub pre_restore_backup: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryBackupSection {
    pub key: String,
    pub deleted: bool,
    pub values: Vec<String>,
    pub deleted_values: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedRegistryExport {
    pub keys: Vec<String>,
    pub sections: Vec<RegistryBackupSection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryBackupAssessment {
    pub keys: Vec<String>,
    pub requires_admin: bool,
    pub blocked: Option<RegistryBackupBlock>,
    pub sections: Vec<RegistryBackupSection>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegistryKeyState {
    pub exists: bool,
    /// Lower-case value names whose presence was checked for this key.
    pub present_values: HashSet<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RegistryBackupTargets {
    pub keys: Vec<String>,
    pub tasks: Vec<String>,
}

pub trait KuduRegistryBackupProvider: Send + Sync {
    fn list_backups(&self) -> Result<Vec<RegistryBackup>, String>;
    fn is_elevated(&self) -> bool;
    /// Export one allow-listed HKCU privacy-trace key to the shared recovery
    /// store. Implementations must seal the exact published bytes and fail
    /// closed before the caller mutates the registry.
    fn create_privacy_trace_backup(
        &self,
        key: &str,
        cancel: &crate::cancellation::CancellationToken,
    ) -> Result<(), String> {
        let _ = (key, cancel);
        Err("Privacy trace registry backups are unavailable on this platform.".to_owned())
    }
    /// Write every registry and task snapshot required by these cleaner fixes.
    /// Any cancellation, missing target, size/path violation, write error, or
    /// failed integrity seal must return `Err`; the caller must not mutate the
    /// registry after an error.
    fn create_cleaner_backup(
        &self,
        entries: &[crate::kudu_registry_cleaner::RegistryEntry],
        full: bool,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String>;
    fn restore_backup(&self, name: &str) -> Result<RegistryRestoreResult, String>;
    fn reveal_backup(&self, name: &str) -> Result<(), String>;
    fn open_backup_folder(&self) -> Result<(), String>;
}

/// Select the registry branches and scheduled tasks touched by cleaner fixes.
/// Value operations back up their containing key; key operations back up the
/// key itself; task operations retain the task's full path for XML export.
pub fn collect_registry_backup_targets(
    entries: &[crate::kudu_registry_cleaner::RegistryEntry],
) -> RegistryBackupTargets {
    use crate::kudu_registry_cleaner::RegistryFixOperation;

    let mut targets = RegistryBackupTargets::default();
    let mut seen_keys = HashSet::new();
    let mut seen_tasks = HashSet::new();
    for entry in entries {
        let Some(fix) = &entry.fix else {
            continue;
        };
        match fix.op {
            RegistryFixOperation::DeleteValue
            | RegistryFixOperation::DeleteKey
            | RegistryFixOperation::SetValue => {
                let key = fix
                    .key
                    .as_deref()
                    .filter(|key| !key.is_empty())
                    .unwrap_or(&entry.key_path);
                if !key.is_empty() && seen_keys.insert(key.to_ascii_lowercase()) {
                    targets.keys.push(key.to_owned());
                }
            }
            RegistryFixOperation::DisableTask | RegistryFixOperation::DeleteTask => {
                if !entry.key_path.is_empty()
                    && seen_tasks.insert(entry.key_path.to_ascii_lowercase())
                {
                    targets.tasks.push(entry.key_path.clone());
                }
            }
        }
    }
    targets
}

/// Return the legacy backing hives for an HKCR key. HKCR is a merged view;
/// exporting/importing it directly cannot preserve whether data came from the
/// machine or current-user classes hive.
pub fn backing_registry_keys(key: &str) -> Vec<String> {
    for prefix in ["HKCR\\", "HKEY_CLASSES_ROOT\\"] {
        if key
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            let suffix = &key[prefix.len()..];
            if !suffix.is_empty() {
                return vec![
                    format!("HKLM\\SOFTWARE\\Classes\\{suffix}"),
                    format!("HKCU\\SOFTWARE\\Classes\\{suffix}"),
                ];
            }
        }
    }
    vec![key.to_owned()]
}

pub fn is_valid_registry_backup_name(name: &str) -> bool {
    let rest = if let Some(rest) = name.strip_prefix("registry-backup-") {
        rest
    } else if let Some(rest) = name.strip_prefix("privacy-traces-backup-") {
        rest
    } else if let Some(rest) = name.strip_prefix("pre-restore-backup-") {
        rest
    } else {
        return false;
    };
    let Some(stem) = rest.strip_suffix(".reg") else {
        return false;
    };
    (1..=160).contains(&stem.len())
        && !name.contains("..")
        && stem
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

pub fn classify_registry_backup_name(name: &str) -> (RegistryBackupSource, bool) {
    if has_timestamped_prefix(name, "registry-backup-targeted-") {
        return (RegistryBackupSource::Registry, true);
    }
    if name.starts_with("registry-backup-context-menu-") {
        return (RegistryBackupSource::ContextMenu, false);
    }
    if name.starts_with("privacy-traces-backup-") {
        return (RegistryBackupSource::PrivacyTraces, true);
    }
    if name.starts_with("pre-restore-backup-") {
        return (
            RegistryBackupSource::PreRestore,
            has_timestamped_prefix(name, "pre-restore-backup-"),
        );
    }
    (RegistryBackupSource::Registry, false)
}

fn has_timestamped_prefix(name: &str, prefix: &str) -> bool {
    let Some(timestamp) = name
        .strip_prefix(prefix)
        .and_then(|value| value.strip_suffix(".reg"))
    else {
        return false;
    };
    let bytes = timestamp.as_bytes();
    bytes.len() == 24
        && [4, 7, 10, 13, 16, 19, 23]
            .into_iter()
            .zip(*b"--T---Z")
            .all(|(index, expected)| bytes[index] == expected)
        && bytes.iter().enumerate().all(|(index, byte)| {
            [4, 7, 10, 13, 16, 19, 23].contains(&index) || byte.is_ascii_digit()
        })
}

pub fn parse_registry_export(
    bytes: &[u8],
    allow_deletions: bool,
) -> Result<ParsedRegistryExport, RegistryBackupBlock> {
    if bytes.len() < 2 || bytes[0..2] != [0xff, 0xfe] || bytes.len() % 2 != 0 {
        return Err(RegistryBackupBlock::Format);
    }
    let units = bytes[2..]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let text = String::from_utf16_lossy(&units);
    let mut lines = text.split("\r\n");
    if lines.next() != Some(REG_HEADER) {
        return Err(RegistryBackupBlock::Format);
    }
    let mut sections: Vec<RegistryBackupSection> = Vec::new();
    let mut continued = false;
    for line in lines {
        if line.contains('\r') || line.contains('\n') {
            return Err(RegistryBackupBlock::Format);
        }
        if continued {
            if !is_hex_continuation(line) {
                return Err(RegistryBackupBlock::Format);
            }
            continued = line.ends_with('\\');
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if let Some((deleted, key)) = parse_registry_section_header(line) {
            if deleted && !allow_deletions {
                return Err(RegistryBackupBlock::Deletion);
            }
            sections.push(RegistryBackupSection {
                key: key.to_owned(),
                deleted,
                values: Vec::new(),
                deleted_values: Vec::new(),
            });
            continue;
        }
        let Some(section) = sections.last_mut() else {
            return Err(RegistryBackupBlock::Format);
        };
        if section.deleted {
            return Err(RegistryBackupBlock::Format);
        }
        let Some((name, data)) = parse_registry_value_line(line) else {
            return Err(RegistryBackupBlock::Format);
        };
        if data == "-" {
            if !allow_deletions {
                return Err(RegistryBackupBlock::Deletion);
            }
            section.deleted_values.push(name);
            continue;
        }
        if let Some(payload) = registry_hex_payload(data) {
            if !is_hex_bytes(payload) {
                return Err(RegistryBackupBlock::Format);
            }
            continued = payload.ends_with('\\');
        } else if !is_valid_registry_string(data) && !is_registry_dword(data) {
            return Err(RegistryBackupBlock::Format);
        }
        section.values.push(name);
    }
    if continued {
        return Err(RegistryBackupBlock::Format);
    }
    if sections.is_empty() {
        return Err(RegistryBackupBlock::Empty);
    }
    let keys = sections.iter().map(|section| section.key.clone()).collect();
    Ok(ParsedRegistryExport { keys, sections })
}

fn parse_registry_section_header(line: &str) -> Option<(bool, &str)> {
    if !line.starts_with('[') || !line.ends_with(']') || line.len() < 3 {
        return None;
    }
    let inner = &line[1..line.len() - 1];
    let (deleted, key) = inner
        .strip_prefix('-')
        .map_or((false, inner), |key| (true, key));
    (!key.is_empty()).then_some((deleted, key))
}

fn parse_registry_value_line(line: &str) -> Option<(String, &str)> {
    if let Some(data) = line.strip_prefix("@=") {
        return Some((String::new(), data));
    }
    if !line.starts_with('"') {
        return None;
    }
    let mut name = String::new();
    let mut offset = 1;
    while offset < line.len() {
        let character = line[offset..].chars().next()?;
        match character {
            '"' => {
                let data_start = offset + 1;
                return line[data_start..]
                    .strip_prefix('=')
                    .map(|data| (name, data));
            }
            '\\' => {
                offset += 1;
                let escaped = line[offset..].chars().next()?;
                if escaped != '"' && escaped != '\\' {
                    return None;
                }
                name.push(escaped);
                offset += escaped.len_utf8();
            }
            '\r' | '\n' => return None,
            other => {
                name.push(other);
                offset += other.len_utf8();
            }
        }
    }
    None
}

fn registry_hex_payload(data: &str) -> Option<&str> {
    if let Some(payload) = data.strip_prefix("hex:") {
        return Some(payload);
    }
    let typed_hex = data.strip_prefix("hex(")?;
    let close = typed_hex.find("):")?;
    let kind = &typed_hex[..close];
    if kind.is_empty() || kind.len() > 8 || !kind.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(&typed_hex[close + 2..])
}

fn is_hex_bytes(payload: &str) -> bool {
    let continuation = payload.ends_with('\\');
    let mut bytes = if continuation {
        &payload[..payload.len() - 1]
    } else {
        payload
    };
    if continuation && bytes.is_empty() {
        return true;
    }
    if continuation && bytes.ends_with(',') {
        bytes = &bytes[..bytes.len() - 1];
    }
    if bytes.is_empty() {
        return !continuation;
    }
    bytes
        .split(',')
        .all(|part| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn is_hex_continuation(line: &str) -> bool {
    let bytes = line.trim_start_matches(' ');
    !bytes.is_empty() && line.starts_with(' ') && is_hex_bytes(bytes)
}

fn is_valid_registry_string(data: &str) -> bool {
    if !data.starts_with('"') {
        return false;
    }
    let line = format!("\"value\"={data}");
    let Some((_, remainder)) = parse_registry_value_line(&line) else {
        return false;
    };
    let Some(value) = remainder.strip_prefix('"') else {
        return false;
    };
    let mut offset = 0;
    while offset < value.len() {
        let Some(character) = value[offset..].chars().next() else {
            return false;
        };
        match character {
            '"' => return offset + 1 == value.len(),
            '\\' => {
                offset += 1;
                let Some(escaped) = value[offset..].chars().next() else {
                    return false;
                };
                if escaped != '"' && escaped != '\\' {
                    return false;
                }
                offset += escaped.len_utf8();
            }
            '\r' | '\n' => return false,
            other => offset += other.len_utf8(),
        }
    }
    false
}

fn is_registry_dword(data: &str) -> bool {
    data.strip_prefix("dword:")
        .is_some_and(|value| value.len() == 8 && value.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub fn registry_value_name(name: &str) -> String {
    if name.is_empty() {
        "@".to_owned()
    } else {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

pub fn top_level_registry_keys(keys: &[String]) -> Vec<String> {
    let all = keys
        .iter()
        .map(|key| key.to_ascii_uppercase())
        .collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut roots = Vec::new();
    for key in keys {
        let upper = key.to_ascii_uppercase();
        if !seen.insert(upper.clone()) {
            continue;
        }
        let parts = upper.split('\\').collect::<Vec<_>>();
        let nested = (1..parts.len()).any(|length| all.contains(&parts[..length].join("\\")));
        if !nested {
            roots.push(key.clone());
        }
    }
    roots
}

pub fn registry_parent_key(key: &str) -> Option<&str> {
    let index = key.rfind('\\')?;
    (index > 0).then_some(&key[..index])
}

/// Build .reg deletion entries from the state observed before an import.
/// State maps use upper-case key paths and lower-case value names; absent entries
/// are unknown and never treated as missing.
pub fn build_registry_tombstones(
    sections: &[RegistryBackupSection],
    states: &HashMap<String, RegistryKeyState>,
    scopes: &[&str],
) -> String {
    let mut groups = Vec::<(String, Vec<String>, HashSet<String>)>::new();
    let mut group_indices = HashMap::<String, usize>::new();
    for section in sections {
        let upper_key = section.key.to_ascii_uppercase();
        let index = *group_indices.entry(upper_key).or_insert_with(|| {
            let index = groups.len();
            groups.push((section.key.clone(), Vec::new(), HashSet::new()));
            index
        });
        let (_, names, seen_names) = &mut groups[index];
        for name in section.values.iter().chain(section.deleted_values.iter()) {
            let normalized = name.to_lowercase();
            if seen_names.insert(normalized) {
                names.push(name.clone());
            }
        }
    }

    let is_known_absent = |key: &str| {
        states
            .get(&key.to_ascii_uppercase())
            .is_some_and(|state| !state.exists)
    };
    let can_delete = |key: &str| is_deletable_registry_ancestor(key, scopes);
    let mut absent = Vec::new();
    for (key, _, _) in &groups {
        if !is_known_absent(key) {
            continue;
        }
        let mut highest = key.as_str();
        let mut parent = registry_parent_key(key);
        while let Some(candidate) = parent {
            if !can_delete(candidate) || !is_known_absent(candidate) {
                break;
            }
            highest = candidate;
            parent = registry_parent_key(candidate);
        }
        absent.push(highest.to_owned());
    }

    let absent = top_level_registry_keys(&absent);
    let mut output = absent
        .iter()
        .map(|key| format!("[-{key}]\r\n\r\n"))
        .collect::<String>();
    for (key, names, _) in groups {
        let Some(state) = states.get(&key.to_ascii_uppercase()) else {
            continue;
        };
        if !state.exists {
            continue;
        }
        let missing = names
            .into_iter()
            .filter(|name| !state.present_values.contains(&name.to_lowercase()))
            .collect::<Vec<_>>();
        if missing.is_empty() {
            continue;
        }
        output.push('[');
        output.push_str(&key);
        output.push_str("]\r\n");
        for name in missing {
            output.push_str(&registry_value_name(&name));
            output.push_str("=-\r\n");
        }
        output.push_str("\r\n");
    }
    output
}

pub fn is_broad_registry_root(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    let parts = upper.split('\\').collect::<Vec<_>>();
    if parts.len() <= 1 || (parts[0] != HIVE_CLASSES_ROOT && parts.len() <= 2) {
        return true;
    }
    const BROAD: &[&str] = &[
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\CLASSES",
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\CLIENTS",
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\MICROSOFT",
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\POLICIES",
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432NODE",
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432NODE\\MICROSOFT",
        "HKEY_CURRENT_USER\\SOFTWARE\\CLASSES",
        "HKEY_CURRENT_USER\\SOFTWARE\\MICROSOFT",
        "HKEY_CURRENT_USER\\SOFTWARE\\POLICIES",
        "HKEY_LOCAL_MACHINE\\SYSTEM\\CURRENTCONTROLSET",
        "HKEY_LOCAL_MACHINE\\SYSTEM\\CURRENTCONTROLSET\\CONTROL",
        "HKEY_LOCAL_MACHINE\\SYSTEM\\CURRENTCONTROLSET\\SERVICES",
    ];
    if BROAD.contains(&upper.as_str()) {
        return true;
    }
    let class_branches = [
        "CLSID",
        "INTERFACE",
        "TYPELIB",
        "MIME",
        "MIME\\DATABASE",
        "WOW6432NODE",
        "WOW6432NODE\\CLSID",
        "*",
        "*\\SHELL",
        "*\\SHELLEX",
        "DIRECTORY",
        "DIRECTORY\\SHELL",
        "DIRECTORY\\SHELLEX",
        "DIRECTORY\\BACKGROUND",
        "DIRECTORY\\BACKGROUND\\SHELL",
        "DIRECTORY\\BACKGROUND\\SHELLEX",
        "FOLDER",
        "FOLDER\\SHELL",
        "FOLDER\\SHELLEX",
        "DRIVE",
        "DRIVE\\SHELL",
        "DRIVE\\SHELLEX",
        "ALLFILESYSTEMOBJECTS",
        "ALLFILESYSTEMOBJECTS\\SHELL",
        "ALLFILESYSTEMOBJECTS\\SHELLEX",
    ];
    [
        HIVE_CLASSES_ROOT,
        "HKEY_LOCAL_MACHINE\\SOFTWARE\\CLASSES",
        "HKEY_CURRENT_USER\\SOFTWARE\\CLASSES",
    ]
    .iter()
    .any(|base| {
        class_branches
            .iter()
            .any(|branch| format!("{base}\\{branch}") == upper)
    })
}

pub fn is_deletable_registry_ancestor(key: &str, scopes: &[&str]) -> bool {
    !key.split('\\').any(str::is_empty)
        && !is_broad_registry_root(key)
        && !is_forbidden_registry_key(key)
        && scopes.iter().any(|scope| {
            let upper_key = key.to_ascii_uppercase();
            let upper_scope = scope.to_ascii_uppercase();
            upper_key.starts_with(&(upper_scope.clone() + "\\"))
        })
}

pub fn assess_registry_backup(name: &str, bytes: &[u8], sealed: bool) -> RegistryBackupAssessment {
    let (source, targeted) = classify_registry_backup_name(name);
    let allow_deletions = sealed
        && source == RegistryBackupSource::PreRestore
        && has_timestamped_prefix(name, "pre-restore-backup-");
    let parsed = match parse_registry_export(bytes, allow_deletions) {
        Ok(parsed) => parsed,
        Err(blocked) => {
            return RegistryBackupAssessment {
                keys: Vec::new(),
                requires_admin: false,
                blocked: Some(blocked),
                sections: Vec::new(),
            };
        }
    };
    let roots = top_level_registry_keys(&parsed.keys);
    let scopes = scopes_for_backup(source);
    let forbidden = parsed.keys.iter().any(|key| {
        key.split('\\').any(str::is_empty)
            || is_forbidden_registry_key(key)
            || !scopes
                .iter()
                .any(|scope| is_under_registry_scope(key, scope))
    }) || parsed
        .sections
        .iter()
        .filter(|section| section.deleted)
        .any(|section| !is_deletable_registry_ancestor(&section.key, scopes));
    let blocked = if forbidden {
        Some(RegistryBackupBlock::ForbiddenKey)
    } else if !targeted
        || parsed.keys.len() > KUDU_REGISTRY_BACKUP_MAX_SECTIONS
        || roots.iter().any(|key| is_broad_registry_root(key))
    {
        Some(RegistryBackupBlock::FullExport)
    } else if parsed
        .keys
        .iter()
        .any(|key| is_under_registry_scope(key, HIVE_CLASSES_ROOT))
    {
        Some(RegistryBackupBlock::ClassesRoot)
    } else if !sealed {
        Some(RegistryBackupBlock::Unverified)
    } else {
        None
    };
    RegistryBackupAssessment {
        keys: roots,
        requires_admin: true,
        blocked,
        sections: parsed.sections,
    }
}

pub fn backup_scopes(source: RegistryBackupSource) -> &'static [&'static str] {
    scopes_for_backup(source)
}

fn scopes_for_backup(source: RegistryBackupSource) -> &'static [&'static str] {
    match source {
        RegistryBackupSource::Registry => REGISTRY_SCOPES,
        RegistryBackupSource::ContextMenu => CONTEXT_MENU_SCOPES,
        RegistryBackupSource::PrivacyTraces => PRIVACY_TRACE_SCOPES,
        RegistryBackupSource::PreRestore => PRE_RESTORE_SCOPES,
    }
}

fn is_under_registry_scope(key: &str, scope: &str) -> bool {
    let key = key.to_ascii_uppercase();
    let scope = scope.to_ascii_uppercase();
    key == scope || key.starts_with(&(scope + "\\"))
}

fn is_forbidden_registry_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    if ["HKEY_LOCAL_MACHINE\\SAM", "HKEY_LOCAL_MACHINE\\SECURITY"]
        .iter()
        .any(|root| is_under_registry_scope(&upper, root))
    {
        return true;
    }
    let parts = upper.split('\\').collect::<Vec<_>>();
    if parts.len() >= 5
        && parts[0] == HIVE_LOCAL_MACHINE
        && parts[1] == "SYSTEM"
        && parts[3] == "CONTROL"
        && parts[4] == "SESSION MANAGER"
    {
        return true;
    }
    for hive in [HIVE_LOCAL_MACHINE, HIVE_CURRENT_USER] {
        let mut expected = vec![hive, "SOFTWARE"];
        if parts.get(2) == Some(&"WOW6432NODE") {
            expected.push("WOW6432NODE");
        }
        expected.extend(["MICROSOFT", "WINDOWS NT", "CURRENTVERSION"]);
        if parts.len() > expected.len()
            && expected
                .iter()
                .enumerate()
                .all(|(i, part)| parts.get(i) == Some(part))
            && matches!(
                parts.get(expected.len()).copied(),
                Some("WINLOGON") | Some("IMAGE FILE EXECUTION OPTIONS")
            )
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "HKEY_CURRENT_USER\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";
    const TARGETED: &str = "registry-backup-targeted-2026-09-20T04-54-02-325Z.reg";
    const PRE_RESTORE: &str = "pre-restore-backup-2026-09-20T04-54-02-325Z.reg";

    fn reg_text(lines: &[&str]) -> Vec<u8> {
        let text = format!("{REG_HEADER}\r\n\r\n{}\r\n", lines.join("\r\n"));
        [
            vec![0xff, 0xfe],
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ]
        .concat()
    }

    fn key_file(keys: &[&str]) -> Vec<u8> {
        let lines = keys
            .iter()
            .map(|key| format!("[{key}]"))
            .collect::<Vec<_>>();
        let text = format!("{REG_HEADER}\r\n\r\n{}\r\n", lines.join("\r\n"));
        [
            vec![0xff, 0xfe],
            text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        ]
        .concat()
    }

    #[test]
    fn parses_utf16le_sections_values_and_hex_continuations() {
        let parsed = parse_registry_export(
            &reg_text(&[
                "[HKEY_CURRENT_USER\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run]",
                "@=\"default\"",
                "\"a\\\"b\\\\c\"=\"x\\\"y\\\\z\"",
                "\"n\"=dword:00000001",
                "\"bin\"=hex:01,02,\\",
                "  03,04",
                "\"none\"=hex(0):",
                "",
            ]),
            false,
        )
        .unwrap();
        assert_eq!(parsed.keys, vec![RUN.to_owned()]);
        assert_eq!(
            parsed.sections[0],
            RegistryBackupSection {
                key: RUN.to_owned(),
                deleted: false,
                values: vec!["", "a\"b\\c", "n", "bin", "none"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                deleted_values: Vec::new(),
            }
        );
    }

    #[test]
    fn rejects_non_utf16_files_malformed_values_and_unknown_escapes() {
        let utf16 = format!("{REG_HEADER}\r\n\r\n[{RUN}]\r\n")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(
            parse_registry_export(&utf16, false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(b"Windows Registry Editor Version 5.00", false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["\"v\"=qword:1"]), false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["\"v\"=HEX:01"]), false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["\"v\"=\"a\\nb\""]), false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["; comment"]), false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["\"v\"=hex:01,\\", "  zz"]), false),
            Err(RegistryBackupBlock::Format)
        );
        assert_eq!(
            parse_registry_export(&reg_text(&["\"v\"=hex:01,\\"]), false),
            Err(RegistryBackupBlock::Format)
        );
    }

    #[test]
    fn allows_deletions_only_for_explicitly_allowed_pre_restore_content() {
        let file = reg_text(&[
            "[-HKEY_CURRENT_USER\\SOFTWARE\\Example\\Branch]",
            "",
            "[HKEY_CURRENT_USER\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run]",
            "@=-",
            "\"a\\\"b\"=-",
        ]);
        assert_eq!(
            parse_registry_export(&file, false),
            Err(RegistryBackupBlock::Deletion)
        );
        let parsed = parse_registry_export(&file, true).unwrap();
        assert!(parsed.sections[0].deleted);
        assert_eq!(
            parsed.sections[1].deleted_values,
            vec!["".to_owned(), "a\"b".to_owned()]
        );
    }

    #[test]
    fn classifies_timestamped_names_and_preserves_source_scopes() {
        assert_eq!(
            classify_registry_backup_name(TARGETED),
            (RegistryBackupSource::Registry, true)
        );
        assert_eq!(
            classify_registry_backup_name("registry-backup-HKCU-2026-09-20T04-54-02-325Z.reg"),
            (RegistryBackupSource::Registry, false)
        );
        assert_eq!(
            classify_registry_backup_name(PRE_RESTORE),
            (RegistryBackupSource::PreRestore, true)
        );
        assert_eq!(
            classify_registry_backup_name("registry-backup-context-menu-Directory-2026.reg"),
            (RegistryBackupSource::ContextMenu, false)
        );
        assert_eq!(
            classify_registry_backup_name("privacy-traces-backup-2026-09-20T04-54-02-325Z.reg"),
            (RegistryBackupSource::PrivacyTraces, true)
        );
        assert!(is_valid_registry_backup_name(TARGETED));
        assert!(is_valid_registry_backup_name(
            "privacy-traces-backup-2026-09-20T04-54-02-325Z.reg"
        ));
        assert!(!is_valid_registry_backup_name(
            "..\\registry-backup-targeted.reg"
        ));
        assert!(!is_valid_registry_backup_name("registry-backup-.reg"));
        assert!(!is_valid_registry_backup_name(&format!(
            "registry-backup-{}.reg",
            "a".repeat(161)
        )));
    }

    #[test]
    fn roots_and_scopes_block_broad_or_sensitive_imports() {
        let keys = vec![
            RUN.to_owned(),
            format!("{RUN}\\Child"),
            RUN.to_ascii_lowercase(),
            "HKEY_CURRENT_USER\\SOFTWARE\\Vendor\\Other".to_owned(),
        ];
        assert_eq!(
            top_level_registry_keys(&keys),
            vec![
                RUN.to_owned(),
                "HKEY_CURRENT_USER\\SOFTWARE\\Vendor\\Other".to_owned()
            ]
        );
        assert!(is_broad_registry_root(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft"
        ));
        assert!(is_broad_registry_root(
            "HKEY_CLASSES_ROOT\\Directory\\shell"
        ));
        assert!(is_broad_registry_root("HKEY_LOCAL_MACHINE\\SOFTWARE"));
        assert!(is_broad_registry_root("HKEY_CLASSES_ROOT\\CLSID"));
        assert!(is_broad_registry_root(
            "HKEY_CURRENT_USER\\SOFTWARE\\Classes\\Directory\\shell"
        ));
        assert!(!is_broad_registry_root(
            "HKEY_CURRENT_USER\\SOFTWARE\\Classes\\CLSID\\{1234}"
        ));
        assert!(is_forbidden_registry_key("HKEY_LOCAL_MACHINE\\SAM\\Policy"));
        assert!(is_forbidden_registry_key(
            "HKEY_LOCAL_MACHINE\\SYSTEM\\ControlSet001\\Control\\Session Manager"
        ));
        assert!(is_forbidden_registry_key(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon"
        ));
        assert!(is_forbidden_registry_key(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\a.exe"
        ));
        assert!(is_forbidden_registry_key(
            "HKEY_CURRENT_USER\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon"
        ));
        assert!(!is_deletable_registry_ancestor(
            "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Terminal Server",
            PRE_RESTORE_SCOPES
        ));
    }

    #[test]
    fn builds_tombstones_for_missing_keys_and_values_only() {
        let target = format!("{RUN}\\New\\Child");
        let absent_parent = format!("{RUN}\\New");
        let sections = vec![
            RegistryBackupSection {
                key: RUN.to_owned(),
                deleted: false,
                values: vec![
                    "Present".to_owned(),
                    "Missing".to_owned(),
                    "Removed".to_owned(),
                ],
                deleted_values: Vec::new(),
            },
            RegistryBackupSection {
                key: target.clone(),
                deleted: false,
                values: vec!["Child".to_owned()],
                deleted_values: Vec::new(),
            },
            RegistryBackupSection {
                key: target.to_ascii_lowercase(),
                deleted: false,
                values: vec!["missing".to_owned()],
                deleted_values: Vec::new(),
            },
        ];
        let mut states = HashMap::new();
        states.insert(
            RUN.to_ascii_uppercase(),
            RegistryKeyState {
                exists: true,
                present_values: HashSet::from(["present".to_owned()]),
            },
        );
        states.insert(
            target.to_ascii_uppercase(),
            RegistryKeyState {
                exists: false,
                present_values: HashSet::new(),
            },
        );
        states.insert(
            absent_parent.to_ascii_uppercase(),
            RegistryKeyState {
                exists: false,
                present_values: HashSet::new(),
            },
        );

        assert_eq!(
            build_registry_tombstones(&sections, &states, PRE_RESTORE_SCOPES),
            format!("[-{absent_parent}]\r\n\r\n[{RUN}]\r\n\"Missing\"=-\r\n\"Removed\"=-\r\n\r\n")
        );
        assert_eq!(registry_parent_key(&target), Some(absent_parent.as_str()));
        assert_eq!(registry_parent_key("HKEY_CURRENT_USER"), None);
    }

    #[test]
    fn assessment_requires_a_seal_and_reports_scope_failures_first() {
        let valid = assess_registry_backup(TARGETED, &key_file(&[RUN]), true);
        assert_eq!(valid.keys, vec![RUN.to_owned()]);
        assert!(valid.requires_admin);
        assert_eq!(valid.blocked, None);

        assert_eq!(
            assess_registry_backup(TARGETED, &key_file(&[RUN]), false).blocked,
            Some(RegistryBackupBlock::Unverified)
        );
        assert_eq!(
            assess_registry_backup(
                TARGETED,
                &key_file(&["HKEY_LOCAL_MACHINE\\SAM\\Policy"]),
                false
            )
            .blocked,
            Some(RegistryBackupBlock::ForbiddenKey)
        );
        assert_eq!(
            assess_registry_backup(
                "registry-backup-HKCU-2026-09-20T04-54-02-325Z.reg",
                &key_file(&[RUN]),
                true
            )
            .blocked,
            Some(RegistryBackupBlock::FullExport)
        );
    }

    #[test]
    fn only_sealed_timestamped_pre_restore_files_may_contain_tombstones() {
        let tombstones = reg_text(&[
            "[-HKEY_CURRENT_USER\\SOFTWARE\\Example\\Branch]",
            "",
            "[HKEY_CURRENT_USER\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run]",
            "@=-",
        ]);
        assert_eq!(
            assess_registry_backup(PRE_RESTORE, &tombstones, true).blocked,
            None
        );
        assert_eq!(
            assess_registry_backup(PRE_RESTORE, &tombstones, false).blocked,
            Some(RegistryBackupBlock::Deletion)
        );
        for name in [
            TARGETED,
            "privacy-traces-backup-2026-09-20T04-54-02-325Z.reg",
        ] {
            assert_eq!(
                assess_registry_backup(name, &tombstones, true).blocked,
                Some(RegistryBackupBlock::Deletion)
            );
        }
    }

    #[test]
    fn blocks_broad_sensitive_out_of_scope_and_merged_classes_root_keys() {
        let forbidden = [
            "HKEY_LOCAL_MACHINE\\SYSTEM\\Setup",
            "HKEY_USERS\\S-1-5-18\\Software\\Foo",
            "HKEY_CURRENT_CONFIG\\Software\\Foo",
            "HKEY_LOCAL_MACHINE\\SYSTEM\\ControlSet001\\Control\\Session Manager\\Environment",
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Image File Execution Options\\a.exe",
        ];
        for key in forbidden {
            assert_eq!(
                assess_registry_backup(TARGETED, &key_file(&[RUN, key]), true).blocked,
                Some(RegistryBackupBlock::ForbiddenKey),
                "key should be refused: {key}"
            );
        }

        for key in [
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft",
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\WOW6432Node",
            "HKEY_CURRENT_USER\\SOFTWARE\\Classes\\Directory\\shell",
            "HKEY_CLASSES_ROOT\\*\\shellex",
            "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Services",
        ] {
            assert_eq!(
                assess_registry_backup(TARGETED, &key_file(&[key]), true).blocked,
                Some(RegistryBackupBlock::FullExport),
                "broad root should be refused: {key}"
            );
        }

        let merged = "HKEY_CLASSES_ROOT\\CLSID\\{1234}";
        assert_eq!(
            assess_registry_backup(TARGETED, &key_file(&[merged]), true).blocked,
            Some(RegistryBackupBlock::ClassesRoot)
        );
        assert_eq!(
            assess_registry_backup(
                TARGETED,
                &key_file(&["HKEY_CURRENT_USER\\SOFTWARE\\Classes\\CLSID\\{1234}"]),
                true
            )
            .blocked,
            None
        );
    }

    #[test]
    fn refuses_targeted_backups_with_more_than_ten_thousand_sections() {
        let many = (0..=KUDU_REGISTRY_BACKUP_MAX_SECTIONS)
            .map(|index| format!("{RUN}\\K{index}"))
            .collect::<Vec<_>>();
        let keys = many.iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(
            assess_registry_backup(TARGETED, &key_file(&keys), true).blocked,
            Some(RegistryBackupBlock::FullExport)
        );
    }

    #[test]
    fn collects_cleaner_backup_targets_and_expands_legacy_hkcr_backing_keys() {
        use crate::kudu_registry_cleaner::{
            RegistryEntry, RegistryEntryType, RegistryFixAction, RegistryFixOperation, RegistryRisk,
        };

        let entry = |id: &str, key: &str, op| RegistryEntry {
            id: id.to_owned(),
            entry_type: RegistryEntryType::Broken,
            key_path: key.to_owned(),
            value_name: "Enabled".to_owned(),
            issue: "test".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: Some(RegistryFixAction {
                op,
                key: None,
                value: None,
                reg_type: None,
                data: None,
            }),
        };
        let mut value_entry = entry(
            "value",
            "HKCU\\SOFTWARE\\WrongFallback",
            RegistryFixOperation::DeleteValue,
        );
        value_entry.fix.as_mut().unwrap().key = Some("HKCU\\SOFTWARE\\Vendor\\Value".to_owned());
        let targets = collect_registry_backup_targets(&[
            entry("a", "HKCR\\CLSID\\{1234}", RegistryFixOperation::DeleteKey),
            entry("b", "HKCR\\CLSID\\{1234}", RegistryFixOperation::DeleteKey),
            value_entry,
            entry("c", "\\Vendor\\Task", RegistryFixOperation::DeleteTask),
        ]);

        assert_eq!(
            targets.keys,
            vec!["HKCR\\CLSID\\{1234}", "HKCU\\SOFTWARE\\Vendor\\Value"]
        );
        assert_eq!(targets.tasks, vec!["\\Vendor\\Task"]);
        assert_eq!(
            backing_registry_keys(&targets.keys[0]),
            vec![
                "HKLM\\SOFTWARE\\Classes\\CLSID\\{1234}",
                "HKCU\\SOFTWARE\\Classes\\CLSID\\{1234}"
            ]
        );
        assert_eq!(
            backing_registry_keys("HKEY_CLASSES_ROOT\\Interface\\{ABCD}"),
            vec![
                "HKLM\\SOFTWARE\\Classes\\Interface\\{ABCD}",
                "HKCU\\SOFTWARE\\Classes\\Interface\\{ABCD}"
            ]
        );
    }
}
