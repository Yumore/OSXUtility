use crate::macos_app_inventory::{self, Inventory, MacApplication};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_CANDIDATES: usize = 500;
const MAX_TRAVERSED_ENTRIES: usize = 100_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct ResidualCandidate {
    pub path: PathBuf,
    pub category: String,
    pub reason: String,
    pub size_bytes: u64,
    pub modified: SystemTime,
    pub group_identifier: Option<String>,
    pub team_fallback: bool,
}

#[derive(Clone)]
pub struct Review {
    pub application: MacApplication,
    pub app_modified: SystemTime,
    pub residuals: Vec<ResidualCandidate>,
    pub group_ownership_available: bool,
}

pub struct RemovalReport {
    pub application_path: PathBuf,
    pub moved_residuals: Vec<PathBuf>,
    pub failures: Vec<String>,
}

pub fn review(path: &Path, bundle_identifier: &str) -> Result<Review, String> {
    let started = Instant::now();
    let inventory = macos_app_inventory::scan(started)?;
    let application = find_target(&inventory, path, bundle_identifier)?.clone();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let library_root = home
        .join("Library")
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's Library: {error}"))?;
    let app_metadata = safe_application_metadata(&application, &home)?;
    let mut candidates = BTreeMap::new();
    let mut traversed = 0usize;
    add_bundle_identifier_residuals(
        &application,
        &inventory,
        &library_root,
        started,
        &mut traversed,
        &mut candidates,
    )?;
    let group_ownership_available = inventory.complete;
    if group_ownership_available {
        add_group_residuals(
            &application,
            &inventory,
            &library_root,
            started,
            &mut traversed,
            &mut candidates,
        )?;
    }
    Ok(Review {
        application,
        app_modified: app_metadata.modified().map_err(|error| error.to_string())?,
        residuals: candidates.into_values().collect(),
        group_ownership_available,
    })
}

pub fn remove(review: &Review, selected_paths: &BTreeSet<PathBuf>) -> Result<RemovalReport, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let inventory = macos_app_inventory::scan(Instant::now())?;
    let current = find_target(
        &inventory,
        &review.application.path,
        review.application
            .bundle_identifier
            .as_deref()
            .ok_or("The application has no valid Bundle ID.")?,
    )?;
    if current.team_identifier != review.application.team_identifier
        || current.application_groups != review.application.application_groups
    {
        return Err("The application's signed identity changed. Review it again.".into());
    }
    let app_metadata = safe_application_metadata(current, &home)?;
    if app_metadata.modified().ok() != Some(review.app_modified) {
        return Err("The application changed after review. Review it again.".into());
    }
    move_application_to_trash(&current.path)?;

    let library_root = home
        .join("Library")
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's Library: {error}"))?;
    let mut report = RemovalReport {
        application_path: current.path.clone(),
        moved_residuals: Vec::new(),
        failures: Vec::new(),
    };
    for candidate in &review.residuals {
        if !selected_paths.contains(&candidate.path) {
            continue;
        }
        let validation = validate_residual(candidate, &library_root);
        if let Err(error) = validation {
            report
                .failures
                .push(format!("{}: {error}", candidate.path.display()));
            continue;
        }
        let remaining_inventory = match macos_app_inventory::scan(Instant::now()) {
            Ok(inventory) => inventory,
            Err(error) => {
                report
                    .failures
                    .push(format!("{}: {error}", candidate.path.display()));
                continue;
            }
        };
        if !candidate_ownership_is_safe(candidate, &review.application, &remaining_inventory) {
            report.failures.push(format!(
                "{}: installed-app ownership changed after review",
                candidate.path.display()
            ));
            continue;
        }
        match trash::delete(&candidate.path) {
            Ok(()) => report.moved_residuals.push(candidate.path.clone()),
            Err(error) => report
                .failures
                .push(format!("{}: could not move to Trash: {error}", candidate.path.display())),
        }
    }
    Ok(report)
}

fn find_target<'a>(
    inventory: &'a Inventory,
    path: &Path,
    bundle_identifier: &str,
) -> Result<&'a MacApplication, String> {
    let target = inventory
        .applications
        .iter()
        .find(|application| {
            application.path == path
                && application.bundle_identifier.as_deref() == Some(bundle_identifier)
        })
        .ok_or("The application is no longer installed at the reviewed path.")?;
    if !target.is_user_application || target.is_system_application {
        return Err("System applications cannot be uninstalled here.".into());
    }
    Ok(target)
}

fn safe_application_metadata(
    application: &MacApplication,
    home: &Path,
) -> Result<fs::Metadata, String> {
    let path = &application.path;
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect application: {error}"))?;
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve application: {error}"))?;
    let applications = PathBuf::from("/Applications");
    let user_applications = home.join("Applications");
    if metadata.file_type().is_symlink()
        || !metadata.is_dir()
        || path.extension().and_then(|value| value.to_str()) != Some("app")
        || !(canonical.starts_with(&applications) || canonical.starts_with(&user_applications))
        || canonical.starts_with("/System/")
    {
        return Err("The application path is outside the allowed locations.".into());
    }
    Ok(metadata)
}

fn add_bundle_identifier_residuals(
    application: &MacApplication,
    inventory: &Inventory,
    library_root: &Path,
    started: Instant,
    traversed: &mut usize,
    candidates: &mut BTreeMap<PathBuf, ResidualCandidate>,
) -> Result<(), String> {
    let Some(bundle_identifier) = application.bundle_identifier.as_deref() else {
        return Ok(());
    };
    let same_id_owners = inventory
        .applications
        .iter()
        .filter(|item| item.bundle_identifier.as_deref() == Some(bundle_identifier))
        .count();
    if same_id_owners != 1 {
        return Ok(());
    }
    let roots = [
        ("Caches", "Application cache", "Matched by Bundle ID; cache files can be recreated."),
        ("Logs", "Application logs", "Logs may help diagnose application problems."),
        ("Application Support", "Application support data", "May contain user-created data."),
        ("Preferences", "Application preferences", "Contains application settings."),
        ("Containers", "App sandbox container", "May contain documents or other user data."),
        ("Saved Application State", "Saved application state", "Stores the application's previous window state."),
        ("Application Scripts", "Application scripts", "Review before removing."),
        ("HTTPStorages", "HTTP storage", "Review before removing."),
        ("WebKit", "WebKit data", "Review before removing."),
        ("Cookies", "Application cookies", "Review before removing."),
        ("LaunchAgents", "Launch agent", "Check whether this background task is still needed."),
    ];
    for (directory, category, reason) in roots {
        let name = if directory == "Preferences" {
            format!("{bundle_identifier}.plist")
        } else if directory == "Saved Application State" {
            format!("{bundle_identifier}.savedState")
        } else {
            bundle_identifier.to_owned()
        };
        add_candidate(
            library_root.join(directory).join(name),
            category,
            reason,
            None,
            false,
            library_root,
            started,
            traversed,
            candidates,
        )?;
    }
    let by_host = library_root.join("Preferences/ByHost");
    if let Ok(entries) = fs::read_dir(by_host) {
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{bundle_identifier}."))
                && name.ends_with(".plist")
            {
                add_candidate(
                    entry.path(),
                    "Application preferences (by host)",
                    "Matched by Bundle ID; review before removing.",
                    None,
                    false,
                    library_root,
                    started,
                    traversed,
                    candidates,
                )?;
            }
        }
    }
    let matching_names = inventory
        .applications
        .iter()
        .filter(|item| item.name.eq_ignore_ascii_case(&application.name))
        .count();
    if matching_names == 1 && safe_component(&application.name) {
        for (directory, category, reason) in [
            ("Application Support", "Application support data (app name)", "Matched by the unique app name; review before removing."),
            ("Logs", "Application logs (app name)", "Matched by the unique app name; review before removing."),
        ] {
            add_candidate(
                library_root.join(directory).join(&application.name),
                category,
                reason,
                None,
                false,
                library_root,
                started,
                traversed,
                candidates,
            )?;
        }
    }
    Ok(())
}

fn add_group_residuals(
    application: &MacApplication,
    inventory: &Inventory,
    library_root: &Path,
    started: Instant,
    traversed: &mut usize,
    candidates: &mut BTreeMap<PathBuf, ResidualCandidate>,
) -> Result<(), String> {
    let group_root = library_root.join("Group Containers");
    for group in &application.application_groups {
        let owners = inventory
            .applications
            .iter()
            .filter(|item| item.application_groups.contains(group))
            .count();
        if owners == 1 {
            add_candidate(
                group_root.join(group),
                "App Group data",
                "Matched by this app's signed App Group entitlement; review for shared or user data.",
                Some(group.clone()),
                false,
                library_root,
                started,
                traversed,
                candidates,
            )?;
        }
    }
    let Some(team) = application.team_identifier.as_deref() else {
        return Ok(());
    };
    let team_owners = inventory
        .applications
        .iter()
        .filter(|item| item.team_identifier.as_deref() == Some(team))
        .count();
    if team_owners != 1 || team.len() != 10 || !team.bytes().all(|value| value.is_ascii_alphanumeric()) {
        return Ok(());
    }
    let Ok(entries) = fs::read_dir(&group_root) else {
        return Ok(());
    };
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let group = entry.file_name().to_string_lossy().into_owned();
        if !group.starts_with(&format!("{team}."))
            || !macos_app_inventory::is_bundle_identifier(&group)
            || inventory
                .applications
                .iter()
                .any(|item| item.application_groups.contains(&group))
        {
            continue;
        }
        add_candidate(
            entry.path(),
            "Possible App Group data",
            "Matched by Team ID only; verify that this app owns the data.",
            Some(group),
            true,
            library_root,
            started,
            traversed,
            candidates,
        )?;
    }
    Ok(())
}

fn add_candidate(
    path: PathBuf,
    category: &str,
    reason: &str,
    group_identifier: Option<String>,
    team_fallback: bool,
    library_root: &Path,
    started: Instant,
    traversed: &mut usize,
    candidates: &mut BTreeMap<PathBuf, ResidualCandidate>,
) -> Result<(), String> {
    if candidates.len() >= MAX_CANDIDATES || candidates.contains_key(&path) {
        return Ok(());
    }
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Ok(()),
    };
    if metadata.file_type().is_symlink()
        || !(metadata.is_dir() || metadata.is_file())
        || is_package(&path)
    {
        return Ok(());
    }
    let canonical = match path.canonicalize() {
        Ok(path) => path,
        Err(_) => return Ok(()),
    };
    if canonical == library_root || !canonical.starts_with(library_root) {
        return Ok(());
    }
    let size_bytes = tree_size(&canonical, started, traversed)?;
    let Ok(modified) = metadata.modified() else {
        return Ok(());
    };
    candidates.insert(
        canonical.clone(),
        ResidualCandidate {
            path: canonical,
            category: category.to_owned(),
            reason: reason.to_owned(),
            size_bytes,
            modified,
            group_identifier,
            team_fallback,
        },
    );
    Ok(())
}

fn tree_size(root: &Path, started: Instant, traversed: &mut usize) -> Result<u64, String> {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Residual scan exceeded its 30-second limit.".into());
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
            *traversed += 1;
            if *traversed > MAX_TRAVERSED_ENTRIES {
                return Err("Residual scan exceeded its entry limit.".into());
            }
            let Ok(entry) = entry else { continue };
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

fn validate_residual(candidate: &ResidualCandidate, library_root: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(&candidate.path)
        .map_err(|error| format!("Could not inspect leftover: {error}"))?;
    let canonical = candidate
        .path
        .canonicalize()
        .map_err(|error| format!("Could not resolve leftover: {error}"))?;
    if canonical != candidate.path
        || canonical == library_root
        || !canonical.starts_with(library_root)
        || metadata.file_type().is_symlink()
        || !(metadata.is_dir() || metadata.is_file())
        || is_package(&candidate.path)
        || metadata.modified().ok() != Some(candidate.modified)
    {
        return Err("The leftover path or metadata changed after review.".into());
    }
    let mut traversed = 0usize;
    if tree_size(&canonical, Instant::now(), &mut traversed)? != candidate.size_bytes {
        return Err("The leftover contents changed after review.".into());
    }
    Ok(())
}

fn candidate_ownership_is_safe(
    candidate: &ResidualCandidate,
    application: &MacApplication,
    inventory: &Inventory,
) -> bool {
    if candidate.group_identifier.is_none() {
        return !inventory.applications.iter().any(|item| {
            item.bundle_identifier == application.bundle_identifier
        });
    }
    if !inventory.complete {
        return false;
    }
    let group = candidate.group_identifier.as_deref().unwrap_or_default();
    let exact_owner = inventory
        .applications
        .iter()
        .any(|item| item.application_groups.contains(group));
    let team = group.split('.').next().unwrap_or_default();
    let team_owner = inventory.applications.iter().any(|item| {
        item.team_identifier.as_deref() == Some(team)
    });
    !exact_owner && (!candidate.team_fallback || !team_owner)
}

fn move_application_to_trash(path: &Path) -> Result<(), String> {
    if trash::delete(path).is_ok() {
        return Ok(());
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let trash = home.join(".Trash");
    fs::create_dir_all(&trash).map_err(|error| format!("Could not prepare user Trash: {error}"))?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let destination = trash.join(format!("{time}-{name}"));
    let uid = fs::metadata(&home)
        .map_err(|error| format!("Could not inspect the current user home: {error}"))?
        .uid();
    let shell_command = format!(
        "/bin/mv -- {} {} && /usr/sbin/chown -R {} {}",
        shell_quote(&path.to_string_lossy()),
        shell_quote(&destination.to_string_lossy()),
        uid,
        shell_quote(&destination.to_string_lossy())
    );
    let applescript = format!(
        "do shell script \"{}\" with administrator privileges",
        shell_command.replace('\\', "\\\\").replace('"', "\\\"")
    );
    let output = Command::new("/usr/bin/osascript")
        .args(["-e", &applescript])
        .output()
        .map_err(|error| format!("Could not request administrator authorization: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not move the application to Trash: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
}

fn is_package(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "app" | "appex" | "bundle" | "framework" | "plugin" | "xpc"
            )
        })
}
