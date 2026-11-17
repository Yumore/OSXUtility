use super::Report;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ROOTS: [&str; 6] = [
    "/Applications",
    "/Users",
    "/tmp",
    "/private/tmp",
    "/var/tmp",
    "/Library",
];
const MAX_ENTRIES: usize = 100_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let started = Instant::now();
    let mut entries_seen = 0usize;
    let mut incomplete = false;

    for root in ROOTS {
        if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
            break;
        }
        let root_path = Path::new(root);
        let Ok(root_metadata) = fs::symlink_metadata(root_path) else {
            continue;
        };
        if !root_metadata.is_dir() {
            continue;
        }
        let root_device = root_metadata.dev();
        let mut directories = vec![PathBuf::from(root_path)];
        while let Some(directory) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                break;
            }
            let children = match fs::read_dir(&directory) {
                Ok(children) => children,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            for child in children {
                if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                    break;
                }
                entries_seen += 1;
                let child = match child {
                    Ok(child) => child,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                let path = child.path();
                let metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                if metadata.dev() != root_device {
                    continue;
                }
                if metadata.is_dir() {
                    directories.push(path);
                } else if metadata.is_file()
                    && metadata.mode() & 0o6000 != 0
                    && !path.to_string_lossy().contains("/System/")
                {
                    report.score_penalty = report.score_penalty.saturating_add(12);
                    report.other_findings = report.other_findings.saturating_add(1);
                }
            }
        }
    }

    if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
        report.notes.push(
            "The Rust SUID/SGID file scan reached its safety limit; results may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }
    if incomplete {
        report.notes.push(
            "Some Rust SUID/SGID search locations could not be read; results may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }
    report
}
