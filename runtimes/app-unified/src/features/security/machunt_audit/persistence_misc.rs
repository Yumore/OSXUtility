use super::process::run_bounded_output;
use super::{Finding, Report, MAX_FINDINGS};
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

    push_existing_path(
        &mut report,
        Path::new("/etc/crontab"),
        "Cron or at entry present",
        4,
    );
    for directory in CRON_DIRECTORIES {
        if started.elapsed() >= MAX_SCAN_TIME {
            truncate(
                &mut report,
                "The Rust cron and at scan reached its time limit.",
            );
            break;
        }
        let path = Path::new(directory);
        if !std::fs::metadata(path).is_ok_and(|metadata| metadata.is_dir()) {
            continue;
        }
        let entries = match std::fs::read_dir(path) {
            Ok(entries) => entries,
            Err(_) => {
                push_note_once(&mut report, "A cron or at directory could not be read.");
                continue;
            }
        };
        for entry in entries {
            if started.elapsed() >= MAX_SCAN_TIME {
                truncate(
                    &mut report,
                    "The Rust cron and at scan reached its time limit.",
                );
                break;
            }
            if checked_entries >= MAX_CRON_ENTRIES {
                truncate(
                    &mut report,
                    "The Rust cron and at scan reached its item limit.",
                );
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    push_note_once(
                        &mut report,
                        "A cron or at directory entry could not be read.",
                    );
                    continue;
                }
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            checked_entries = checked_entries.saturating_add(1);
            push_existing_path(&mut report, &entry.path(), "Cron or at entry present", 4);
        }
    }

    check_login_hook(
        &mut report,
        "/var/root/Library/Preferences/com.apple.loginwindow",
        "LoginHook set (legacy, rarely legitimate)",
    );
    if unsafe { libc::geteuid() } == 0 {
        check_login_hook(
            &mut report,
            "/Library/Preferences/com.apple.loginwindow",
            "Global LoginHook set",
        );
    }
    check_emond_rules(&mut report);
    report
}

fn push_existing_path(report: &mut Report, path: &Path, title: &str, score_penalty: u16) {
    if std::fs::metadata(path).is_ok() {
        let display_path = safe_text(&path.display().to_string(), 1024);
        push_finding(
            report,
            "warning",
            title,
            &format!("Cron/at entry present: {display_path}"),
            Some(display_path),
            score_penalty,
        );
    }
}

fn check_login_hook(report: &mut Report, preferences: &str, title: &str) {
    let output = match run_bounded_output(
        "/usr/bin/defaults",
        &["read", preferences, "LoginHook"],
        COMMAND_TIMEOUT,
        MAX_COMMAND_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err("the system command is unavailable") => return,
        Err(_) => {
            push_note_once(report, "A LoginHook preference could not be read safely.");
            return;
        }
    };
    let mut value = String::from_utf8_lossy(&output.stdout).into_owned();
    while value.ends_with('\n') {
        value.pop();
    }
    if value.is_empty() {
        return;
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
}

fn check_emond_rules(report: &mut Report) {
    let directory = Path::new("/etc/emond.d/rules");
    if !std::fs::metadata(directory).is_ok_and(|metadata| metadata.is_dir()) {
        return;
    }
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut has_non_sample_rule = false;
    let mut examined = 0_usize;
    for entry in entries.take(MAX_CRON_ENTRIES.saturating_add(1)) {
        if examined >= MAX_CRON_ENTRIES {
            truncate(report, "The Rust emond rule check reached its item limit.");
            break;
        }
        examined = examined.saturating_add(1);
        let Ok(entry) = entry else {
            push_note_once(report, "An emond rule directory entry could not be read.");
            continue;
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

fn push_note_once(report: &mut Report, note: &str) {
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}

fn truncate(report: &mut Report, note: &str) {
    report.truncated = true;
    push_note_once(report, note);
}
