use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

const MAX_CANDIDATES: usize = 1_000;
const MAX_TRAVERSED_ENTRIES: usize = 200_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
const MAX_PLIST_BYTES: u64 = 1_000_000;
const MAX_PLIST_JSON_BYTES: usize = 8_000_000;

const ROOTS: [(&str, &str); 12] = [
    ("Caches", "Caches"),
    ("Logs", "Logs"),
    ("Application Support", "Application Support"),
    ("Containers", "Containers"),
    ("Preferences", "Preferences"),
    ("Preferences/ByHost", "Preferences by Host"),
    ("Saved Application State", "Saved Application State"),
    ("Application Scripts", "Application Scripts"),
    ("HTTPStorages", "HTTPStorages"),
    ("Cookies", "Cookies"),
    ("WebKit", "WebKit"),
    ("LaunchAgents", "Launch Agents"),
];

#[derive(Clone)]
pub struct OrphanCandidate {
    pub bundle_identifier: String,
    pub name: String,
    pub path: PathBuf,
    pub category: &'static str,
    pub size_bytes: u64,
    pub modified: Option<SystemTime>,
    library_root: PathBuf,
}

pub type ScanReport = (Vec<OrphanCandidate>, usize, usize, bool);

pub fn scan() -> Result<ScanReport, String> {
    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("macOS application leftovers are only available on macOS.".to_owned())
    }
}

pub fn move_to_trash(candidate: &OrphanCandidate) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        move_to_trash_macos(candidate)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = candidate;
        Err("macOS application leftovers are only available on macOS.".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<ScanReport, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let started = Instant::now();
    let library_root = home.join("Library").canonicalize().map_err(|error| {
        format!("Could not resolve the current user's Library directory: {error}")
    })?;
    let (installed, installed_teams, team_inventory_complete) =
        installed_application_identities(&home, started)?;
    let mut candidates = Vec::new();
    let mut total_candidates = 0;
    let mut skipped = 0;
    let mut truncated = false;
    let mut visited_paths = BTreeSet::new();
    let mut traversed_entries = 0;

    for (relative_root, category) in ROOTS {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Leftover scan exceeded 30 seconds. Try again later.".to_owned());
        }
        let root = library_root.join(relative_root);
        let Ok(root_metadata) = fs::symlink_metadata(&root) else {
            continue;
        };
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&root) else {
            skipped += 1;
            continue;
        };
        for entry in entries {
            if started.elapsed() >= MAX_SCAN_TIME {
                return Err("Leftover scan exceeded 30 seconds. Try again later.".to_owned());
            }
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let Some(bundle_identifier) = bundle_identifier_from_name(&name) else {
                continue;
            };
            if bundle_identifier.starts_with("com.apple.") || installed.contains(&bundle_identifier)
            {
                continue;
            }
            let path = entry.path();
            if !visited_paths.insert(path.clone()) {
                continue;
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                skipped += 1;
                continue;
            };
            if !eligible_top_level(&path, &metadata) {
                continue;
            }
            let Ok(canonical) = path.canonicalize() else {
                skipped += 1;
                continue;
            };
            if !canonical.starts_with(&library_root) || canonical == library_root {
                skipped += 1;
                continue;
            }
            let size_bytes =
                match tree_size(&canonical, started, &mut traversed_entries, &mut truncated) {
                    Ok(size) => size,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                };
            let Some(modified) = metadata.modified().ok() else {
                skipped += 1;
                continue;
            };
            total_candidates += 1;
            if candidates.len() < MAX_CANDIDATES {
                candidates.push(OrphanCandidate {
                    bundle_identifier,
                    name,
                    path: canonical,
                    category,
                    size_bytes,
                    modified: Some(modified),
                    library_root: library_root.clone(),
                });
            } else {
                truncated = true;
            }
        }
    }
    scan_group_containers(
        &library_root,
        &installed_teams,
        team_inventory_complete,
        started,
        &mut traversed_entries,
        &mut candidates,
        &mut total_candidates,
        &mut skipped,
        &mut truncated,
    )?;
    candidates.sort_by(|left, right| {
        right
            .size_bytes
            .cmp(&left.size_bytes)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok((candidates, total_candidates, skipped, truncated))
}

#[cfg(target_os = "macos")]
fn move_to_trash_macos(candidate: &OrphanCandidate) -> Result<String, String> {
    let path = &candidate.path;
    let canonical_library = candidate
        .library_root
        .canonicalize()
        .map_err(|error| format!("Could not resolve Library directory: {error}"))?;
    let canonical_path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve leftover path: {error}"))?;
    if canonical_path != *path
        || canonical_path == canonical_library
        || !canonical_path.starts_with(&canonical_library)
    {
        return Err("The leftover path changed or is outside the current user's Library.".into());
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect leftover: {error}"))?;
    if !eligible_top_level(path, &metadata)
        || candidate.modified.is_none()
        || metadata.modified().ok() != candidate.modified
    {
        return Err("The leftover changed after scanning. Scan again before removal.".into());
    }
    let started = Instant::now();
    let mut traversed_entries = 0;
    let mut truncated = false;
    let current_size = tree_size(path, started, &mut traversed_entries, &mut truncated)?;
    if truncated || current_size != candidate.size_bytes {
        return Err("The leftover contents changed after scanning. Scan again.".into());
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let (installed, installed_teams, team_inventory_complete) =
        installed_application_identities(&home, Instant::now())?;
    if candidate.category == "Group Containers" {
        if !team_inventory_complete
            || installed_teams.contains(
                candidate
                    .bundle_identifier
                    .split('.')
                    .next()
                    .unwrap_or_default(),
            )
            || !is_safe_group_container_path(path, &canonical_library)
            || path.file_name().and_then(|name| name.to_str())
                != Some(candidate.bundle_identifier.as_str())
            || !is_bundle_identifier(&candidate.bundle_identifier)
        {
            return Err(
                "The application inventory is incomplete, its developer team is installed, or the group container path changed.".into(),
            );
        }
    } else if installed.contains(&candidate.bundle_identifier) {
        return Err("The application is installed again. Scan leftovers again.".into());
    }
    trash::delete(path).map_err(|error| format!("Could not move leftover to Trash: {error}"))?;
    Ok(format!("Moved {} to Trash.", path.display()))
}

#[cfg(target_os = "macos")]
fn installed_application_identities(
    home: &Path,
    started: Instant,
) -> Result<(BTreeSet<String>, BTreeSet<String>, bool), String> {
    let roots = [
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices"),
    ];
    let mut identifiers = BTreeSet::new();
    let mut team_identifiers = BTreeSet::new();
    let mut team_inventory_complete = true;
    let mut visited_apps = 0;
    for root in roots {
        if !root.exists() {
            continue;
        }
        let entries = fs::read_dir(&root).map_err(|error| {
            format!(
                "Could not inspect installed apps in {}: {error}",
                root.display()
            )
        })?;
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("app") {
                continue;
            }
            visited_apps += 1;
            if visited_apps > MAX_TRAVERSED_ENTRIES || started.elapsed() >= MAX_SCAN_TIME {
                return Err("Installed-app inventory exceeded its safety limit.".to_owned());
            }
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                continue;
            }
            let identifier = application_bundle_identifier(&path).ok_or_else(|| {
                format!(
                    "Could not identify installed application {}; orphan scan was stopped.",
                    path.display()
                )
            })?;
            identifiers.insert(identifier);
            if let Some(team) = application_team_identifier(&path) {
                team_identifiers.insert(team);
            } else {
                team_inventory_complete = false;
            }
        }
    }
    if identifiers.is_empty() {
        return Err(
            "Could not identify installed applications; orphan detection was stopped.".into(),
        );
    }
    Ok((identifiers, team_identifiers, team_inventory_complete))
}

#[cfg(target_os = "macos")]
fn application_team_identifier(application: &Path) -> Option<String> {
    let output = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4"])
        .arg(application)
        .output()
        .ok()?;
    let detail = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    detail.lines().find_map(|line| {
        let team = line.strip_prefix("TeamIdentifier=")?.trim();
        (!team.is_empty() && team != "not set").then(|| team.to_owned())
    })
}

#[cfg(target_os = "macos")]
fn scan_group_containers(
    library_root: &Path,
    installed_teams: &BTreeSet<String>,
    team_inventory_complete: bool,
    started: Instant,
    traversed_entries: &mut usize,
    candidates: &mut Vec<OrphanCandidate>,
    total_candidates: &mut usize,
    skipped: &mut usize,
    truncated: &mut bool,
) -> Result<(), String> {
    let group_root = library_root.join("Group Containers");
    let Ok(metadata) = fs::symlink_metadata(&group_root) else {
        return Ok(());
    };
    if !team_inventory_complete {
        *skipped += 1;
        return Ok(());
    }
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        *skipped += 1;
        return Ok(());
    }
    let entries = fs::read_dir(&group_root)
        .map_err(|error| format!("Could not read Group Containers: {error}"))?;
    for entry in entries {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Leftover scan exceeded 30 seconds. Try again later.".to_owned());
        }
        let Ok(entry) = entry else {
            *skipped += 1;
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((team, _)) = name.split_once('.') else {
            continue;
        };
        if name.starts_with('.')
            || !is_bundle_identifier(&name)
            || team.len() != 10
            || !team.bytes().all(|byte| byte.is_ascii_alphanumeric())
            || installed_teams.contains(team)
        {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            *skipped += 1;
            continue;
        };
        if !metadata.is_dir() || metadata.file_type().is_symlink() || is_package(&path) {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            *skipped += 1;
            continue;
        };
        if !is_safe_group_container_path(&canonical, library_root) {
            *skipped += 1;
            continue;
        }
        let size_bytes = match tree_size(&canonical, started, traversed_entries, truncated) {
            Ok(size) => size,
            Err(_) => {
                *skipped += 1;
                continue;
            }
        };
        let Some(modified) = metadata.modified().ok() else {
            *skipped += 1;
            continue;
        };
        *total_candidates += 1;
        if candidates.len() < MAX_CANDIDATES {
            candidates.push(OrphanCandidate {
                bundle_identifier: name.clone(),
                name,
                path: canonical,
                category: "Group Containers",
                size_bytes,
                modified: Some(modified),
                library_root: library_root.to_path_buf(),
            });
        } else {
            *truncated = true;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn is_safe_group_container_path(path: &Path, library_root: &Path) -> bool {
    let group_root = library_root.join("Group Containers");
    let Ok(metadata) = fs::symlink_metadata(&group_root) else {
        return false;
    };
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return false;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(is_bundle_identifier)
        && path.parent() == Some(group_root.as_path())
        && path.starts_with(&group_root)
        && path != group_root
}

#[cfg(target_os = "macos")]
pub(super) fn application_bundle_identifier(application: &Path) -> Option<String> {
    let info = application.join("Contents/Info.plist");
    let metadata = fs::symlink_metadata(&info).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_PLIST_BYTES
    {
        return None;
    }
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&info)
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > MAX_PLIST_JSON_BYTES {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
    let identifier = value.get("CFBundleIdentifier")?.as_str()?.trim();
    is_bundle_identifier(identifier).then(|| identifier.to_owned())
}

#[cfg(target_os = "macos")]
fn bundle_identifier_from_name(name: &str) -> Option<String> {
    let mut candidate = name.to_owned();
    for suffix in [".savedState", ".lockfile", ".binarycookies", ".plist"] {
        if candidate.ends_with(suffix) {
            candidate.truncate(candidate.len() - suffix.len());
        }
    }
    if let Some((base, suffix)) = candidate.rsplit_once('.') {
        if suffix.len() >= 24
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        {
            candidate = base.to_owned();
        }
    }
    is_bundle_identifier(&candidate).then_some(candidate)
}

#[cfg(target_os = "macos")]
pub(super) fn is_bundle_identifier(value: &str) -> bool {
    let components = value.split('.').collect::<Vec<_>>();
    components.len() >= 2
        && components.iter().all(|component| {
            !component.is_empty()
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

#[cfg(target_os = "macos")]
pub(super) fn eligible_top_level(path: &Path, metadata: &fs::Metadata) -> bool {
    !metadata.file_type().is_symlink()
        && (metadata.is_file() || metadata.is_dir())
        && !is_package(path)
}

#[cfg(target_os = "macos")]
pub(super) fn is_package(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "app" | "appex" | "bundle" | "framework" | "plugin" | "xpc"
            )
        })
}

#[cfg(target_os = "macos")]
pub(super) fn tree_size(
    root: &Path,
    started: Instant,
    traversed_entries: &mut usize,
    truncated: &mut bool,
) -> Result<u64, String> {
    let mut total = 0_u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        if started.elapsed() >= MAX_SCAN_TIME {
            *truncated = true;
            return Err("Leftover size scan timed out.".into());
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Could not inspect {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_file() {
            total = total.saturating_add(metadata.len());
            continue;
        }
        if !metadata.is_dir() || (path != root && is_package(&path)) {
            continue;
        }
        let entries = fs::read_dir(&path)
            .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
        for entry in entries {
            *traversed_entries += 1;
            if *traversed_entries > MAX_TRAVERSED_ENTRIES {
                *truncated = true;
                return Err("Leftover scan exceeded its entry limit.".into());
            }
            let entry = entry.map_err(|error| error.to_string())?;
            let child = entry.path();
            let metadata = fs::symlink_metadata(&child)
                .map_err(|error| format!("Could not inspect {}: {error}", child.display()))?;
            if metadata.file_type().is_symlink() {
                continue;
            }
            if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            } else if metadata.is_dir() && !is_package(&child) {
                stack.push(child);
            }
        }
    }
    Ok(total)
}
