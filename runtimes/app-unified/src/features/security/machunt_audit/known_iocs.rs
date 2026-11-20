use super::persistence::is_apple_signed;
use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report, MAX_DETAIL_CHARS, MAX_FINDINGS};
use std::fs;
use std::io::ErrorKind;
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
    let mut incomplete = false;
    let mut has_finding = false;
    let home = match std::env::var_os("HOME") {
        Some(home) if !home.is_empty() => PathBuf::from(home),
        _ => {
            report
                .notes
                .push("The Rust known-IOC scan could not determine the home directory.".to_owned());
            incomplete = true;
            PathBuf::from("/")
        }
    };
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
        match path.try_exists() {
            Ok(true) => {
                has_finding = true;
                add_known_ioc_finding(&mut report, &path);
            }
            Ok(false) => {}
            Err(_) => incomplete = true,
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

    'roots: for root in roots {
        let metadata = match fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        if !metadata.is_dir() {
            incomplete = true;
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
                    Ok(false) => {
                        has_finding = true;
                        add_apple_masquerade_finding(&mut report, &path, &program);
                    }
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
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_finding {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_check_status(&mut report, outcome);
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
            Ok(output) if output.success => {
                let program = match String::from_utf8(output.stdout) {
                    Ok(program) => program.trim_end_matches('\n').to_owned(),
                    Err(_) => {
                        *incomplete = true;
                        return None;
                    }
                };
                if !program.is_empty() {
                    return Some(program);
                }
            }
            Ok(_) => {}
            Err("the system command is unavailable") => {
                *incomplete = true;
                return None;
            }
            Err(_) => {
                *incomplete = true;
                return None;
            }
        }
    }
    *incomplete = true;
    None
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "No known IOC paths or Apple-masquerading launch items matched.",
        CheckOutcome::Finding => {
            "Known IOC paths or Apple-masquerading launch items were found; review findings."
        }
        CheckOutcome::Incomplete => "Status could not be determined; see scan notes.",
    };
    report.check_statuses.push(CheckStatus {
        section: "Known Malware Indicators",
        check: "IOC paths and Apple-named launch items",
        outcome,
        summary,
    });
}

fn add_known_ioc_finding(report: &mut Report, path: &Path) {
    push_finding(
        report,
        Finding {
            category: "Known IOC",
            severity: "critical",
            title: "Known malware indicator path present".to_owned(),
            detail: "Presence of this path is a review signal, not proof of infection.".to_owned(),
            path: Some(safe_text(&path.to_string_lossy(), MAX_DETAIL_CHARS)),
        },
        30,
    );
}

fn add_apple_masquerade_finding(report: &mut Report, plist: &Path, program: &str) {
    push_finding(
        report,
        Finding {
            category: "Known IOC",
            severity: "warning",
            title: "Apple-named launch item targets a non-Apple-signed program".to_owned(),
            detail: safe_text(
                &format!("Apple-masquerade target: {program}"),
                MAX_DETAIL_CHARS,
            ),
            path: Some(safe_text(&plist.to_string_lossy(), MAX_DETAIL_CHARS)),
        },
        12,
    );
}

fn push_finding(report: &mut Report, finding: Finding, penalty: u16) {
    report.score_penalty = report.score_penalty.saturating_add(penalty);
    if report.findings.len() < MAX_FINDINGS {
        report.findings.push(finding);
    } else {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
    }
}

fn safe_text(value: &str, maximum: usize) -> String {
    let normalized = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    super::limited_text(normalized.trim(), maximum.saturating_sub(1))
}
