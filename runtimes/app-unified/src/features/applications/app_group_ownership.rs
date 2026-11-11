use crate::macos_orphans;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const MAX_SIGNING_SCAN_TIME: Duration = Duration::from_secs(8);
const MAX_SIGNING_APPS: usize = 1_000;
const MAX_SIGNING_DIRECTORY_ITEMS: usize = 20_000;
const MAX_SIGNING_OUTPUT_BYTES: usize = 1_000_000;
const SIGNING_COMMAND_TIMEOUT: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
pub(crate) struct SigningIdentity {
    pub(crate) team_identifier: Option<String>,
    pub(crate) application_groups: BTreeSet<String>,
}

#[derive(Default)]
pub(crate) struct OwnershipIndex {
    pub(crate) group_owners: BTreeMap<String, BTreeSet<PathBuf>>,
    pub(crate) team_owners: BTreeMap<String, BTreeSet<PathBuf>>,
    pub(crate) identities_by_path: BTreeMap<PathBuf, SigningIdentity>,
    pub(crate) complete: bool,
    pub(crate) skipped: usize,
}

pub(crate) fn scan_with_budget(
    home: &Path,
    task_started: Instant,
    task_budget: Duration,
) -> OwnershipIndex {
    let mut index = OwnershipIndex {
        complete: true,
        ..OwnershipIndex::default()
    };
    let group_root = home.join("Library/Group Containers");
    match fs::symlink_metadata(&group_root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return index,
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        _ => {
            index.complete = false;
            index.skipped += 1;
            return index;
        }
    }
    let scan_budget = MAX_SIGNING_SCAN_TIME.min(task_budget.saturating_sub(task_started.elapsed()));
    if scan_budget.is_zero() {
        index.complete = false;
        index.skipped += 1;
        return index;
    }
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
            if started.elapsed() >= scan_budget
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
        if started.elapsed() >= scan_budget {
            index.complete = false;
            index.skipped += 1;
            break;
        }
        let identity = match read_signing_identity(&application, started, scan_budget, &mut visited)
        {
            Ok(identity) => identity,
            Err(_) => {
                index.complete = false;
                index.skipped += 1;
                if started.elapsed() >= scan_budget {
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
    scan_budget: Duration,
    visited: &mut usize,
) -> Result<SigningIdentity, String> {
    let mut identity = read_single_signing_identity(application, started, scan_budget)?;
    for relative_root in [
        "Contents/PlugIns",
        "Contents/XPCServices",
        "Contents/Library/LoginItems",
        "Contents/Library/SystemExtensions",
    ] {
        if started.elapsed() >= scan_budget {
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
            if started.elapsed() >= scan_budget {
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
            identity.application_groups.extend(
                read_single_signing_identity(&canonical, started, scan_budget)?.application_groups,
            );
        }
    }
    Ok(identity)
}

fn read_single_signing_identity(
    application: &Path,
    started: Instant,
    scan_budget: Duration,
) -> Result<SigningIdentity, String> {
    let (status, stdout, stderr, timed_out, truncated) = run_signing_command(
        "/usr/bin/codesign",
        &["--display", "--verbose=4", "--entitlements", "-", "--xml"],
        application,
        started,
        scan_budget,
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
    scan_budget: Duration,
    stdout_limit: usize,
    stderr_limit: usize,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>, bool, bool), String> {
    let remaining = scan_budget.saturating_sub(started.elapsed());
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
