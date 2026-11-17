use super::process::run_bounded_output;
use super::{limited_text, Finding, Report, MAX_FINDINGS};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    if let Some(output) = command_output(&mut report, "/usr/sbin/kextstat", &[]) {
        let mut third_party_lines = output
            .lines()
            .filter(|line| !line.to_ascii_lowercase().contains("com.apple"));
        let _header = third_party_lines.next();
        for line in third_party_lines {
            if line.is_empty() {
                continue;
            }
            push_finding(
                &mut report,
                format!("Third-party kernel extension loaded: {}", safe_line(line)),
            );
        }
    }

    if let Some(output) = command_output(&mut report, "/usr/bin/systemextensionsctl", &["list"]) {
        for line in output.lines().filter(|line| {
            let line = line.to_ascii_lowercase();
            (line.contains("enabled") || line.contains("activated"))
                && !line.contains("com.apple")
                && !line.contains("teamid")
        }) {
            push_finding(
                &mut report,
                format!(
                    "Active third-party system extension requires review: {}",
                    safe_line(line)
                ),
            );
        }
    }
    report
}

fn command_output(report: &mut Report, executable: &str, arguments: &[&str]) -> Option<String> {
    match run_bounded_output(executable, arguments, COMMAND_TIMEOUT, MAX_OUTPUT_BYTES) {
        Ok(output) => Some(String::from_utf8_lossy(&output.stdout).into_owned()),
        Err("the system command is unavailable") => None,
        Err(_) => {
            report.notes.push(format!(
                "A Rust extension query using {} could not be completed; extension status may be incomplete.",
                executable.rsplit('/').next().unwrap_or(executable)
            ));
            report.truncated = true;
            None
        }
    }
}

fn push_finding(report: &mut Report, message: String) {
    report.score_penalty = report.score_penalty.saturating_add(4);
    if report.findings.len() >= MAX_FINDINGS {
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    report.findings.push(Finding {
        category: "Driver",
        severity: "warning",
        title: "Third-party kernel or system extension".to_owned(),
        detail: limited_text(&message, 512),
        path: None,
    });
}

fn safe_line(line: &str) -> String {
    line.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
}
