use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
use std::path::Path;
use std::time::{Duration, Instant};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_COMMAND_OUTPUT_BYTES: u64 = 256 * 1024;
const MAX_SCAN_TIME: Duration = Duration::from_secs(20);
const MAX_CRON_ENTRIES: usize = 1_000;

const CRON_DIRECTORIES: [&str; 2] = ["/usr/lib/cron/tabs", "/var/at/tabs"];

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let started = Instant::now();
    let mut checked_entries = 0_usize;
    let mut cron_incomplete = false;
    let mut cron_finding = false;

    match inspect_existing_path(
        &mut report,
        Path::new("/etc/crontab"),
        "Cron or at entry present",
        4,
    ) {
        Ok(found) => cron_finding |= found,
        Err(()) => {
            mark_incomplete(&mut report, "A cron or at path could not be inspected.");
            cron_incomplete = true;
        }
    }

    for directory in CRON_DIRECTORIES {
        if started.elapsed() >= MAX_SCAN_TIME {
            truncate(
                &mut report,
                "The Rust cron and at scan reached its time limit.",
            );
            cron_incomplete = true;
            break;
        }
        let path = Path::new(directory);
        match std::fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => {
                mark_incomplete(
                    &mut report,
                    "A cron or at directory could not be inspected.",
                );
                cron_incomplete = true;
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                mark_incomplete(
                    &mut report,
                    "A cron or at directory could not be inspected.",
                );
                cron_incomplete = true;
                continue;
            }
        }
        let entries = match std::fs::read_dir(path) {
            Ok(entries) => entries,
            Err(_) => {
                mark_incomplete(&mut report, "A cron or at directory could not be read.");
                cron_incomplete = true;
                continue;
            }
        };
        for entry in entries {
            if started.elapsed() >= MAX_SCAN_TIME {
                truncate(
                    &mut report,
                    "The Rust cron and at scan reached its time limit.",
                );
                cron_incomplete = true;
                break;
            }
            if checked_entries >= MAX_CRON_ENTRIES {
                truncate(
                    &mut report,
                    "The Rust cron and at scan reached its item limit.",
                );
                cron_incomplete = true;
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    mark_incomplete(
                        &mut report,
                        "A cron or at directory entry could not be read.",
                    );
                    cron_incomplete = true;
                    continue;
                }
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            checked_entries = checked_entries.saturating_add(1);
            match inspect_existing_path(&mut report, &entry.path(), "Cron or at entry present", 4) {
                Ok(found) => cron_finding |= found,
                Err(()) => {
                    mark_incomplete(&mut report, "A cron or at path could not be inspected.");
                    cron_incomplete = true;
                }
            }
        }
    }
    push_check_status(
        &mut report,
        "Cron and at entries",
        cron_incomplete,
        cron_finding,
        "No cron or at entries were found in the checked locations.",
        "Cron or at entries were found; review findings.",
    );

    let (root_hook_found, root_hook_incomplete) = check_login_hook(
        &mut report,
        "/var/root/Library/Preferences/com.apple.loginwindow",
        "LoginHook set (legacy, rarely legitimate)",
    );
    let (global_hook_found, global_hook_incomplete) = if unsafe { libc::geteuid() } == 0 {
        check_login_hook(
            &mut report,
            "/Library/Preferences/com.apple.loginwindow",
            "Global LoginHook set",
        )
    } else {
        mark_incomplete(
            &mut report,
            "The global LoginHook preference was skipped because this scan is not running as root.",
        );
        (false, true)
    };
    push_check_status(
        &mut report,
        "LoginHook preferences",
        root_hook_incomplete || global_hook_incomplete,
        root_hook_found || global_hook_found,
        "No LoginHook preferences were found in the checked locations.",
        "A LoginHook preference was found; review findings.",
    );

    check_emond_rules(&mut report);
    report
}

fn inspect_existing_path(
    report: &mut Report,
    path: &Path,
    title: &str,
    score_penalty: u16,
) -> Result<bool, ()> {
    match std::fs::metadata(path) {
        Ok(_) => {
            let display_path = safe_text(&path.display().to_string(), 1024);
            push_finding(
                report,
                "warning",
                title,
                &format!("Cron/at entry present: {display_path}"),
                Some(display_path),
                score_penalty,
            );
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(()),
    }
}

fn check_login_hook(report: &mut Report, preferences: &str, title: &str) -> (bool, bool) {
    let output = match run_bounded_output(
        "/usr/bin/defaults",
        &["read", preferences, "LoginHook"],
        COMMAND_TIMEOUT,
        MAX_COMMAND_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            mark_incomplete(report, "A LoginHook preference could not be read safely.");
            return (false, true);
        }
    };
    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let mut value = String::from_utf8_lossy(&output.stdout).into_owned();
    while value.ends_with('\n') {
        value.pop();
    }

    let missing_preference = String::from_utf8_lossy(&output.stderr)
        .to_ascii_lowercase()
        .contains("does not exist");
    let mut incomplete = !valid_utf8;
    if !output.success && !(value.is_empty() && missing_preference) {
        incomplete = true;
    }
    if incomplete {
        mark_incomplete(report, "A LoginHook preference could not be read safely.");
    }
    if value.is_empty() {
        return (false, incomplete);
    }

    let value = safe_text(&value, 1024);
    push_finding(
        report,
        "critical",
        title,
        &format!("{title}: {value}"),
        Some(safe_text(preferences, 1024)),
        30,
    );
    (true, incomplete)
}

fn check_emond_rules(report: &mut Report) {
    let directory = Path::new("/etc/emond.d/rules");
    let mut incomplete = false;
    match std::fs::metadata(directory) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            mark_incomplete(report, "The emond rule directory could not be inspected.");
            incomplete = true;
            push_check_status(
                report,
                "emond rules",
                incomplete,
                false,
                "No non-sample emond rules were found.",
                "Non-sample emond rules were found; review findings.",
            );
            return;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            push_check_status(
                report,
                "emond rules",
                false,
                false,
                "No non-sample emond rules were found.",
                "Non-sample emond rules were found; review findings.",
            );
            return;
        }
        Err(_) => {
            mark_incomplete(report, "The emond rule directory could not be inspected.");
            incomplete = true;
            push_check_status(
                report,
                "emond rules",
                incomplete,
                false,
                "No non-sample emond rules were found.",
                "Non-sample emond rules were found; review findings.",
            );
            return;
        }
    }

    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => {
            mark_incomplete(report, "The emond rule directory could not be read.");
            push_check_status(
                report,
                "emond rules",
                true,
                false,
                "No non-sample emond rules were found.",
                "Non-sample emond rules were found; review findings.",
            );
            return;
        }
    };
    let mut has_non_sample_rule = false;
    let mut examined = 0_usize;
    for entry in entries.take(MAX_CRON_ENTRIES.saturating_add(1)) {
        if examined >= MAX_CRON_ENTRIES {
            truncate(report, "The Rust emond rule check reached its item limit.");
            incomplete = true;
            break;
        }
        examined = examined.saturating_add(1);
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                mark_incomplete(report, "An emond rule directory entry could not be read.");
                incomplete = true;
                continue;
            }
        };
        if !entry.file_name().to_string_lossy().contains("SampleRules") {
            has_non_sample_rule = true;
            break;
        }
    }
    if has_non_sample_rule {
        push_finding(
            report,
            "warning",
            "Non-sample emond rules present",
            "Non-sample emond rules present in /etc/emond.d/rules — inspect",
            Some(directory.display().to_string()),
            4,
        );
    }
    push_check_status(
        report,
        "emond rules",
        incomplete,
        has_non_sample_rule,
        "No non-sample emond rules were found.",
        "Non-sample emond rules were found; review findings.",
    );
}

fn push_check_status(
    report: &mut Report,
    check: &'static str,
    incomplete: bool,
    finding: bool,
    clear_summary: &'static str,
    finding_summary: &'static str,
) {
    let (outcome, summary) = if incomplete {
        (
            CheckOutcome::Incomplete,
            "Coverage could not be completed; see scan notes.",
        )
    } else if finding {
        (CheckOutcome::Finding, finding_summary)
    } else {
        (CheckOutcome::Clear, clear_summary)
    };
    report.check_statuses.push(CheckStatus {
        section: "Persistence",
        check,
        outcome,
        summary,
    });
}

fn push_finding(
    report: &mut Report,
    severity: &'static str,
    title: &str,
    detail: &str,
    path: Option<String>,
    score_penalty: u16,
) {
    report.score_penalty = report.score_penalty.saturating_add(score_penalty);
    if report.findings.len() >= MAX_FINDINGS {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    report.findings.push(Finding {
        category: "Persistence",
        severity,
        title: super::limited_text(title, 256),
        detail: super::limited_text(&safe_text(detail, 1024), super::MAX_DETAIL_CHARS),
        path,
    });
}

fn safe_text(value: &str, maximum: usize) -> String {
    let value = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    super::limited_text(value.trim(), maximum)
}

fn mark_incomplete(report: &mut Report, note: &str) {
    report.truncated = true;
    push_note_once(report, note);
}

fn push_note_once(report: &mut Report, note: &str) {
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}

fn truncate(report: &mut Report, note: &str) {
    mark_incomplete(report, note);
}
