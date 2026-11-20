use super::process::run_bounded_stdout_draining;
use super::{Finding, Report};
use std::ffi::OsStr;
use std::time::Duration;

const LOG_EXECUTABLE: &str = "/usr/bin/log";
const LOG_PREDICATE: &str = "process == \"osascript\" OR eventMessage CONTAINS \"/tmp/\" OR eventMessage CONTAINS \"curl \" OR eventMessage CONTAINS \"base64 -d\"";
const LOG_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_LOG_OUTPUT_BYTES: usize = 1024 * 1024;
const MAX_MATCHED_LINES: usize = 40;
const MAX_MATCHED_LINE_CHARS: usize = 512;

pub(super) fn scan() -> Report {
    let mut report = Report {
        deep_log_requested: true,
        ..Report::default()
    };
    let arguments = [
        OsStr::new("show"),
        OsStr::new("--style"),
        OsStr::new("syslog"),
        OsStr::new("--last"),
        OsStr::new("12h"),
        OsStr::new("--predicate"),
        OsStr::new(LOG_PREDICATE),
    ];
    let output = match run_bounded_stdout_draining(
        LOG_EXECUTABLE,
        &arguments,
        LOG_TIMEOUT,
        MAX_LOG_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            report.deep_log_incomplete = true;
            report
                .notes
                .push("The unified-log query is unavailable; deep results are incomplete.".into());
            return report;
        }
    };

    if output.timed_out {
        report.deep_log_incomplete = true;
        report.notes.push(
            "The unified-log query reached its 30-second limit; deep results are incomplete."
                .into(),
        );
    }
    if output.truncated {
        report.deep_log_incomplete = true;
        report.notes.push(
            "The unified-log output reached the 1 MiB limit; deep results are incomplete.".into(),
        );
    }
    if !output.success && !output.timed_out {
        report.deep_log_incomplete = true;
        report
            .notes
            .push("The unified-log query returned an error; deep results are incomplete.".into());
    }

    let output_text = String::from_utf8_lossy(&output.stdout);
    let mut matched_lines = Vec::new();
    let mut additional_matches = false;
    for line in output_text.lines() {
        if !is_suspicious_candidate(line) {
            continue;
        }
        if matched_lines.len() >= MAX_MATCHED_LINES {
            additional_matches = true;
            break;
        }
        matched_lines.push(sanitize_line(line));
    }

    if additional_matches {
        report.deep_log_incomplete = true;
        report
            .notes
            .push("Only the first 40 matching unified-log lines are shown.".into());
    }
    if matched_lines.is_empty() {
        if !report.deep_log_incomplete {
            report.notes.push(
                "No obviously suspicious unified-log lines were found in the last 12 hours.".into(),
            );
        }
        return report;
    }

    report.score_penalty = 4;
    report.findings.push(Finding {
        category: "Unified log",
        severity: "info",
        title: "Potentially suspicious recent log activity".to_owned(),
        detail: matched_lines.join("\n"),
        path: None,
    });
    report
}

fn is_suspicious_candidate(line: &str) -> bool {
    let normalized = line.to_ascii_lowercase();
    if [
        "com.apple",
        "/System/",
        "machunt",
        "--predicate",
        "--style syslog",
        "eventMessage CONTAINS",
        "log show",
    ]
    .iter()
    .any(|excluded| line.contains(excluded))
    {
        return false;
    }

    normalized.contains("/tmp/")
        || normalized.contains("/var/tmp/")
        || normalized.contains("/users/shared/")
        || osascript_shell_activity(&normalized)
        || curl_piped_to_shell(&normalized)
        || base64_decode_command(&normalized)
}

fn osascript_shell_activity(line: &str) -> bool {
    line.split_once("osascript")
        .map(|(_, after_osascript)| {
            ["do shell", "curl", "http"]
                .iter()
                .any(|pattern| after_osascript.contains(pattern))
        })
        .unwrap_or(false)
}

fn curl_piped_to_shell(line: &str) -> bool {
    let Some((_, after_curl)) = line.split_once("curl") else {
        return false;
    };
    after_curl
        .split_once('|')
        .map(|(_, after_pipe)| {
            let command = after_pipe.trim_start();
            command.starts_with("sh") || command.starts_with("bash")
        })
        .unwrap_or(false)
}

fn base64_decode_command(line: &str) -> bool {
    let Some((_, after_base64)) = line.split_once("base64") else {
        return false;
    };
    let trimmed = after_base64.trim_start();
    trimmed.len() < after_base64.len() && trimmed.contains("-d")
}

fn sanitize_line(line: &str) -> String {
    let sanitized = line
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    super::limited_text(&sanitized, MAX_MATCHED_LINE_CHARS - 1)
}
