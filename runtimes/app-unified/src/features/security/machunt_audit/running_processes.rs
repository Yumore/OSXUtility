use super::process::run_bounded_output;
use super::{limited_text, CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
use std::path::Path;
use std::time::{Duration, Instant};

const PROCESS_LIST_TIMEOUT: Duration = Duration::from_secs(8);
const SIGNATURE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PROCESS_LIST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SIGNATURE_OUTPUT_BYTES: u64 = 128 * 1024;
const MAX_PROCESSES: usize = 1_000;
const MAX_SCAN_TIME: Duration = Duration::from_secs(45);

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let process_output = match run_bounded_output(
        "/bin/ps",
        &["-axo", "pid=,user=,comm="],
        PROCESS_LIST_TIMEOUT,
        MAX_PROCESS_LIST_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            report.notes.push(
                "The Rust running-process query could not complete; process status may be incomplete."
                    .to_owned(),
            );
            report.truncated = true;
            push_check_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
    };

    let mut incomplete = !process_output.success;
    if !process_output.success {
        report.notes.push(
            "The Rust running-process query returned an error; available process rows were retained."
                .to_owned(),
        );
    }
    if std::str::from_utf8(&process_output.stdout).is_err() {
        incomplete = true;
        report.notes.push(
            "The Rust running-process query returned non-UTF-8 output; some process metadata may be unreadable."
                .to_owned(),
        );
    }
    let process_text = String::from_utf8_lossy(&process_output.stdout).into_owned();
    let started = Instant::now();
    let mut checked_processes = 0usize;
    let mut signature_query_incomplete = false;
    let mut malformed_process_row = false;
    for line in process_text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let Some((pid, user, executable)) = parse_process_line(line) else {
            malformed_process_row = true;
            continue;
        };
        if !executable.starts_with('/') {
            continue;
        }
        let executable_path = Path::new(executable);
        if !executable_path.is_file() || is_system_path(executable) {
            continue;
        }
        if checked_processes >= MAX_PROCESSES {
            report.notes.push(
                "The Rust running-process query reached its 1,000-process safety limit.".to_owned(),
            );
            report.truncated = true;
            break;
        }
        checked_processes += 1;

        let remaining = MAX_SCAN_TIME.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            if is_suspicious_path(executable) {
                push_path_finding(&mut report, pid, user, executable);
            }
            report.notes.push(
                "The Rust running-process signature scan reached its 45-second safety limit."
                    .to_owned(),
            );
            report.truncated = true;
            break;
        }
        match signature_status(executable, remaining.min(SIGNATURE_TIMEOUT)) {
            Ok(status) if matches!(status.as_str(), "unsigned" | "adhoc" | "invalid") => {
                push_finding(
                    &mut report,
                    format!("pid {pid} ({user}): {executable}  [{status}]"),
                );
            }
            Ok(_) => {}
            Err(_) => signature_query_incomplete = true,
        }

        if is_suspicious_path(executable) {
            push_path_finding(&mut report, pid, user, executable);
        }
    }
    if malformed_process_row {
        incomplete = true;
        report.notes.push(
            "Some running-process rows could not be parsed; process coverage may be incomplete."
                .to_owned(),
        );
    }
    if signature_query_incomplete {
        report.notes.push(
            "Some Rust code-signature queries could not complete within their safety limits; process status may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
        incomplete = true;
    }
    incomplete |= report.truncated;
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if report.findings.is_empty() {
        CheckOutcome::Clear
    } else {
        CheckOutcome::Finding
    };
    push_check_status(&mut report, outcome);
    report
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "Running-process checks completed with no review findings.",
        CheckOutcome::Finding => {
            "Running processes need review; see the suspicious process findings."
        }
        CheckOutcome::Incomplete => {
            "Running-process coverage is incomplete; see scan notes and retained findings."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Running Processes",
        check: "Live process signatures",
        outcome,
        summary,
    });
}

fn signature_status(executable: &str, timeout: Duration) -> Result<String, ()> {
    let output = run_bounded_output(
        "/usr/bin/codesign",
        &["-dvv", executable],
        timeout,
        MAX_SIGNATURE_OUTPUT_BYTES,
    )
    .map_err(|_| ())?;
    let mut details = String::from_utf8_lossy(&output.stdout).into_owned();
    details.push_str(&String::from_utf8_lossy(&output.stderr));
    if details.contains("Authority=Apple") {
        Ok("apple".to_owned())
    } else if details.contains("Authority=Developer ID") {
        Ok("devid".to_owned())
    } else if details.contains("Signature=adhoc") {
        Ok("adhoc".to_owned())
    } else if details
        .to_ascii_lowercase()
        .contains("code object is not signed")
    {
        Ok("unsigned".to_owned())
    } else {
        Ok("invalid".to_owned())
    }
}

fn parse_process_line(line: &str) -> Option<(&str, &str, &str)> {
    let (pid, remainder) = take_field(line)?;
    let (user, executable) = take_field(remainder)?;
    let executable = executable.trim_start();
    (!executable.is_empty()).then_some((pid, user, executable))
}

fn take_field(value: &str) -> Option<(&str, &str)> {
    let value = value.trim_start();
    let end = value.find(char::is_whitespace)?;
    Some((&value[..end], &value[end..]))
}

fn is_system_path(executable: &str) -> bool {
    [
        "/System/",
        "/usr/lib/",
        "/usr/libexec/",
        "/usr/sbin/",
        "/usr/bin/",
    ]
    .iter()
    .any(|prefix| executable.starts_with(prefix))
}

fn is_suspicious_path(executable: &str) -> bool {
    ["/tmp/", "/private/tmp/", "/var/tmp/", "/Users/Shared/"]
        .iter()
        .any(|prefix| executable.starts_with(prefix))
        || executable.contains("/.Trash/")
}

fn push_finding(report: &mut Report, message: String) {
    report.score_penalty = report.score_penalty.saturating_add(12);
    if report.findings.len() >= MAX_FINDINGS {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    report.findings.push(Finding {
        category: "Rootkit",
        severity: "warning",
        title: "Suspicious running process".to_owned(),
        detail: limited_text(&safe_text(&message), 512),
        path: None,
    });
}

fn push_path_finding(report: &mut Report, pid: &str, user: &str, executable: &str) {
    push_finding(
        report,
        format!("pid {pid} ({user}) runs from temp/shared: {executable}"),
    );
}

fn safe_text(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}
