use super::Report;
use super::{CheckOutcome, CheckStatus};
use std::collections::HashSet;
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
    let mut has_finding = false;
    let mut scanned_roots = HashSet::new();

    for root in ROOTS {
        if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
            incomplete = true;
            break;
        }
        let Some(root_path) = canonical_scan_root(root) else {
            incomplete = true;
            continue;
        };
        if !scanned_roots.insert(root_path.clone()) {
            continue;
        }
        let root_metadata = match fs::symlink_metadata(&root_path) {
            Ok(metadata) if metadata.is_dir() => metadata,
            _ => {
                incomplete = true;
                continue;
            }
        };
        let root_device = root_metadata.dev();
        let mut directories = vec![root_path];
        while let Some(directory) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                incomplete = true;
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
                    has_finding = true;
                    report.score_penalty = report.score_penalty.saturating_add(12);
                    report.other_findings = report.other_findings.saturating_add(1);
                }
            }
        }
    }

    let limit_reached = started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES;
    if limit_reached {
        incomplete = true;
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
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_finding {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => "No SUID/SGID files were found in the scanned locations.",
        CheckOutcome::Finding => "SUID/SGID files were found; review the scan findings.",
        CheckOutcome::Incomplete => "SUID/SGID coverage was incomplete; see scan notes.",
    };
    report.check_statuses.push(CheckStatus {
        section: "SUID/SGID Files",
        check: "Privileged files outside system paths",
        outcome,
        summary,
    });
    report
}

fn canonical_scan_root(root: &str) -> Option<PathBuf> {
    let requested = Path::new(root);
    let canonical = fs::canonicalize(requested).ok()?;
    let expected = match root {
        "/tmp" => canonical == Path::new("/tmp") || canonical == Path::new("/private/tmp"),
        "/var/tmp" => {
            canonical == Path::new("/var/tmp") || canonical == Path::new("/private/var/tmp")
        }
        _ => canonical == requested,
    };
    expected.then_some(canonical)
}
