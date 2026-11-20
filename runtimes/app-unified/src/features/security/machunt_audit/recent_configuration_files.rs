use super::{CheckOutcome, CheckStatus, Report};
use std::collections::BTreeSet;
use std::fs::{self, DirEntry};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_DEPTH: usize = 2;
const MAX_ENTRIES: usize = 5_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(5);
const MAX_DISPLAYED_PATHS: usize = 100;
const MAX_PATH_CHARS: usize = 512;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let home_available = home.as_ref().is_some_and(|home| home.is_dir());
    let mut roots = vec![
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
    ];
    if home_available {
        let home = home.as_ref().expect("available home path was checked");
        roots.push(home.join("Library/LaunchAgents"));
    }
    roots.push(PathBuf::from("/etc"));
    roots.push(PathBuf::from("/Library/PrivilegedHelperTools"));
    if home_available {
        let home = home.as_ref().expect("available home path was checked");
        roots.push(home.join("Library/Preferences"));
    }

    let started = Instant::now();
    let now = SystemTime::now();
    let mut entries_seen = 0usize;
    let mut scan_limited = false;
    let mut incomplete = !home_available;
    let mut available_roots = 0usize;
    let mut displayed_paths = BTreeSet::new();
    let mut display_limited = false;

    for root in roots {
        if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
            scan_limited = true;
            break;
        }
        match fs::metadata(&root) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                incomplete = true;
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                incomplete = true;
                continue;
            }
        }
        available_roots = available_roots.saturating_add(1);

        let mut directories = vec![(root, true, 0usize)];
        while let Some((directory, is_root, depth)) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                scan_limited = true;
                break;
            }
            let before = match directory_metadata(&directory, is_root) {
                Ok(metadata) if metadata.is_dir() => metadata,
                Ok(_) => {
                    incomplete = true;
                    continue;
                }
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let remaining_entries = MAX_ENTRIES.saturating_sub(entries_seen);
            let (entries, directory_limited, directory_incomplete) =
                read_directory_entries(&directory, remaining_entries, started);
            scan_limited |= directory_limited;
            incomplete |= directory_incomplete;
            let after = match directory_metadata(&directory, is_root) {
                Ok(metadata) if metadata.is_dir() => metadata,
                _ => {
                    incomplete = true;
                    continue;
                }
            };
            if !same_directory(&before, &after) {
                incomplete = true;
                continue;
            }

            let mut entries = entries;
            entries.sort_by_key(DirEntry::file_name);
            for entry in entries {
                if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                    scan_limited = true;
                    break;
                }
                entries_seen = entries_seen.saturating_add(1);
                let path = entry.path();
                if path.to_string_lossy().contains("/com.apple.") {
                    continue;
                }
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                if metadata.is_dir() {
                    if depth + 1 < MAX_DEPTH {
                        directories.push((path, false, depth + 1));
                    }
                    continue;
                }
                if !metadata.is_file() || depth + 1 > MAX_DEPTH || is_excluded_file(&path) {
                    continue;
                }
                let modified = match metadata.modified() {
                    Ok(modified) => modified,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                if !is_recent(modified, now) {
                    continue;
                }

                let safe_path = limited_safe_path(&path);
                if displayed_paths.contains(&safe_path) {
                    continue;
                }
                if displayed_paths.len() >= MAX_DISPLAYED_PATHS {
                    display_limited = true;
                    continue;
                }
                displayed_paths.insert(safe_path);
            }
        }
    }

    if available_roots == 0 {
        incomplete = true;
    }
    let has_recent_paths = !displayed_paths.is_empty();
    if has_recent_paths {
        report.notes.push(format!(
            "Recently modified sensitive files: {}",
            displayed_paths.into_iter().collect::<Vec<_>>().join("\n")
        ));
    } else if !incomplete && !scan_limited {
        report
            .notes
            .push("No recently modified files were reported in sensitive locations.".to_owned());
    }
    if scan_limited {
        report.notes.push(
            "The recent sensitive-file scan reached a safety limit; results may be incomplete."
                .to_owned(),
        );
    }
    if incomplete {
        report.notes.push(
            "Some sensitive locations or file metadata could not be inspected; results may be incomplete."
                .to_owned(),
        );
    }
    if !home_available {
        report.notes.push(
            "The current home directory is unavailable; user-scoped sensitive locations were skipped."
                .to_owned(),
        );
    }
    if display_limited {
        report.notes.push(
            "The recent sensitive-file list reached its display limit; more paths may exist."
                .to_owned(),
        );
    }
    let outcome = if incomplete || scan_limited || display_limited {
        CheckOutcome::Incomplete
    } else if has_recent_paths {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => "No recently modified files were found in sensitive locations.",
        CheckOutcome::Finding => {
            "Recently modified sensitive files were found; review the reported paths."
        }
        CheckOutcome::Incomplete => {
            "The recent sensitive-file inventory is incomplete; see scan notes and retained paths."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Recent Configuration Files",
        check: "Recently modified sensitive files",
        outcome,
        summary,
    });
    report
}

fn directory_metadata(path: &Path, is_root: bool) -> io::Result<fs::Metadata> {
    if is_root {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    }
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

fn same_directory(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    left.dev() == right.dev() && left.ino() == right.ino()
}

fn is_recent(modified: SystemTime, now: SystemTime) -> bool {
    now.duration_since(modified)
        .map(|age| age < MAX_AGE)
        .unwrap_or(true)
}

fn is_excluded_file(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".plist.lockfile")
}

fn limited_safe_path(path: &Path) -> String {
    let safe = path
        .to_string_lossy()
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let mut characters = safe.chars();
    let prefix = characters
        .by_ref()
        .take(MAX_PATH_CHARS.saturating_sub(1))
        .collect::<String>();
    if characters.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
