use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const MAX_APPS: usize = 50_000;
const MAX_ENTRIES: usize = 200_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
const MAX_PLIST_BYTES: u64 = 1_000_000;
const MAX_PLIST_JSON_BYTES: usize = 8_000_000;

#[derive(Clone)]
pub struct MacApplication {
    pub name: String,
    pub version: String,
    pub bundle_identifier: Option<String>,
    pub path: PathBuf,
    pub team_identifier: Option<String>,
    pub application_groups: BTreeSet<String>,
    pub identity_complete: bool,
    pub is_user_application: bool,
    pub is_system_application: bool,
}

pub struct Inventory {
    pub applications: Vec<MacApplication>,
    pub complete: bool,
}

pub fn scan(started: Instant) -> Result<Inventory, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("The current user's home directory is not available.")?;
    let user_roots = [PathBuf::from("/Applications"), home.join("Applications")];
    let system_roots = [
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices"),
    ];
    let mut pending = user_roots
        .iter()
        .cloned()
        .map(|root| (root, true, true))
        .chain(
            system_roots
                .iter()
                .cloned()
                .map(|root| (root, false, false)),
        )
        .collect::<Vec<_>>();
    let mut applications = Vec::new();
    let mut complete = true;
    let mut traversed = 0usize;

    while let Some((root, user_root, recursive)) = pending.pop() {
        if started.elapsed() >= MAX_SCAN_TIME {
            return Err("Installed-app inventory exceeded its 30-second limit.".into());
        }
        let metadata = match fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            complete = false;
            continue;
        }
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        for entry in entries {
            traversed += 1;
            if traversed > MAX_ENTRIES || started.elapsed() >= MAX_SCAN_TIME {
                return Err("Installed-app inventory exceeded its safety limit.".into());
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    complete = false;
                    continue;
                }
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(_) => {
                    complete = false;
                    continue;
                }
            };
            if kind.is_symlink() || !kind.is_dir() {
                continue;
            }
            if path.extension().and_then(|value| value.to_str()) != Some("app") {
                if recursive {
                    pending.push((path, user_root, true));
                }
                continue;
            }
            if applications.len() >= MAX_APPS {
                return Err("Installed-app inventory exceeded its app limit.".into());
            }
            let Some(mut application) = inspect_application(&path, user_root, started) else {
                complete = false;
                continue;
            };
            complete &= application.identity_complete;
            if application.bundle_identifier.is_none() {
                complete = false;
            }
            application.is_system_application = application.path.starts_with("/System/")
                || application
                    .bundle_identifier
                    .as_deref()
                    .is_some_and(|identifier| identifier.starts_with("com.apple."));
            applications.push(application);
        }
    }
    applications.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.path.cmp(&right.path))
    });
    Ok(Inventory {
        applications,
        complete,
    })
}

fn inspect_application(path: &Path, is_user_application: bool, started: Instant) -> Option<MacApplication> {
    let info = read_info(path)?;
    let fallback_name = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let name = info
        .get("CFBundleDisplayName")
        .and_then(Value::as_str)
        .or_else(|| info.get("CFBundleName").and_then(Value::as_str))
        .unwrap_or(&fallback_name)
        .trim()
        .to_owned();
    let version = info
        .get("CFBundleShortVersionString")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let bundle_identifier = info
        .get("CFBundleIdentifier")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| is_bundle_identifier(value))
        .map(str::to_owned);
    let (team_identifier, mut application_groups, mut identity_complete) =
        signing_identity(path);
    for root in nested_code_roots(path) {
        if started.elapsed() >= MAX_SCAN_TIME {
            identity_complete = false;
            break;
        }
        let entries = match fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                identity_complete = false;
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                identity_complete = false;
                continue;
            };
            let nested = entry.path();
            if !is_nested_code(&nested) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                identity_complete = false;
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if !kind.is_dir() {
                continue;
            }
            let (nested_team, groups, nested_complete) = signing_identity(&nested);
            identity_complete &= nested_complete
                && nested_team
                    .as_ref()
                    .is_some_and(|team| team_identifier.as_ref() == Some(team));
            application_groups.extend(groups);
        }
    }
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return None;
    }
    Some(MacApplication {
        name: if name.is_empty() { fallback_name } else { name },
        version,
        bundle_identifier,
        path: path.to_path_buf(),
        team_identifier,
        application_groups,
        identity_complete,
        is_user_application,
        is_system_application: false,
    })
}

fn read_info(application: &Path) -> Option<Value> {
    let info = application.join("Contents/Info.plist");
    let metadata = fs::symlink_metadata(&info).ok()?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > MAX_PLIST_BYTES {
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
    serde_json::from_slice(&output.stdout).ok()
}

fn signing_identity(application: &Path) -> (Option<String>, BTreeSet<String>, bool) {
    let output = match Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=4", "--entitlements", ":-"])
        .arg(application)
        .output()
    {
        Ok(output) => output,
        Err(_) => return (None, BTreeSet::new(), false),
    };
    let detail = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let team_identifier = detail.lines().find_map(|line| {
        let team = line.strip_prefix("TeamIdentifier=")?.trim();
        (!team.is_empty() && team != "not set").then(|| team.to_owned())
    });
    if !output.status.success() {
        return (team_identifier, BTreeSet::new(), false);
    }
    let Some(xml) = embedded_plist(&detail) else {
        return (team_identifier.clone(), BTreeSet::new(), team_identifier.is_some());
    };
    let Some(groups) = parse_application_groups(xml) else {
        return (team_identifier, BTreeSet::new(), false);
    };
    (team_identifier, groups, true)
}

fn embedded_plist(value: &str) -> Option<&str> {
    let start = value.find("<plist")?;
    let end = value[start..].find("</plist>")? + start + "</plist>".len();
    Some(&value[start..end])
}

fn parse_application_groups(xml: &str) -> Option<BTreeSet<String>> {
    let mut file = tempfile::NamedTempFile::new().ok()?;
    file.write_all(xml.as_bytes()).ok()?;
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(file.path())
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() > MAX_PLIST_JSON_BYTES {
        return None;
    }
    let value: Value = serde_json::from_slice(&output.stdout).ok()?;
    match value.get("com.apple.security.application-groups") {
        None => Some(BTreeSet::new()),
        Some(Value::Array(groups)) => Some(
            groups
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|group| is_bundle_identifier(group))
                .map(str::to_owned)
                .collect(),
        ),
        Some(_) => None,
    }
}

fn nested_code_roots(application: &Path) -> [PathBuf; 4] {
    [
        application.join("Contents/PlugIns"),
        application.join("Contents/XPCServices"),
        application.join("Contents/Library/LoginItems"),
        application.join("Contents/Library/SystemExtensions"),
    ]
}

fn is_nested_code(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "appex" | "xpc" | "app" | "systemextension"
            )
        })
}

pub fn is_bundle_identifier(value: &str) -> bool {
    let components = value.split('.').collect::<Vec<_>>();
    components.len() >= 2
        && components.iter().all(|component| {
            !component.is_empty()
                && component
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}
