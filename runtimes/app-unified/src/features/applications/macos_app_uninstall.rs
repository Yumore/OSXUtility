use crate::macos_orphans;
use crate::uninstall_history::{self, UninstallItem, UninstallItemKind, UninstallRecord};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_APPLICATIONS: usize = 500;
const MAX_RESIDUALS_PER_APP: usize = 500;
const MAX_DIRECTORY_ITEMS: usize = 200_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
const MAX_PLIST_BYTES: u64 = 1_000_000;
const MAX_PLIST_JSON_BYTES: usize = 8_000_000;
const MAX_SIGNING_SCAN_TIME: Duration = Duration::from_secs(8);
const MAX_SIGNING_APPS: usize = 1_000;
const MAX_SIGNING_DIRECTORY_ITEMS: usize = 20_000;
const MAX_SIGNING_OUTPUT_BYTES: usize = 1_000_000;
const SIGNING_COMMAND_TIMEOUT: Duration = Duration::from_secs(1);
const SWIFT_REFERENCE_UNIX_OFFSET: f64 = 978_307_200.0;

const RESIDUAL_ROOTS: [(&str, &str, &str); 9] = [
    (
        "Caches",
        "Application cache",
        "Matched by bundle ID; cache files are usually recreatable.",
    ),
    (
        "Logs",
        "Application logs",
        "Matched by bundle ID; logs may help diagnose problems.",
    ),
    (
        "Application Support",
        "Application support data",
        "Matched by bundle ID; review for user-created data.",
    ),
    (
        "Containers",
        "App sandbox container",
        "Matched by bundle ID; may contain documents or other user data.",
    ),
    (
        "Preferences",
        "Application preferences",
        "Matched by bundle ID; contains application settings.",
    ),
    (
        "Application Scripts",
        "Application scripts",
        "Matched by bundle ID; review before removing.",
    ),
    (
        "HTTPStorages",
        "HTTP storage",
        "Matched by bundle ID; review before removing.",
    ),
    (
        "WebKit",
        "WebKit data",
        "Matched by bundle ID; review before removing.",
    ),
    (
        "LaunchAgents",
        "Launch agent",
        "Matched by bundle ID; check whether this background task is still needed.",
    ),
];

#[derive(Clone)]
pub(super) struct ManagedApplication {
    pub(super) bundle_identifier: String,
    pub(super) name: String,
    pub(super) version: String,
    pub(super) path: PathBuf,
    pub(super) size_bytes: u64,
    pub(super) modified: SystemTime,
    pub(super) residuals: Vec<Residual>,
    team_identifier: Option<String>,
    application_groups: BTreeSet<String>,
}

#[derive(Clone)]
pub(super) struct Residual {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) explanation: String,
    pub(super) size_bytes: u64,
    pub(super) modified: SystemTime,
    group_identifier: Option<String>,
    possible_group: bool,
}

pub(super) struct DiscoveryReport {
    pub(super) applications: Vec<ManagedApplication>,
    pub(super) skipped: usize,
}

pub(super) struct UninstallReport {
    pub(super) moved_items: usize,
    pub(super) failures: Vec<String>,
}

struct DiscoveredApplication {
    bundle_identifier: String,
    name: String,
    version: String,
    path: PathBuf,
    size_bytes: u64,
    modified: SystemTime,
    team_identifier: Option<String>,
    application_groups: BTreeSet<String>,
}

#[derive(Clone, Default)]
struct SigningIdentity {
    team_identifier: Option<String>,
    application_groups: BTreeSet<String>,
}

#[derive(Default)]
struct OwnershipIndex {
    group_owners: BTreeMap<String, BTreeSet<PathBuf>>,
    team_owners: BTreeMap<String, BTreeSet<PathBuf>>,
    identities_by_path: BTreeMap<PathBuf, SigningIdentity>,
    complete: bool,
    skipped: usize,
}

struct TrashTarget {
    path: PathBuf,
    owner_uid: u32,
    allow_admin: bool,
    expected_bundle_identifier: Option<String>,
}

pub(super) fn discover() -> Result<DiscoveryReport, String> {
    let home = home_directory()?;
    let library = home
        .join("Library")
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's Library: {error}"))?;
    let ownership = installed_signing_ownership(&home);
    let started = Instant::now();
    let mut traversed = 0;
    let mut skipped = ownership.skipped;
    let mut discovered = Vec::new();
    for root in [PathBuf::from("/Applications"), home.join("Applications")] {
        if !root.exists() {
            continue;
        }
        let root_metadata = fs::symlink_metadata(&root)
            .map_err(|error| format!("Could not inspect {}: {error}", root.display()))?;
        if !root_metadata.is_dir() || root_metadata.file_type().is_symlink() {
            skipped += 1;
            continue;
        }
        let entries = fs::read_dir(&root)
            .map_err(|error| format!("Could not read {}: {error}", root.display()))?;
        for entry in entries {
            if started.elapsed() >= MAX_SCAN_TIME {
                return Err("Application discovery exceeded its 30 second safety limit.".to_owned());
            }
            traversed += 1;
            if traversed > MAX_DIRECTORY_ITEMS || discovered.len() >= MAX_APPLICATIONS {
                skipped += 1;
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("app") {
                continue;
            }
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            let canonical = match path.canonicalize() {
                Ok(path) if path.parent() == root.canonicalize().ok().as_deref() => path,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            if canonical.to_str().is_none() {
                skipped += 1;
                continue;
            }
            let info = match read_application_info(&canonical) {
                Ok(info) => info,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let Some(bundle_identifier) = info
                .get("CFBundleIdentifier")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| macos_orphans::is_bundle_identifier(value))
                .map(str::to_owned)
            else {
                skipped += 1;
                continue;
            };
            if bundle_identifier.starts_with("com.apple.") {
                continue;
            }
            let name = info
                .get("CFBundleDisplayName")
                .and_then(Value::as_str)
                .or_else(|| info.get("CFBundleName").and_then(Value::as_str))
                .map(str::trim)
                .filter(|value| !value.is_empty() && value.len() <= 512)
                .unwrap_or_else(|| {
                    canonical
                        .file_stem()
                        .and_then(|value| value.to_str())
                        .unwrap_or("Unknown application")
                })
                .to_owned();
            let version = info
                .get("CFBundleShortVersionString")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty() && value.len() <= 256)
                .unwrap_or("—")
                .to_owned();
            let mut truncated = false;
            let size_bytes =
                match macos_orphans::tree_size(&canonical, started, &mut traversed, &mut truncated)
                {
                    Ok(size) if !truncated => size,
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                    Ok(_) => {
                        skipped += 1;
                        continue;
                    }
                };
            let modified = match metadata.modified() {
                Ok(modified) => modified,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let identity = ownership
                .identities_by_path
                .get(&canonical)
                .cloned()
                .unwrap_or_default();
            discovered.push(DiscoveredApplication {
                bundle_identifier,
                name,
                version,
                path: canonical,
                size_bytes,
                modified,
                team_identifier: identity.team_identifier,
                application_groups: identity.application_groups,
            });
        }
    }

    let mut name_counts = std::collections::BTreeMap::new();
    let mut identifier_counts = std::collections::BTreeMap::new();
    for app in &discovered {
        *name_counts.entry(app.name.to_lowercase()).or_insert(0usize) += 1;
        *identifier_counts
            .entry(app.bundle_identifier.clone())
            .or_insert(0usize) += 1;
    }
    let mut applications = Vec::new();
    for app in discovered {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Application discovery exceeded its 30 second safety limit.".to_owned());
        }
        let mut residuals = if identifier_counts[&app.bundle_identifier] == 1 {
            discover_residuals(
                &app,
                &library,
                name_counts[&app.name.to_lowercase()],
                &ownership,
                started,
                &mut traversed,
                &mut skipped,
            )?
        } else {
            skipped += 1;
            Vec::new()
        };
        residuals.sort_by(|left, right| {
            right
                .size_bytes
                .cmp(&left.size_bytes)
                .then_with(|| left.path.cmp(&right.path))
        });
        applications.push(ManagedApplication {
            bundle_identifier: app.bundle_identifier,
            name: app.name,
            version: app.version,
            path: app.path,
            size_bytes: app.size_bytes,
            modified: app.modified,
            residuals,
            team_identifier: app.team_identifier,
            application_groups: app.application_groups,
        });
    }
    applications.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    Ok(DiscoveryReport {
        applications,
        skipped,
    })
}

pub(super) fn uninstall(
    application: &ManagedApplication,
    selected_residual_paths: &BTreeSet<PathBuf>,
) -> Result<UninstallReport, String> {
    let home = home_directory()?;
    let library = home
        .join("Library")
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's Library: {error}"))?;
    let validation_started = Instant::now();
    let mut validation_entries = 0;
    let validated_app = validate_application(
        application,
        &home,
        validation_started,
        &mut validation_entries,
    )?;
    let selected = application
        .residuals
        .iter()
        .filter(|residual| selected_residual_paths.contains(&residual.path))
        .cloned()
        .collect::<Vec<_>>();
    if selected.len() != selected_residual_paths.len() {
        return Err(
            "The selected leftover list changed. Scan the application inventory again.".to_owned(),
        );
    }
    for residual in &selected {
        validate_residual(
            residual,
            &library,
            validation_started,
            &mut validation_entries,
        )?;
    }
    let group_residuals_selected = selected
        .iter()
        .any(|residual| residual.group_identifier.is_some());
    if group_residuals_selected {
        let ownership = installed_signing_ownership(&home);
        if !ownership.complete {
            return Err("Installed app signing information is incomplete; App Group data was left untouched.".to_owned());
        }
        for residual in selected
            .iter()
            .filter(|item| item.group_identifier.is_some())
        {
            if !is_group_residual_safe(
                residual,
                &application.path,
                application.team_identifier.as_deref(),
                &application.application_groups,
                &ownership,
                true,
            ) {
                return Err(format!(
                    "App Group ownership changed for {}; scan again before uninstalling.",
                    residual.path.display()
                ));
            }
        }
    }

    let record_id = make_uuid()?;
    let mut record = UninstallRecord {
        id: record_id.clone(),
        bundle_identifier: application.bundle_identifier.clone(),
        application_name: application.name.clone(),
        application_version: application.version.clone(),
        uninstalled_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| format!("System time is unavailable: {error}"))?
            .as_secs_f64()
            - SWIFT_REFERENCE_UNIX_OFFSET,
        items: Vec::new(),
    };
    let app_requires_admin = Path::new("/Applications")
        .canonicalize()
        .is_ok_and(|root| validated_app.parent() == Some(root.as_path()));
    let app_trash_target = plan_trash_target(
        &validated_app,
        &home,
        app_requires_admin,
        Some(&application.bundle_identifier),
    )?;
    record.items.push(UninstallItem {
        original_path: validated_app.to_string_lossy().into_owned(),
        trashed_path: Some(app_trash_target.path.to_string_lossy().into_owned()),
        kind: UninstallItemKind::Application,
        display_name: application.name.clone(),
    });
    uninstall_history::upsert_record(record.clone()).map_err(|error| {
        format!("Could not safely save restore history; app was not moved: {error}")
    })?;
    if let Err(error) = move_to_trash(&validated_app, &app_trash_target) {
        return match uninstall_history::remove_record(&record_id) {
            Ok(()) => Err(format!("Could not move the application to Trash: {error}")),
            Err(history_error) => Err(format!(
                "Could not move the application to Trash: {error}. Temporary history cleanup also failed: {history_error}"
            )),
        };
    }

    let mut report = UninstallReport {
        moved_items: 1,
        failures: Vec::new(),
    };
    let ownership_after = if group_residuals_selected {
        Some(installed_signing_ownership(&home))
    } else {
        None
    };
    for residual in selected {
        if let Err(error) = validate_residual(
            &residual,
            &library,
            validation_started,
            &mut validation_entries,
        ) {
            report
                .failures
                .push(format!("{}: {error}", residual.path.display()));
            continue;
        }
        if residual.group_identifier.is_some()
            && !ownership_after.as_ref().is_some_and(|ownership| {
                is_group_residual_safe(
                    &residual,
                    &application.path,
                    application.team_identifier.as_deref(),
                    &application.application_groups,
                    ownership,
                    false,
                )
            })
        {
            report.failures.push(format!(
                "{}: installed app signing ownership could not be revalidated; the App Group data was left in place.",
                residual.path.display()
            ));
            continue;
        }
        let trash_target = match plan_trash_target(&residual.path, &home, false, None) {
            Ok(target) => target,
            Err(error) => {
                report
                    .failures
                    .push(format!("{}: {error}", residual.path.display()));
                continue;
            }
        };
        let item = UninstallItem {
            original_path: residual.path.to_string_lossy().into_owned(),
            trashed_path: Some(trash_target.path.to_string_lossy().into_owned()),
            kind: UninstallItemKind::Leftover,
            display_name: residual.name.clone(),
        };
        record.items.push(item);
        if let Err(error) = uninstall_history::upsert_record(record.clone()) {
            record.items.pop();
            report.failures.push(format!(
                "{}: restore history could not be saved, so this item was left in place: {error}",
                residual.path.display()
            ));
            continue;
        }
        match move_to_trash(&residual.path, &trash_target) {
            Ok(()) => report.moved_items += 1,
            Err(error) => {
                record.items.pop();
                if let Err(history_error) = uninstall_history::upsert_record(record.clone()) {
                    report.failures.push(format!(
                        "{}: move failed ({error}) and stale history could not be removed ({history_error}).",
                        residual.path.display()
                    ));
                } else {
                    report
                        .failures
                        .push(format!("{}: {error}", residual.path.display()));
                }
            }
        }
    }
    Ok(report)
}

fn discover_residuals(
    app: &DiscoveredApplication,
    library: &Path,
    name_count: usize,
    ownership: &OwnershipIndex,
    started: Instant,
    traversed: &mut usize,
    skipped: &mut usize,
) -> Result<Vec<Residual>, String> {
    if !valid_path_component(&app.name) {
        return Ok(Vec::new());
    }
    let mut paths = RESIDUAL_ROOTS
        .iter()
        .map(|(root, name, explanation)| {
            (
                library.join(root).join(&app.bundle_identifier),
                *name,
                *explanation,
            )
        })
        .collect::<Vec<_>>();
    paths.push((
        library
            .join("Saved Application State")
            .join(format!("{}.savedState", app.bundle_identifier)),
        "Saved application state",
        "Matched by bundle ID; stores the previous window state.",
    ));
    paths.push((
        library
            .join("Cookies")
            .join(format!("{}.binarycookies", app.bundle_identifier)),
        "Application cookies",
        "Matched by bundle ID; review before removing.",
    ));
    paths.push((
        library
            .join("Preferences/ByHost")
            .join(format!("{}.*.plist", app.bundle_identifier)),
        "Application preferences (by host)",
        "Matched by bundle ID; review before removing.",
    ));
    paths.push((
        library
            .join("Preferences")
            .join(format!("{}.plist", app.bundle_identifier)),
        "Application preferences",
        "Matched by bundle ID; contains application settings.",
    ));
    if name_count == 1 {
        paths.push((
            library.join("Application Support").join(&app.name),
            "Application support data (app name)",
            "Matched by the exact app name; review before removing.",
        ));
        paths.push((
            library.join("Logs").join(&app.name),
            "Application logs (app name)",
            "Matched by the exact app name; review before removing.",
        ));
    }
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    for (path, name, explanation) in paths {
        if path
            .file_name()
            .is_some_and(|value| value.to_string_lossy().contains('*'))
        {
            let parent = path.parent().expect("glob path has parent");
            let prefix = format!("{}.", app.bundle_identifier);
            let Ok(entries) = fs::read_dir(parent) else {
                continue;
            };
            for entry in entries {
                if started.elapsed() >= MAX_SCAN_TIME {
                    return Err(
                        "Application leftover discovery exceeded its 30 second safety limit."
                            .to_owned(),
                    );
                }
                *traversed += 1;
                if *traversed > MAX_DIRECTORY_ITEMS {
                    return Err(
                        "Application leftover discovery exceeded its entry limit.".to_owned()
                    );
                }
                let Ok(entry) = entry else {
                    *skipped += 1;
                    continue;
                };
                let filename = entry.file_name();
                let Some(filename) = filename.to_str() else {
                    continue;
                };
                if filename.starts_with(&prefix) && filename.ends_with(".plist") {
                    add_residual(
                        entry.path(),
                        name,
                        explanation,
                        library,
                        started,
                        traversed,
                        skipped,
                        &mut seen,
                        &mut candidates,
                    )?;
                }
            }
        } else {
            add_residual(
                path,
                name,
                explanation,
                library,
                started,
                traversed,
                skipped,
                &mut seen,
                &mut candidates,
            )?;
        }
        if candidates.len() >= MAX_RESIDUALS_PER_APP {
            break;
        }
    }
    if candidates.len() < MAX_RESIDUALS_PER_APP && ownership.complete {
        discover_group_residuals(
            app,
            library,
            ownership,
            started,
            traversed,
            skipped,
            &mut seen,
            &mut candidates,
        )?;
    }
    Ok(candidates)
}

#[allow(clippy::too_many_arguments)]
fn discover_group_residuals(
    app: &DiscoveredApplication,
    library: &Path,
    ownership: &OwnershipIndex,
    started: Instant,
    traversed: &mut usize,
    skipped: &mut usize,
    seen: &mut HashSet<PathBuf>,
    candidates: &mut Vec<Residual>,
) -> Result<(), String> {
    let group_root = library.join("Group Containers");
    match fs::symlink_metadata(&group_root) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            *skipped += 1;
            return Ok(());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            *skipped += 1;
            return Ok(());
        }
    };
    let canonical_root = match group_root.canonicalize() {
        Ok(path) if path.parent() == Some(library) => path,
        _ => {
            *skipped += 1;
            return Ok(());
        }
    };
    let entries = match fs::read_dir(&canonical_root) {
        Ok(entries) => entries,
        Err(_) => {
            *skipped += 1;
            return Ok(());
        }
    };
    let mut groups = BTreeMap::new();
    for group in &app.application_groups {
        if ownership
            .group_owners
            .get(group)
            .is_some_and(|owners| owners.len() == 1 && owners.contains(&app.path))
        {
            groups.insert(group.clone(), false);
        }
    }
    if let Some(team) = &app.team_identifier {
        let team_is_unique = ownership
            .team_owners
            .get(team)
            .is_some_and(|owners| owners.len() == 1 && owners.contains(&app.path));
        if team_is_unique
            && team.len() == 10
            && team.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            for entry in entries {
                if started.elapsed() >= MAX_SCAN_TIME {
                    return Err(
                        "App Group discovery exceeded its 30 second safety limit.".to_owned()
                    );
                }
                *traversed += 1;
                if *traversed > MAX_DIRECTORY_ITEMS {
                    return Err("App Group discovery exceeded its entry limit.".to_owned());
                }
                let Ok(entry) = entry else {
                    *skipped += 1;
                    continue;
                };
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                if name.starts_with('.')
                    || !name.starts_with(&format!("{team}."))
                    || !macos_orphans::is_bundle_identifier(name)
                    || ownership.group_owners.contains_key(name)
                {
                    continue;
                }
                groups.insert(name.to_owned(), true);
            }
        }
    }
    for (group, possible) in groups {
        if candidates.len() >= MAX_RESIDUALS_PER_APP {
            *skipped += 1;
            break;
        }
        let (name, explanation) = if possible {
            (
                "Possible App Group data",
                "Matched by the developer Team ID only; verify that this app owns the data.",
            )
        } else {
            (
                "App Group data",
                "Matched by the app's signed App Group entitlement; review for shared or user data.",
            )
        };
        let path = canonical_root.join(&group);
        let previous = candidates.len();
        add_residual(
            path,
            name,
            explanation,
            library,
            started,
            traversed,
            skipped,
            seen,
            candidates,
        )?;
        if candidates.len() > previous {
            if let Some(candidate) = candidates.last_mut() {
                candidate.group_identifier = Some(group);
                candidate.possible_group = possible;
            }
        }
    }
    Ok(())
}

fn is_group_residual_safe(
    residual: &Residual,
    application_path: &Path,
    team_identifier: Option<&str>,
    application_groups: &BTreeSet<String>,
    ownership: &OwnershipIndex,
    require_target_ownership: bool,
) -> bool {
    if !ownership.complete {
        return false;
    }
    let Some(group_identifier) = &residual.group_identifier else {
        return false;
    };
    let group_owners = ownership.group_owners.get(group_identifier);
    if residual.possible_group {
        let Some((team, _)) = group_identifier.split_once('.') else {
            return false;
        };
        if team_identifier != Some(team)
            || team.len() != 10
            || !team.bytes().all(|byte| byte.is_ascii_alphanumeric())
            || application_groups.contains(group_identifier)
        {
            return false;
        }
        let team_owners = ownership.team_owners.get(team);
        if require_target_ownership {
            team_owners.is_some_and(|owners| owners.len() == 1 && owners.contains(application_path))
                && group_owners.is_none_or(BTreeSet::is_empty)
        } else {
            team_owners.is_none_or(BTreeSet::is_empty)
                && group_owners.is_none_or(BTreeSet::is_empty)
        }
    } else {
        if !application_groups.contains(group_identifier) {
            return false;
        }
        if require_target_ownership {
            group_owners
                .is_some_and(|owners| owners.len() == 1 && owners.contains(application_path))
        } else {
            group_owners.is_none_or(BTreeSet::is_empty)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn add_residual(
    path: PathBuf,
    name: &str,
    explanation: &str,
    library: &Path,
    started: Instant,
    traversed: &mut usize,
    skipped: &mut usize,
    seen: &mut HashSet<PathBuf>,
    candidates: &mut Vec<Residual>,
) -> Result<(), String> {
    if !seen.insert(path.clone()) {
        return Ok(());
    }
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) if macos_orphans::eligible_top_level(&path, &metadata) => metadata,
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {
            *skipped += 1;
            return Ok(());
        }
    };
    let canonical = match path.canonicalize() {
        Ok(path) if path != library && path.starts_with(library) => path,
        _ => {
            *skipped += 1;
            return Ok(());
        }
    };
    if canonical.to_str().is_none() {
        *skipped += 1;
        return Ok(());
    }
    let mut truncated = false;
    let size_bytes = match macos_orphans::tree_size(&canonical, started, traversed, &mut truncated)
    {
        Ok(size) if !truncated => size,
        _ => {
            *skipped += 1;
            return Ok(());
        }
    };
    let modified = match metadata.modified() {
        Ok(modified) => modified,
        Err(_) => {
            *skipped += 1;
            return Ok(());
        }
    };
    candidates.push(Residual {
        name: name.to_owned(),
        path: canonical,
        explanation: explanation.to_owned(),
        size_bytes,
        modified,
        group_identifier: None,
        possible_group: false,
    });
    Ok(())
}

fn validate_application(
    application: &ManagedApplication,
    home: &Path,
    started: Instant,
    traversed: &mut usize,
) -> Result<PathBuf, String> {
    if !macos_orphans::is_bundle_identifier(&application.bundle_identifier)
        || application.bundle_identifier.starts_with("com.apple.")
        || application
            .path
            .extension()
            .and_then(|value| value.to_str())
            != Some("app")
    {
        return Err("System or invalid applications cannot be uninstalled here.".to_owned());
    }
    let roots = [PathBuf::from("/Applications"), home.join("Applications")];
    let parent = application
        .path
        .parent()
        .ok_or_else(|| "The application path has no parent.".to_owned())?
        .canonicalize()
        .map_err(|_| "The application folder is unavailable.".to_owned())?;
    if !roots.iter().any(|root| {
        root.canonicalize()
            .is_ok_and(|canonical_root| canonical_root == parent)
    }) {
        return Err("Only applications directly inside /Applications or the user's Applications folder can be removed.".to_owned());
    }
    let metadata = fs::symlink_metadata(&application.path)
        .map_err(|_| "The application is no longer installed.".to_owned())?;
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || metadata.modified().ok() != Some(application.modified)
    {
        return Err(
            "The application changed after review. Scan again before uninstalling.".to_owned(),
        );
    }
    let canonical = parent.join(
        application
            .path
            .file_name()
            .ok_or_else(|| "The application path has no name.".to_owned())?,
    );
    if canonical != application.path
        || macos_orphans::application_bundle_identifier(&canonical).as_deref()
            != Some(application.bundle_identifier.as_str())
    {
        return Err("The application identity changed after review.".to_owned());
    }
    let mut truncated = false;
    let size = macos_orphans::tree_size(&canonical, started, traversed, &mut truncated)
        .map_err(|error| format!("Could not revalidate application contents: {error}"))?;
    if truncated || size != application.size_bytes {
        return Err(
            "The application contents changed after review. Scan again before uninstalling."
                .to_owned(),
        );
    }
    Ok(canonical)
}

fn validate_residual(
    residual: &Residual,
    library: &Path,
    started: Instant,
    traversed: &mut usize,
) -> Result<(), String> {
    let canonical_library = library
        .canonicalize()
        .map_err(|_| "The current user's Library is unavailable.".to_owned())?;
    let canonical_path = residual
        .path
        .canonicalize()
        .map_err(|_| "The selected leftover is no longer available.".to_owned())?;
    if canonical_path != residual.path
        || canonical_path == canonical_library
        || !canonical_path.starts_with(&canonical_library)
    {
        return Err("The selected leftover moved outside the current user's Library.".to_owned());
    }
    if let Some(group_identifier) = &residual.group_identifier {
        let group_root = canonical_library.join("Group Containers");
        if !macos_orphans::is_bundle_identifier(group_identifier)
            || canonical_path.parent() != Some(group_root.as_path())
            || canonical_path.file_name().and_then(|name| name.to_str())
                != Some(group_identifier.as_str())
        {
            return Err(
                "The selected App Group path no longer matches its reviewed identifier.".to_owned(),
            );
        }
    }
    let metadata = fs::symlink_metadata(&residual.path)
        .map_err(|_| "The selected leftover is no longer available.".to_owned())?;
    if !macos_orphans::eligible_top_level(&residual.path, &metadata)
        || metadata.modified().ok() != Some(residual.modified)
    {
        return Err("The selected leftover changed after review.".to_owned());
    }
    let mut truncated = false;
    let size = macos_orphans::tree_size(&canonical_path, started, traversed, &mut truncated)
        .map_err(|error| format!("Could not revalidate leftover contents: {error}"))?;
    if truncated || size != residual.size_bytes {
        return Err("The selected leftover contents changed after review.".to_owned());
    }
    Ok(())
}

fn plan_trash_target(
    source: &Path,
    home: &Path,
    allow_admin: bool,
    expected_bundle_identifier: Option<&str>,
) -> Result<TrashTarget, String> {
    let trash_directory = home.join(".Trash");
    match fs::symlink_metadata(&trash_directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => return Err("The user's Trash folder is not a regular directory.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&trash_directory)
                .map_err(|error| format!("Could not prepare the user's Trash: {error}"))?;
            fs::set_permissions(&trash_directory, fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("Could not secure the user's Trash: {error}"))?;
        }
        Err(error) => return Err(format!("Could not inspect the user's Trash: {error}")),
    }
    let owner_uid = current_uid()?;
    let metadata = fs::metadata(&trash_directory)
        .map_err(|error| format!("Could not inspect the user's Trash: {error}"))?;
    if metadata.uid() != owner_uid {
        return Err("The user's Trash folder is owned by another account.".to_owned());
    }
    let canonical_trash = trash_directory
        .canonicalize()
        .map_err(|error| format!("Could not resolve the user's Trash: {error}"))?;
    if canonical_trash != trash_directory {
        return Err("The user's Trash resolved to an unexpected directory.".to_owned());
    }
    if metadata.permissions().mode() & 0o022 != 0 {
        return Err("The user's Trash is writable by another account.".to_owned());
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random)
        .map_err(|error| format!("Could not create a unique Trash name: {error}"))?;
    let token = format_uuid(random);
    let filename = source
        .file_name()
        .ok_or_else(|| "The selected item has no file name.".to_owned())?;
    let destination = trash_directory.join(format!("{token}-{}", filename.to_string_lossy()));
    if fs::symlink_metadata(&destination).is_ok() {
        return Err("The unique Trash destination already exists. Scan again.".to_owned());
    }
    Ok(TrashTarget {
        path: destination,
        owner_uid,
        allow_admin,
        expected_bundle_identifier: expected_bundle_identifier.map(str::to_owned),
    })
}

fn move_to_trash(source: &Path, target: &TrashTarget) -> Result<(), String> {
    let source_metadata = fs::symlink_metadata(source)
        .map_err(|error| format!("The selected item is no longer available: {error}"))?;
    if source_metadata.file_type().is_symlink()
        || !(source_metadata.is_file() || source_metadata.is_dir())
    {
        return Err("The selected item is no longer a regular file or directory.".to_owned());
    }
    let trash_directory = target
        .path
        .parent()
        .ok_or_else(|| "The planned Trash path has no parent.".to_owned())?;
    let trash_metadata = fs::symlink_metadata(trash_directory)
        .map_err(|error| format!("The user's Trash is unavailable: {error}"))?;
    if trash_metadata.file_type().is_symlink()
        || !trash_metadata.is_dir()
        || trash_metadata.uid() != target.owner_uid
        || trash_metadata.permissions().mode() & 0o022 != 0
    {
        return Err("The user's Trash changed after review.".to_owned());
    }
    let output = Command::new("/bin/mv")
        .args(["-n", "--"])
        .arg(source)
        .arg(&target.path)
        .output()
        .map_err(|error| format!("Could not start moving the item to Trash: {error}"))?;
    let source_exists = fs::symlink_metadata(source).is_ok();
    let target_exists = fs::symlink_metadata(&target.path).is_ok();
    if source_exists && target_exists {
        return Err(
            "The Trash destination appeared during the operation; nothing was overwritten."
                .to_owned(),
        );
    }
    if !source_exists && target_exists {
        return Ok(());
    }
    if !output.status.success() || source_exists {
        if !target.allow_admin {
            return Err(format!(
                "Could not move the item to the user's Trash: {}",
                truncate(&String::from_utf8_lossy(&output.stderr), 1_000)
            ));
        }
        let expected_bundle_identifier = target
            .expected_bundle_identifier
            .as_deref()
            .ok_or_else(|| "Administrator access is not allowed for this item.".to_owned())?;
        let source_text = source.to_string_lossy();
        let source_info = source.join("Contents/Info.plist");
        let script = format!(
            "do shell script \"{}\" with administrator privileges",
            applescript_escape(&format!(
                "test -d {source} && test ! -L {source} && test \"$(/usr/bin/dirname {source})\" = '/Applications' && test \"$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - {info})\" = {bundle_id} && test -d {trash} && test ! -L {trash} && test \"$(/usr/bin/stat -f %u {trash})\" = '{uid}' && mode=$(/usr/bin/stat -f %Lp {trash}) && test $((0$mode & 022)) -eq 0 && test ! -e {destination} && test ! -L {destination} && /bin/mv -n -- {source} {destination} && test ! -e {source} && /usr/sbin/chown -R -P {uid} {destination}",
                source = shell_quote(&source_text),
                info = shell_quote(&source_info.to_string_lossy()),
                bundle_id = shell_quote(expected_bundle_identifier),
                trash = shell_quote(&trash_directory.to_string_lossy()),
                uid = target.owner_uid,
                destination = shell_quote(&target.path.to_string_lossy()),
            ))
        );
        let elevated = Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .map_err(|error| format!("Could not request administrator authorization: {error}"))?;
        let source_exists = fs::symlink_metadata(source).is_ok();
        let target_exists = fs::symlink_metadata(&target.path).is_ok();
        if !source_exists && target_exists {
            return Ok(());
        }
        if !elevated.status.success() || source_exists || !target_exists {
            return Err(format!(
                "Administrator authorization was denied or the move failed: {}",
                truncate(&String::from_utf8_lossy(&elevated.stderr), 1_000)
            ));
        }
    }
    if fs::symlink_metadata(source).is_ok() || fs::symlink_metadata(&target.path).is_err() {
        return Err("The move to Trash did not complete.".to_owned());
    }
    Ok(())
}

fn read_application_info(application: &Path) -> Result<Value, String> {
    let info = application.join("Contents/Info.plist");
    let metadata = fs::symlink_metadata(&info)
        .map_err(|error| format!("Could not inspect application Info.plist: {error}"))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_PLIST_BYTES
    {
        return Err("Application Info.plist is not a bounded regular file.".to_owned());
    }
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&info)
        .output()
        .map_err(|error| format!("Could not read application Info.plist: {error}"))?;
    if !output.status.success() || output.stdout.len() > MAX_PLIST_JSON_BYTES {
        return Err("Application Info.plist could not be converted to bounded JSON.".to_owned());
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Application Info.plist JSON is invalid: {error}"))
}

fn installed_signing_ownership(home: &Path) -> OwnershipIndex {
    let mut index = OwnershipIndex {
        complete: true,
        ..OwnershipIndex::default()
    };
    let roots = [
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices"),
    ];
    let started = Instant::now();
    let mut visited = 0usize;
    let mut applications = Vec::new();
    'roots: for root in roots {
        let metadata = match fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                index.complete = false;
                index.skipped += 1;
                continue;
            }
        };
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            index.complete = false;
            index.skipped += 1;
            continue;
        }
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(_) => {
                index.complete = false;
                index.skipped += 1;
                continue;
            }
        };
        for entry in entries {
            if started.elapsed() >= MAX_SIGNING_SCAN_TIME
                || visited >= MAX_SIGNING_DIRECTORY_ITEMS
                || applications.len() >= MAX_SIGNING_APPS
            {
                index.complete = false;
                index.skipped += 1;
                break 'roots;
            }
            visited += 1;
            let Ok(entry) = entry else {
                index.complete = false;
                index.skipped += 1;
                continue;
            };
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("app") {
                continue;
            }
            match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
                _ => {
                    index.complete = false;
                    index.skipped += 1;
                    continue;
                }
            }
            match path.canonicalize() {
                Ok(canonical) => applications.push(canonical),
                Err(_) => {
                    index.complete = false;
                    index.skipped += 1;
                }
            }
        }
    }

    for application in applications {
        if started.elapsed() >= MAX_SIGNING_SCAN_TIME {
            index.complete = false;
            index.skipped += 1;
            break;
        }
        let identity = match read_signing_identity(&application, started, &mut visited) {
            Ok(identity) => identity,
            Err(_) => {
                index.complete = false;
                index.skipped += 1;
                if started.elapsed() >= MAX_SIGNING_SCAN_TIME {
                    break;
                }
                continue;
            }
        };
        if let Some(team) = &identity.team_identifier {
            index
                .team_owners
                .entry(team.clone())
                .or_default()
                .insert(application.clone());
        }
        for group in &identity.application_groups {
            index
                .group_owners
                .entry(group.clone())
                .or_default()
                .insert(application.clone());
        }
        index.identities_by_path.insert(application, identity);
    }
    index
}

fn read_signing_identity(
    application: &Path,
    started: Instant,
    visited: &mut usize,
) -> Result<SigningIdentity, String> {
    let mut identity = read_single_signing_identity(application, started)?;
    for relative_root in [
        "Contents/PlugIns",
        "Contents/XPCServices",
        "Contents/Library/LoginItems",
        "Contents/Library/SystemExtensions",
    ] {
        if started.elapsed() >= MAX_SIGNING_SCAN_TIME {
            return Err("Code-signing inventory exceeded its time limit.".to_owned());
        }
        let root = application.join(relative_root);
        let metadata = match fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err("Could not inspect embedded code bundles.".to_owned()),
        };
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err("An embedded code bundle directory is unsafe.".to_owned());
        }
        let root = root
            .canonicalize()
            .map_err(|_| "Could not resolve embedded code bundles.".to_owned())?;
        if !root.starts_with(application) {
            return Err("Embedded code bundles resolved outside the application.".to_owned());
        }
        let entries =
            fs::read_dir(&root).map_err(|_| "Could not read embedded code bundles.".to_owned())?;
        for entry in entries {
            if started.elapsed() >= MAX_SIGNING_SCAN_TIME {
                return Err("Code-signing inventory exceeded its time limit.".to_owned());
            }
            *visited += 1;
            if *visited > MAX_SIGNING_DIRECTORY_ITEMS {
                return Err("Code-signing inventory exceeded its entry limit.".to_owned());
            }
            let entry = entry.map_err(|_| "Could not read an embedded code bundle.".to_owned())?;
            let path = entry.path();
            let extension = path
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if !matches!(
                extension.as_str(),
                "appex" | "xpc" | "app" | "systemextension"
            ) {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)
                .map_err(|_| "Could not inspect an embedded code bundle.".to_owned())?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err("An embedded code bundle is unsafe.".to_owned());
            }
            let canonical = path
                .canonicalize()
                .map_err(|_| "Could not resolve an embedded code bundle.".to_owned())?;
            if canonical.parent() != Some(root.as_path()) {
                return Err("An embedded code bundle resolved outside its application.".to_owned());
            }
            identity
                .application_groups
                .extend(read_single_signing_identity(&canonical, started)?.application_groups);
        }
    }
    Ok(identity)
}

fn read_single_signing_identity(
    application: &Path,
    started: Instant,
) -> Result<SigningIdentity, String> {
    let (status, stdout, stderr, timed_out, truncated) = run_signing_command(
        "/usr/bin/codesign",
        &["--display", "--verbose=4", "--entitlements", "-", "--xml"],
        application,
        started,
        MAX_SIGNING_OUTPUT_BYTES,
        MAX_SIGNING_OUTPUT_BYTES,
    )?;
    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    if timed_out || truncated {
        return Err("Code-signing information exceeded its time or output limit.".to_owned());
    }
    if !status.success() {
        if stderr
            .to_lowercase()
            .contains("code object is not signed at all")
        {
            return Ok(SigningIdentity::default());
        }
        return Err("Could not verify installed application signing information.".to_owned());
    }
    let team_identifier = stderr.lines().chain(stdout.lines()).find_map(|line| {
        let team = line.strip_prefix("TeamIdentifier=")?.trim();
        (!team.is_empty() && team != "not set").then(|| team.to_owned())
    });
    let application_groups = parse_application_groups(&stdout)
        .ok_or_else(|| "Application Group entitlements were malformed.".to_owned())?;
    Ok(SigningIdentity {
        team_identifier,
        application_groups,
    })
}

fn run_signing_command(
    program: &str,
    arguments: &[&str],
    path: &Path,
    started: Instant,
    stdout_limit: usize,
    stderr_limit: usize,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>, bool, bool), String> {
    let remaining = MAX_SIGNING_SCAN_TIME.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return Err("Signing inventory exceeded its time limit.".to_owned());
    }
    let timeout = SIGNING_COMMAND_TIMEOUT.min(remaining);
    let mut child = Command::new(program)
        .args(arguments)
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start {program}: {error}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{program} stdout was unavailable."));
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{program} stderr was unavailable."));
    };
    let stdout_reader = std::thread::spawn(move || read_capped(stdout, stdout_limit));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr, stderr_limit));
    let waited = wait_for_child(&mut child, timeout);
    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("{program} stdout reader stopped unexpectedly."))?
        .map_err(|error| format!("Could not read {program} stdout: {error}"))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("{program} stderr reader stopped unexpectedly."))?
        .map_err(|error| format!("Could not read {program} stderr: {error}"))?;
    let (status, timed_out) =
        waited.map_err(|error| format!("Could not wait for {program}: {error}"))?;
    Ok((status, stdout.0, stderr.0, timed_out, stdout.1 || stderr.1))
}

fn wait_for_child(child: &mut Child, timeout: Duration) -> io::Result<(ExitStatus, bool)> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Ok(None) => {
                let _ = child.kill();
                return child.wait().map(|status| (status, true));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
}

fn read_capped(mut input: impl Read, maximum: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(maximum.min(16 * 1024));
    let mut truncated = false;
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
        truncated |= count > remaining;
    }
    Ok((output, truncated))
}

fn parse_application_groups(entitlements: &str) -> Option<BTreeSet<String>> {
    let Some(after_key) = entitlements
        .split_once("<key>com.apple.security.application-groups</key>")
        .map(|(_, value)| value)
    else {
        return Some(BTreeSet::new());
    };
    let array_start = after_key
        .find("<array>")
        .map(|index| index + "<array>".len())?;
    let array_end = after_key[array_start..].find("</array>")?;
    let mut groups = BTreeSet::new();
    let mut values = &after_key[array_start..array_start + array_end];
    while let Some(string_start) = values.find("<string>") {
        let value_start = string_start + "<string>".len();
        let string_end = values[value_start..].find("</string>")?;
        let value = values[value_start..value_start + string_end].trim();
        if macos_orphans::is_bundle_identifier(value) {
            groups.insert(value.to_owned());
        }
        values = &values[value_start + string_end + "</string>".len()..];
    }
    Some(groups)
}

fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "Could not determine the current user's home directory.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))
}

fn current_uid() -> Result<u32, String> {
    let output = Command::new("/usr/bin/id")
        .arg("-u")
        .output()
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))?;
    if !output.status.success() {
        return Err("Could not determine the current user's ID.".to_owned());
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .map_err(|error| format!("Could not parse the current user's ID: {error}"))
}

fn valid_path_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
}

fn make_uuid() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("Could not generate uninstall ID: {error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format_uuid(bytes))
}

fn format_uuid(bytes: [u8; 16]) -> String {
    let hex = bytes
        .iter()
        .map(|value| format!("{value:02x}"))
        .collect::<String>();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn applescript_escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

fn truncate(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let mut result = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        result.push_str("…");
    }
    result.trim().to_owned()
}
