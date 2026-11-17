use super::process::run_bounded_output;
use super::{Finding, Report, MAX_FINDINGS};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let output = match run_bounded_output(
        "/usr/bin/sfltool",
        &["dumpbtm"],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    ) {
        Ok(output) => output.stdout,
        Err("the system command is unavailable") => return report,
        Err(_) => {
            report.notes.push(
                "The Rust registered background-item query could not complete within its safety limits."
                    .to_owned(),
            );
            report.truncated = true;
            return report;
        }
    };

    let output = String::from_utf8_lossy(&output);
    for line in output.lines() {
        let Some(name) = line.trim_start().strip_prefix("Name:") else {
            continue;
        };
        let name = safe_name(name);
        if name.is_empty() {
            continue;
        }
        report.score_penalty = report.score_penalty.saturating_add(1);
        if report.findings.len() >= MAX_FINDINGS {
            report.other_findings = report.other_findings.saturating_add(1);
            report.truncated = true;
            continue;
        }
        report.findings.push(Finding {
            category: "Startup item",
            severity: "info",
            title: super::limited_text(&name, 256),
            detail: "Registered macOS background item. Review its publisher and status in System Settings → General → Login Items."
                .to_owned(),
            path: None,
        });
    }
    report
}

fn safe_name(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
