use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const SAFE_FOLDER_NAMES: &[&str] = crate::kudu_uninstall_safelist::SAFE_FOLDER_NAMES;
const SAFE_PREFIXES: &[&str] = crate::kudu_uninstall_safelist::SAFE_PREFIXES;

pub const KUDU_LEFTOVERS_CATEGORY: &str = "uninstallLeftovers";
pub const LEFTOVER_RECENCY_DAYS: u64 = 30;
pub const LEFTOVER_RECENCY_MILLISECONDS: u64 = LEFTOVER_RECENCY_DAYS * 24 * 60 * 60 * 1_000;
pub const MIN_LEFTOVER_BYTES: u64 = 1_024;
pub const MAX_OWNER_HISTORY_ENTRIES: usize = 20_000;
pub const MAX_LEFTOVER_ITEMS_PER_TARGET: usize = 100;
pub const MAX_LEFTOVER_CLEAN_ITEMS: usize = MAX_LEFTOVER_ITEMS_PER_TARGET * 3;
pub const MAX_DISPOSABLE_TREE_ENTRIES: usize = 10_000;
pub const MAX_DISPOSABLE_TREE_DEPTH: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoverOwner {
    pub display_name: String,
    pub publisher: String,
    pub install_location: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoverItem {
    pub id: String,
    pub path: String,
    pub size: u64,
    pub category: String,
    pub subcategory: String,
    pub last_modified: u64,
    pub recency_cutoff: u64,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoverCategoryResult {
    pub category: String,
    pub subcategory: String,
    pub items: Vec<KuduLeftoverItem>,
    pub total_size: u64,
    pub item_count: usize,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoversScanResult {
    pub results: Vec<KuduLeftoverCategoryResult>,
    pub total_items: usize,
    pub total_size: u64,
    #[serde(skip)]
    pub session_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoverCleanError {
    pub path: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KuduLeftoversCleanResult {
    pub total_cleaned: u64,
    pub files_deleted: usize,
    pub files_skipped: usize,
    pub errors: Vec<KuduLeftoverCleanError>,
    pub needs_elevation: bool,
}

impl KuduLeftoverCategoryResult {
    pub fn from_items(subcategory: impl Into<String>, items: Vec<KuduLeftoverItem>) -> Self {
        let total_size = items
            .iter()
            .fold(0u64, |total, item| total.saturating_add(item.size));
        Self {
            category: KUDU_LEFTOVERS_CATEGORY.to_owned(),
            subcategory: subcategory.into(),
            item_count: items.len(),
            total_size,
            items,
        }
    }
}

impl KuduLeftoversScanResult {
    pub fn from_results(results: Vec<KuduLeftoverCategoryResult>) -> Self {
        let total_items = results.iter().fold(0usize, |total, result| {
            total.saturating_add(result.item_count)
        });
        let total_size = results.iter().fold(0u64, |total, result| {
            total.saturating_add(result.total_size)
        });
        Self {
            results,
            total_items,
            total_size,
            session_id: String::new(),
        }
    }
}

pub trait KuduLeftoversScanner: Send + Sync {
    fn scan(&self) -> Result<KuduLeftoversScanResult, String>;
}

pub trait KuduLeftoversCleaner: Send + Sync {
    fn clean_selected_paths(
        &self,
        scan_id: &str,
        selected_paths: &[String],
    ) -> Result<KuduLeftoversCleanResult, String>;
}

pub fn validate_leftovers_clean_request(
    scan_id: &str,
    selected_paths: &[String],
) -> Result<Vec<String>, String> {
    if scan_id.is_empty() || scan_id.len() > 100 {
        return Err("Kudu 卸载残留扫描会话无效。".to_owned());
    }
    if selected_paths.is_empty() || selected_paths.len() > MAX_LEFTOVER_CLEAN_ITEMS {
        return Err("Kudu 卸载残留路径选择无效或超过 300 项安全上限。".to_owned());
    }
    let mut unique = HashSet::new();
    let mut paths = Vec::with_capacity(selected_paths.len());
    for path in selected_paths {
        if path.len() > 32 * 1024
            || !is_windows_absolute_path(path)
            || path.contains('*')
            || path.contains('?')
        {
            return Err("Kudu 卸载残留选择必须是完整的绝对路径。".to_owned());
        }
        let normalized = normalize_windows_path_exact(path)
            .trim_end_matches(['\\', '/'])
            .to_owned();
        let key = normalize_windows_path(path)
            .trim_end_matches(['\\', '/'])
            .to_owned();
        if !unique.insert(key) {
            return Err(
                "Kudu 卸载残留选择包含重复或仅大小写不同的路径；请重新扫描并逐项选择。".to_owned(),
            );
        }
        paths.push(normalized);
    }
    Ok(paths)
}

pub fn normalize_name(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

pub fn versionless_program_name(value: &str) -> String {
    let trimmed = value.trim_end();
    let Some(suffix_start) = trimmed.char_indices().rev().find_map(|(index, character)| {
        if character.is_ascii_digit() || character == '.' {
            None
        } else {
            Some(index + character.len_utf8())
        }
    }) else {
        return value.trim().to_owned();
    };
    let suffix = &trimmed[suffix_start..];
    if !suffix.chars().any(|character| character.is_ascii_digit())
        || !suffix
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
        || !trimmed[..suffix_start]
            .chars()
            .next_back()
            .is_some_and(char::is_whitespace)
    {
        return value.trim().to_owned();
    }
    trimmed[..suffix_start].trim_end().to_owned()
}

pub fn windows_basename(value: &str) -> String {
    let normalized = value.trim().replace('/', "\\");
    if normalized.len() == 3
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':'
        && normalized.as_bytes()[2] == b'\\'
        || normalized.len() == 2
            && normalized.as_bytes()[0].is_ascii_alphabetic()
            && normalized.as_bytes()[1] == b':'
    {
        return String::new();
    }
    normalized
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

pub fn normalize_windows_path(value: &str) -> String {
    normalize_windows_path_inner(value, true)
}

/// Lexically normalizes a Windows path while preserving component case for
/// exact user selections. Use `normalize_windows_path` for case-insensitive
/// Windows identity keys.
pub fn normalize_windows_path_exact(value: &str) -> String {
    normalize_windows_path_inner(value, false)
}

fn normalize_windows_path_inner(value: &str, lowercase: bool) -> String {
    let raw = value.trim().replace('/', "\\");
    if raw.is_empty() {
        return ".".to_owned();
    }
    if raw.len() == 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':' {
        let normalized = format!("{raw}.");
        return if lowercase {
            normalized.to_lowercase()
        } else {
            normalized
        };
    }

    let (prefix, remainder, absolute) = if raw.starts_with("\\\\") {
        ("\\\\".to_owned(), raw.trim_start_matches('\\'), true)
    } else if raw.len() >= 3 && raw.as_bytes()[1] == b':' && raw.as_bytes()[2] == b'\\' {
        (raw[..3].to_owned(), &raw[3..], true)
    } else if raw.len() >= 2 && raw.as_bytes()[1] == b':' {
        (
            raw[..2].to_owned(),
            if raw.len() == 2 { "." } else { &raw[2..] },
            false,
        )
    } else if raw.starts_with('\\') {
        ("\\".to_owned(), raw.trim_start_matches('\\'), true)
    } else {
        (String::new(), raw.as_str(), false)
    };

    let mut components = Vec::<&str>::new();
    for component in remainder.split('\\') {
        match component {
            "" | "." => {}
            ".." => {
                if components.last().is_some_and(|last| *last != "..") {
                    components.pop();
                } else if !absolute {
                    components.push("..");
                }
            }
            other => components.push(other),
        }
    }
    let joined = components.join("\\");
    let mut normalized = if prefix.is_empty() {
        if joined.is_empty() {
            ".".to_owned()
        } else {
            joined
        }
    } else if joined.is_empty() {
        prefix
    } else if prefix.ends_with('\\') {
        format!("{prefix}{joined}")
    } else if absolute {
        format!("{prefix}\\{joined}")
    } else {
        format!("{prefix}{joined}")
    };
    if raw.ends_with('\\') && !normalized.ends_with('\\') {
        normalized.push('\\');
    }
    if lowercase {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

pub fn is_windows_absolute_path(value: &str) -> bool {
    let normalized = value.trim().replace('/', "\\");
    normalized.starts_with("\\\\")
        || normalized.starts_with('\\')
        || (normalized.len() >= 3
            && normalized.as_bytes()[0].is_ascii_alphabetic()
            && normalized.as_bytes()[1] == b':'
            && normalized.as_bytes()[2] == b'\\')
}

pub fn owner_identity(owner: &KuduLeftoverOwner) -> String {
    let name = normalize_name(&versionless_program_name(&owner.display_name));
    let publisher = normalize_name(&owner.publisher);
    let location = normalize_windows_path(&owner.install_location)
        .trim_end_matches(['\\', '/'])
        .to_owned();
    serde_json::json!([name, publisher, location]).to_string()
}

pub fn unique_owners(owners: &[KuduLeftoverOwner]) -> Vec<KuduLeftoverOwner> {
    let mut positions = HashMap::<String, usize>::new();
    let mut unique = Vec::<KuduLeftoverOwner>::new();
    for owner in owners {
        let identity = owner_identity(owner);
        if let Some(position) = positions.get(&identity).copied() {
            unique[position] = owner.clone();
        } else {
            positions.insert(identity, unique.len());
            unique.push(owner.clone());
        }
    }
    unique
}

pub fn merge_owner_history(
    previous: &[KuduLeftoverOwner],
    current: &[KuduLeftoverOwner],
) -> Vec<KuduLeftoverOwner> {
    let mut merged = unique_owners(previous);
    let mut positions = merged
        .iter()
        .enumerate()
        .map(|(index, owner)| (owner_identity(owner), index))
        .collect::<HashMap<_, _>>();
    for owner in current {
        let identity = owner_identity(owner);
        if let Some(position) = positions.get(&identity).copied() {
            merged[position] = owner.clone();
        } else {
            positions.insert(identity, merged.len());
            merged.push(owner.clone());
        }
    }
    let keep_from = merged.len().saturating_sub(MAX_OWNER_HISTORY_ENTRIES);
    merged.drain(..keep_from);
    merged
}

pub fn build_match_tokens(programs: &[KuduLeftoverOwner]) -> HashSet<String> {
    let mut tokens = HashSet::new();
    for owner in programs {
        let install_directory = windows_basename(&owner.install_location);
        for name in [
            owner.display_name.as_str(),
            owner.publisher.as_str(),
            install_directory.as_str(),
        ] {
            add_program_name_tokens(&mut tokens, name);
        }
    }
    tokens
}

fn add_program_name_tokens(tokens: &mut HashSet<String>, name: &str) {
    if name.chars().count() >= 2 {
        tokens.insert(normalize_name(name));
    }
    if let Some(first) = name
        .split(|character: char| {
            character.is_whitespace() || matches!(character, '-' | '_' | '.' | '(' | ')')
        })
        .find(|part| !part.is_empty())
    {
        if first.chars().count() >= 3 {
            tokens.insert(normalize_name(first));
        }
    }
    let versionless = versionless_program_name(name);
    if versionless.chars().count() >= 3 {
        tokens.insert(normalize_name(&versionless));
    }
}

pub fn add_process_path_tokens(tokens: &mut HashSet<String>, process_path: &str) {
    let components = process_path.split(['\\', '/']).collect::<Vec<_>>();
    for directory in components.iter().take(components.len().saturating_sub(1)) {
        tokens.insert(normalize_name(directory));
    }
    let filename = components.last().copied().unwrap_or_default();
    let executable_name = filename
        .rfind('.')
        .map(|extension| &filename[..extension])
        .unwrap_or(filename);
    tokens.insert(normalize_name(executable_name));
}

pub fn matches_installed_program(folder_name: &str, tokens: &HashSet<String>) -> bool {
    let normalized = normalize_name(folder_name);
    tokens.contains(&normalized)
        || tokens.iter().any(|token| {
            token.chars().count() >= 4
                && normalized.chars().count() >= 4
                && (normalized.contains(token.as_str())
                    || token.as_str().contains(normalized.as_str()))
        })
}

pub fn is_safe_folder(folder_name: &str) -> bool {
    let lower = folder_name.to_lowercase();
    SAFE_FOLDER_NAMES.contains(&lower.as_str())
        || SAFE_PREFIXES.iter().any(|prefix| lower.starts_with(prefix))
        || lower.starts_with('.')
        || is_guid_folder(&lower)
}

fn is_guid_folder(value: &str) -> bool {
    value.starts_with('{')
        && value.ends_with('}')
        && value.len() > 2
        && value[1..value.len() - 1]
            .chars()
            .all(|character| character.is_ascii_hexdigit() || character == '-')
}

pub fn is_disposable_directory(name: &str) -> bool {
    ["cache", "caches", "code cache", "gpucache", "logs"]
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(candidate))
}

pub fn is_protected_save_file(path: &str) -> bool {
    let filename = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let extension = filename
        .rfind('.')
        .map(|dot| &filename[dot..])
        .unwrap_or_default();
    [".sl2", ".lsv", ".lsf", ".save", ".sav", ".dat", ".bak"]
        .iter()
        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
}

pub fn is_candidate_owner_folder(folder_name: &str, absent_owners: &[KuduLeftoverOwner]) -> bool {
    let folder = normalize_name(folder_name);
    if folder.is_empty() {
        return false;
    }
    let matching_owners = absent_owners
        .iter()
        .filter(|owner| {
            normalize_name(&versionless_program_name(&owner.display_name)) == folder
                || normalize_name(&windows_basename(&owner.install_location)) == folder
        })
        .count();
    matching_owners == 1
}

pub fn is_eligible_disposable_tree(
    total_size: Option<u64>,
    root_last_modified: u64,
    recency_cutoff: u64,
) -> bool {
    total_size
        .is_some_and(|size| size >= MIN_LEFTOVER_BYTES && root_last_modified <= recency_cutoff)
}

pub fn owner_is_absent_candidate(
    owner: &KuduLeftoverOwner,
    installed_tokens: &HashSet<String>,
    install_location_is_absent: bool,
) -> bool {
    is_windows_absolute_path(&owner.install_location)
        && install_location_is_absent
        && !matches_installed_program(&owner.display_name, installed_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(display_name: &str, publisher: &str, install_location: &str) -> KuduLeftoverOwner {
        KuduLeftoverOwner {
            display_name: display_name.to_owned(),
            publisher: publisher.to_owned(),
            install_location: install_location.to_owned(),
        }
    }

    #[test]
    fn owner_history_round_trips_camel_case_and_deduplicates_stably() {
        let old = owner("Example App 1.0", "Example Inc.", r"C:\Apps\Example\");
        let updated = owner("Example App 2.0", "Example Inc.", "c:/apps/example");
        let json = serde_json::to_value(&old).expect("serialize owner");
        assert_eq!(
            json,
            serde_json::json!({
                "displayName": "Example App 1.0",
                "publisher": "Example Inc.",
                "installLocation": r"C:\Apps\Example\"
            })
        );
        let parsed: KuduLeftoverOwner = serde_json::from_value(json).expect("parse owner");
        let merged = merge_owner_history(&[old], std::slice::from_ref(&updated));
        assert_eq!(merged, vec![updated]);
        assert_eq!(parsed.display_name, "Example App 1.0");
    }

    #[test]
    fn program_and_process_tokens_protect_current_install_paths() {
        let programs = [owner(
            "Discord PTB 1.2.3",
            "Discord Inc.",
            r"C:\Users\owner\AppData\Local\DiscordPTB",
        )];
        let mut tokens = build_match_tokens(&programs);
        add_process_path_tokens(&mut tokens, r"C:\Tools\UnknownSuite\agent.exe");
        assert!(matches_installed_program("DiscordPTB", &tokens));
        assert!(matches_installed_program("UnknownSuite", &tokens));
        assert!(!matches_installed_program("Unrelated", &tokens));
    }

    #[test]
    fn protected_folders_and_disposable_targets_match_upstream_rules() {
        for folder in ["Documents", "WindowsApps", ".cache", "{A1b2-03}"] {
            assert!(is_safe_folder(folder), "{folder}");
        }
        for folder in ["Example App", "Obsolete Vendor"] {
            assert!(!is_safe_folder(folder), "{folder}");
        }
        for name in ["Cache", "caches", "Code Cache", "GPUCache", "Logs"] {
            assert!(is_disposable_directory(name));
        }
        assert!(!is_disposable_directory("Saved Games"));
        assert!(is_protected_save_file(r"C:\old\profile.SAV"));
        assert!(!is_protected_save_file(r"C:\old\profile.bin"));
    }

    #[test]
    fn only_exactly_one_historical_owner_can_claim_a_folder() {
        let one = owner("Old Tool 1.0", "Vendor", r"C:\Old Tool");
        assert!(is_candidate_owner_folder(
            "Old Tool",
            std::slice::from_ref(&one)
        ));
        assert!(!is_candidate_owner_folder(
            "Old",
            &[
                owner("Old 1.0", "Vendor One", r"C:\Old One"),
                owner("Old", "Vendor Two", r"C:\Old Two")
            ]
        ));
        assert!(!is_candidate_owner_folder("old tool", &[]));
    }

    #[test]
    fn age_and_size_boundaries_require_a_stale_nontrivial_tree() {
        assert_eq!(LEFTOVER_RECENCY_DAYS, 30);
        assert_eq!(LEFTOVER_RECENCY_MILLISECONDS, 2_592_000_000);
        assert!(is_eligible_disposable_tree(Some(1_024), 1_000, 1_000));
        assert!(!is_eligible_disposable_tree(Some(1_024), 1_001, 1_000));
        assert!(!is_eligible_disposable_tree(Some(1_023), 1_000, 1_000));
        assert!(!is_eligible_disposable_tree(None, 1_000, 1_000));
    }

    #[test]
    fn path_normalization_and_absolute_checks_follow_windows_roots() {
        assert_eq!(
            normalize_windows_path(r"C:/Apps/./Old/../Tool/"),
            r"c:\apps\tool\"
        );
        assert_eq!(
            normalize_windows_path_exact(r"C:/Apps/./Old/../Tool/"),
            r"C:\Apps\Tool\"
        );
        assert_eq!(normalize_windows_path("C:"), "c:.");
        assert_eq!(windows_basename(r"C:\"), "");
        assert!(is_windows_absolute_path(r"C:\Apps\Tool"));
        assert!(is_windows_absolute_path(r"\\server\share\Tool"));
        assert!(!is_windows_absolute_path("relative\\Tool"));
    }

    #[test]
    fn leftover_clean_request_requires_explicit_bounded_absolute_paths() {
        assert_eq!(
            validate_leftovers_clean_request(
                "scan-1",
                &[r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned()],
            )
            .unwrap(),
            vec![r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned()]
        );
        assert!(validate_leftovers_clean_request(
            "scan-1",
            &[
                r"C:\Users\owner\AppData\Local\Old App\Cache".to_owned(),
                r"c:/users/owner/appdata/local/old app/cache/".to_owned(),
            ],
        )
        .is_err());
        assert!(validate_leftovers_clean_request("", &[r"C:\Cache".to_owned()]).is_err());
        assert!(validate_leftovers_clean_request("scan-1", &[]).is_err());
        assert!(
            validate_leftovers_clean_request("scan-1", &["relative\\Cache".to_owned()]).is_err()
        );
        assert!(
            validate_leftovers_clean_request("scan-1", &[r"C:\Users\*\Cache".to_owned()]).is_err()
        );
    }

    #[test]
    fn leftover_clean_request_cap_covers_all_three_scan_targets() {
        let paths = (0..MAX_LEFTOVER_CLEAN_ITEMS)
            .map(|index| format!(r"C:\Users\owner\AppData\Local\Old{index}\Cache"))
            .collect::<Vec<_>>();
        assert_eq!(
            validate_leftovers_clean_request("scan-1", &paths)
                .unwrap()
                .len(),
            MAX_LEFTOVER_CLEAN_ITEMS
        );

        let mut too_many = paths;
        too_many.push(r"C:\Users\owner\AppData\Local\Old300\Cache".to_owned());
        assert!(validate_leftovers_clean_request("scan-1", &too_many).is_err());
    }

    #[test]
    fn owner_history_is_capped_to_the_latest_twenty_thousand_entries() {
        let previous = (0..MAX_OWNER_HISTORY_ENTRIES)
            .map(|index| {
                owner(
                    &format!("Program {index}"),
                    "Vendor",
                    &format!(r"C:\Apps\{index}"),
                )
            })
            .collect::<Vec<_>>();
        let current = [owner("Newest", "Vendor", r"C:\Apps\Newest")];
        let merged = merge_owner_history(&previous, &current);
        assert_eq!(merged.len(), MAX_OWNER_HISTORY_ENTRIES);
        assert_eq!(merged.first().unwrap().display_name, "Program 1");
        assert_eq!(merged.last().unwrap().display_name, "Newest");
    }

    #[test]
    fn scan_result_serializes_upstream_camel_case_schema() {
        let item = KuduLeftoverItem {
            id: "scan-item-1".to_owned(),
            path: r"C:\Users\owner\AppData\Local\Old Tool\Cache".to_owned(),
            size: MIN_LEFTOVER_BYTES,
            category: KUDU_LEFTOVERS_CATEGORY.to_owned(),
            subcategory: "AppData Local".to_owned(),
            last_modified: 1_000,
            recency_cutoff: 2_000,
            selected: false,
        };
        let category = KuduLeftoverCategoryResult::from_items("AppData Local", vec![item]);
        let mut result = KuduLeftoversScanResult::from_results(vec![category]);
        result.session_id = "private-session-token".to_owned();
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({
                "results": [{
                    "category": "uninstallLeftovers",
                    "subcategory": "AppData Local",
                    "items": [{
                        "id": "scan-item-1",
                        "path": r"C:\Users\owner\AppData\Local\Old Tool\Cache",
                        "size": 1024,
                        "category": "uninstallLeftovers",
                        "subcategory": "AppData Local",
                        "lastModified": 1000,
                        "recencyCutoff": 2000,
                        "selected": false
                    }],
                    "totalSize": 1024,
                    "itemCount": 1
                }],
                "totalItems": 1,
                "totalSize": 1024
            })
        );
    }
}
