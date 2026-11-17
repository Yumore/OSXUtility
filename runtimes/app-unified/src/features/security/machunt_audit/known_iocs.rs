use super::persistence::is_apple_signed;
use super::process::run_bounded_output;
use super::Report;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PLIST_BUDDY: &str = "/usr/libexec/PlistBuddy";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_OUTPUT_BYTES: u64 = 128 * 1024;
const MAX_ENTRIES: usize = 1_000;
const MAX_APPLE_NAMED_PLISTS: usize = 500;
const MAX_SCAN_TIME: Duration = Duration::from_secs(45);

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let known_paths = [
        home.join("Library/._insu"),
        PathBuf::from("/tmp/agent.sh"),
        home.join(".ss"),
        PathBuf::from("/Library/Application Support/Bundlore"),
        home.join("Library/LaunchAgents/com.apple.softwareupdate.plist"),
        PathBuf::from("/private/tmp/Updater.app"),
        PathBuf::from("/Library/Application Support/.lock"),
        PathBuf::from("/usr/local/bin/xpcproxy"),
    ];
    for path in known_paths {
        if path.exists() {
            add_finding(&mut report, 30);
        }
    }

    let roots = [
        home.join("Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchAgents"),
        PathBuf::from("/Library/LaunchDaemons"),
    ];
    let started = Instant::now();
    let mut entries_seen = 0usize;
    let mut plist_count = 0usize;
    let mut incomplete = false;

    'roots: for root in roots {
        let Ok(metadata) = fs::symlink_metadata(&root) else {
            continue;
        };
        if !metadata.is_dir() {
            continue;
        }
        let mut directories = vec![root];
        while let Some(directory) = directories.pop() {
            if started.elapsed() >= MAX_SCAN_TIME || entries_seen >= MAX_ENTRIES {
                incomplete = true;
                break 'roots;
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
                    incomplete = true;
                    break 'roots;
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
                let child_metadata = match fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(_) => {
                        incomplete = true;
                        continue;
                    }
                };
                if child_metadata.is_dir() {
                    directories.push(path.clone());
                }
                if !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().contains("apple"))
                {
                    continue;
                }
                plist_count += 1;
                if plist_count > MAX_APPLE_NAMED_PLISTS {
                    incomplete = true;
                    break 'roots;
                }
                if started.elapsed() >= MAX_SCAN_TIME {
                    incomplete = true;
                    break 'roots;
                }
                let Some(program) = plist_program(&path, &mut incomplete) else {
                    continue;
                };
                match is_apple_signed(&program) {
                    Ok(true) => {}
                    Ok(false) => add_finding(&mut report, 12),
                    Err(_) => incomplete = true,
                }
            }
        }
    }

    if incomplete {
        report.notes.push(
            "The Rust known-IOC scan could not inspect every candidate within its safety limits."
                .to_owned(),
        );
        report.truncated = true;
    }
    report
}

fn plist_program(path: &Path, incomplete: &mut bool) -> Option<String> {
    let Some(path) = path.to_str() else {
        *incomplete = true;
        return None;
    };
    for command in ["Print :Program", "Print :ProgramArguments:0"] {
        match run_bounded_output(
            PLIST_BUDDY,
            &["-c", command, path],
            COMMAND_TIMEOUT,
            MAX_OUTPUT_BYTES,
        ) {
            Ok(output) => {
                let program = String::from_utf8_lossy(&output.stdout)
                    .trim_end_matches('\n')
                    .to_owned();
                if !program.is_empty() {
                    return Some(program);
                }
            }
            Err("the system command is unavailable") => return None,
            Err(_) => {
                *incomplete = true;
                return None;
            }
        }
    }
    None
}

fn add_finding(report: &mut Report, penalty: u16) {
    report.score_penalty = report.score_penalty.saturating_add(penalty);
    report.other_findings = report.other_findings.saturating_add(1);
}
