use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report, MAX_DETAIL_CHARS, MAX_FINDINGS};
use std::collections::BTreeSet;
use std::fs::{self, DirEntry, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const BASELINE_FILE: &str = ".machunt_baseline.txt";
const LOGIN_ITEMS_SCRIPT: &str =
    "tell application \"System Events\" to get the name of every login item";
const MAX_SCAN_TIME: Duration = Duration::from_secs(5);
const LOGIN_ITEMS_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_COMMAND_BYTES: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
const MAX_DEPTH: usize = 64;
const MAX_BASELINE_ITEMS: usize = 10_000;
const MAX_BASELINE_BYTES: usize = 1024 * 1024;
const MAX_ITEM_BYTES: usize = 4096;
const MAX_REMOVED_DISPLAY: usize = 100;
const FINDING_SCORE_PENALTY: u16 = 12;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let (home, current) = match current_snapshot() {
        Ok(snapshot) => snapshot,
        Err(SnapshotError::HomeUnavailable) => {
            report.notes.push(
                "The current home directory is unavailable; the persistence baseline was skipped."
                    .to_owned(),
            );
            push_check_status(
                &mut report,
                CheckOutcome::Incomplete,
                "The persistence baseline was skipped because the current home directory is unavailable.",
            );
            return report;
        }
        Err(SnapshotError::Incomplete) => {
            report.notes.push(
                "The current persistence or login-item inventory is incomplete; baseline comparison was skipped."
                    .to_owned(),
            );
            push_check_status(
                &mut report,
                CheckOutcome::Incomplete,
                "The persistence baseline comparison was skipped because the current inventory is incomplete.",
            );
            return report;
        }
    };
    let current_items = current.iter().cloned().collect::<Vec<_>>();
    report.baseline_snapshot = Some(current_items.clone());

    let (outcome, summary) = match read_baseline(&home) {
        Ok(None) => match write_baseline(&home, &current) {
            Ok(()) => {
                report.notes.push(
                    "The Machunt persistence and login-item baseline was created for future comparisons."
                        .to_owned(),
                );
                (
                    CheckOutcome::Clear,
                    "The persistence baseline was created for future comparisons.",
                )
            }
            Err(_) => {
                report.notes.push(
                    "The initial Machunt baseline could not be saved; use the action below to retry."
                        .to_owned(),
                );
                (
                    CheckOutcome::Incomplete,
                    "The initial persistence baseline could not be saved; see scan notes.",
                )
            }
        },
        Ok(Some(previous)) => {
            let has_additions = compare_snapshots(&mut report, &previous, &current_items);
            if report.truncated {
                (
                    CheckOutcome::Incomplete,
                    "The persistence baseline findings reached a display limit; see scan notes.",
                )
            } else if has_additions {
                (
                    CheckOutcome::Finding,
                    "New persistence or login items appeared since the saved baseline.",
                )
            } else {
                (
                    CheckOutcome::Clear,
                    "No new persistence or login items appeared since the saved baseline.",
                )
            }
        }
        Err(_) => {
            report.notes.push(
                "The saved Machunt baseline could not be read safely; use the action below to replace it."
                    .to_owned(),
            );
            (
                CheckOutcome::Incomplete,
                "The saved persistence baseline could not be read safely; see scan notes.",
            )
        }
    };
    push_check_status(&mut report, outcome, summary);
    report
}

pub(super) fn accept_current(snapshot: &[String]) -> Result<(), String> {
    if snapshot.len() > MAX_BASELINE_ITEMS {
        return Err("The Machunt baseline exceeds its item limit.".to_owned());
    }
    let mut items = BTreeSet::new();
    for item in snapshot {
        if item.is_empty() || item.len() > MAX_ITEM_BYTES || item.chars().any(char::is_control) {
            return Err("The Machunt baseline contains an invalid item.".to_owned());
        }
        items.insert(item.clone());
    }
    let home = home_directory().map_err(|_| {
        "The current home directory is unavailable; the Machunt baseline was not changed."
            .to_owned()
    })?;
    write_baseline(&home, &items)
}

enum SnapshotError {
    HomeUnavailable,
    Incomplete,
}

fn current_snapshot() -> Result<(PathBuf, BTreeSet<String>), SnapshotError> {
    let home = home_directory().map_err(|_| SnapshotError::HomeUnavailable)?;
    let started = Instant::now();
    let mut entries_seen = 0usize;
    let mut available_roots = 0usize;
    let mut items = BTreeSet::new();
    let roots = [
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
        home.join("Library/LaunchAgents"),
    ];

    for root in roots {
        if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
            return Err(SnapshotError::Incomplete);
        }
        match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(SnapshotError::Incomplete),
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(SnapshotError::Incomplete),
        }
        available_roots = available_roots.saturating_add(1);
        let mut directories = vec![(root, true, 0usize)];
        while let Some((directory, is_root, depth)) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                return Err(SnapshotError::Incomplete);
            }
            let before =
                directory_metadata(&directory, is_root).map_err(|_| SnapshotError::Incomplete)?;
            if !before.is_dir() {
                return Err(SnapshotError::Incomplete);
            }
            let remaining = MAX_ENTRIES.saturating_sub(entries_seen);
            let (mut entries, limited, incomplete) =
                read_directory_entries(&directory, remaining, started);
            if limited || incomplete {
                return Err(SnapshotError::Incomplete);
            }
            let after =
                directory_metadata(&directory, is_root).map_err(|_| SnapshotError::Incomplete)?;
            if !after.is_dir() || !same_directory(&before, &after) {
                return Err(SnapshotError::Incomplete);
            }
            entries.sort_by_key(DirEntry::file_name);

            for entry in entries {
                if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                    return Err(SnapshotError::Incomplete);
                }
                entries_seen = entries_seen.saturating_add(1);
                let path = entry.path();
                let metadata =
                    fs::symlink_metadata(&path).map_err(|_| SnapshotError::Incomplete)?;
                if path
                    .file_name()
                    .is_some_and(|name| name.as_bytes().ends_with(b".plist"))
                {
                    items.insert(snapshot_line(&path).ok_or(SnapshotError::Incomplete)?);
                    if items.len() > MAX_BASELINE_ITEMS
                        || snapshot_size(&items) > MAX_BASELINE_BYTES
                    {
                        return Err(SnapshotError::Incomplete);
                    }
                }
                if metadata.is_dir() {
                    if depth + 1 >= MAX_DEPTH {
                        return Err(SnapshotError::Incomplete);
                    }
                    directories.push((path, false, depth + 1));
                }
            }
        }
    }
    if available_roots == 0 {
        return Err(SnapshotError::Incomplete);
    }

    let output = run_bounded_output(
        "/usr/bin/osascript",
        &["-e", LOGIN_ITEMS_SCRIPT],
        LOGIN_ITEMS_TIMEOUT,
        MAX_COMMAND_BYTES,
    )
    .map_err(|_| SnapshotError::Incomplete)?;
    if !output.success {
        return Err(SnapshotError::Incomplete);
    }
    let login_items = String::from_utf8(output.stdout).map_err(|_| SnapshotError::Incomplete)?;
    for name in login_items
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        if name.chars().any(char::is_control) || name.len() > MAX_ITEM_BYTES {
            return Err(SnapshotError::Incomplete);
        }
        items.insert(name.to_owned());
        if items.len() > MAX_BASELINE_ITEMS || snapshot_size(&items) > MAX_BASELINE_BYTES {
            return Err(SnapshotError::Incomplete);
        }
    }
    Ok((home, items))
}

fn read_directory_entries(
    path: &Path,
    maximum: usize,
    started: Instant,
) -> (Vec<DirEntry>, bool, bool) {
    let mut entries = Vec::new();
    let mut directory = match fs::read_dir(path) {
        Ok(directory) => directory,
        Err(_) => return (entries, false, true),
    };
    loop {
        if entries.len() >= maximum || started.elapsed() >= MAX_SCAN_TIME {
            return (entries, true, false);
        }
        match directory.next() {
            Some(Ok(entry)) => entries.push(entry),
            Some(Err(_)) => return (entries, false, true),
            None => return (entries, false, false),
        }
    }
}

fn directory_metadata(path: &Path, is_root: bool) -> io::Result<fs::Metadata> {
    if is_root {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    }
}

fn same_directory(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn snapshot_line(path: &Path) -> Option<String> {
    let value = std::str::from_utf8(path.as_os_str().as_bytes()).ok()?;
    if value.len() > MAX_ITEM_BYTES || value.chars().any(char::is_control) {
        None
    } else {
        Some(value.to_owned())
    }
}

fn snapshot_size(items: &BTreeSet<String>) -> usize {
    items
        .iter()
        .fold(0usize, |size, item| size.saturating_add(item.len() + 1))
}

fn home_directory() -> Result<PathBuf, ()> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or(())?;
    match fs::metadata(&home) {
        Ok(metadata) if metadata.is_dir() => Ok(home),
        _ => Err(()),
    }
}

fn read_baseline(home: &Path) -> Result<Option<BTreeSet<String>>, ()> {
    let path = home.join(BASELINE_FILE);
    let expected = match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        Ok(_) => return Err(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    if expected.len() > MAX_BASELINE_BYTES as u64 {
        return Err(());
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .map_err(|_| ())?;
    let opened = file.metadata().map_err(|_| ())?;
    if !opened.is_file()
        || !same_file(&expected, &opened)
        || opened.len() > MAX_BASELINE_BYTES as u64
    {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BASELINE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    let after_read = expected_file_metadata(&path).map_err(|_| ())?;
    if !same_file(&opened, &after_read)
        || opened.len() != after_read.len()
        || opened.mtime() != after_read.mtime()
        || opened.mtime_nsec() != after_read.mtime_nsec()
        || opened.ctime() != after_read.ctime()
        || opened.ctime_nsec() != after_read.ctime_nsec()
    {
        return Err(());
    }
    if bytes.len() > MAX_BASELINE_BYTES {
        return Err(());
    }
    let text = String::from_utf8(bytes).map_err(|_| ())?;
    let mut items = BTreeSet::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        if line.len() > MAX_ITEM_BYTES || line.chars().any(char::is_control) {
            return Err(());
        }
        items.insert(line.to_owned());
        if items.len() > MAX_BASELINE_ITEMS {
            return Err(());
        }
    }
    Ok(Some(items))
}

fn expected_file_metadata(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "baseline is no longer a regular file",
        ));
    }
    Ok(metadata)
}

fn write_baseline(home: &Path, items: &BTreeSet<String>) -> Result<(), String> {
    let bytes = serialize_snapshot(items)?;
    let target = home.join(BASELINE_FILE);
    for _ in 0..16 {
        let temp = home.join(format!(
            ".machunt_baseline.{}.{}.tmp",
            std::process::id(),
            NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let mut options = OpenOptions::new();
        options
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
        let mut file = match options.open(&temp) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err("Could not create the Machunt baseline file.".to_owned()),
        };
        let result = file
            .write_all(&bytes)
            .and_then(|()| file.set_permissions(fs::Permissions::from_mode(0o600)))
            .and_then(|()| file.sync_all());
        drop(file);
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return Err("Could not write the Machunt baseline file.".to_owned());
        }
        if fs::rename(&temp, &target).is_err() {
            let _ = fs::remove_file(&temp);
            return Err("Could not replace the Machunt baseline file.".to_owned());
        }
        if let Ok(directory) = File::open(home) {
            let _ = directory.sync_all();
        }
        return Ok(());
    }
    Err("Could not allocate a temporary Machunt baseline file.".to_owned())
}

fn serialize_snapshot(items: &BTreeSet<String>) -> Result<Vec<u8>, String> {
    if items.len() > MAX_BASELINE_ITEMS {
        return Err("The Machunt baseline exceeds its item limit.".to_owned());
    }
    let mut bytes = Vec::new();
    for item in items {
        if item.is_empty() || item.len() > MAX_ITEM_BYTES || item.chars().any(char::is_control) {
            return Err("The Machunt baseline contains an invalid item.".to_owned());
        }
        bytes.extend_from_slice(item.as_bytes());
        bytes.push(b'\n');
        if bytes.len() > MAX_BASELINE_BYTES {
            return Err("The Machunt baseline exceeds its byte limit.".to_owned());
        }
    }
    Ok(bytes)
}

fn compare_snapshots(report: &mut Report, previous: &BTreeSet<String>, current: &[String]) -> bool {
    let current = current.iter().cloned().collect::<BTreeSet<_>>();
    let added = current.difference(previous).collect::<Vec<_>>();
    let removed = previous.difference(&current).collect::<Vec<_>>();
    let has_additions = !added.is_empty();
    for item in &added {
        add_finding(report, item);
    }
    if added.is_empty() {
        report.notes.push(
            "No new persistence or login items appeared since the Machunt baseline.".to_owned(),
        );
    }
    if !removed.is_empty() {
        let shown = removed
            .iter()
            .take(MAX_REMOVED_DISPLAY)
            .map(|item| super::limited_text(item, MAX_DETAIL_CHARS.saturating_sub(1)))
            .collect::<Vec<_>>()
            .join("\n");
        report.notes.push(format!(
            "Machunt baseline items removed since the last scan: {shown}"
        ));
        if removed.len() > MAX_REMOVED_DISPLAY {
            report
                .notes
                .push("The Machunt baseline removal list reached its display limit.".to_owned());
        }
    }
    has_additions
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome, summary: &'static str) {
    report.check_statuses.push(CheckStatus {
        section: "Persistence baseline",
        check: "Saved item comparison",
        outcome,
        summary,
    });
}

fn add_finding(report: &mut Report, item: &str) {
    report.score_penalty = report.score_penalty.saturating_add(FINDING_SCORE_PENALTY);
    if report.findings.len() >= MAX_FINDINGS {
        if report.other_findings == 0 {
            report.notes.push(
                "The Machunt baseline findings reached the display limit; additional new items are hidden."
                    .to_owned(),
            );
        }
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    const DETAIL_PREFIX: &str = "Machunt baseline item: ";
    let item = super::limited_text(
        item,
        MAX_DETAIL_CHARS.saturating_sub(DETAIL_PREFIX.chars().count() + 1),
    );
    report.findings.push(Finding {
        category: "Persistence baseline",
        severity: "warning",
        title: "New persistence or login item appeared since baseline".to_owned(),
        detail: format!("{DETAIL_PREFIX}{item}"),
        path: item.starts_with('/').then_some(item),
    });
}

fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}
