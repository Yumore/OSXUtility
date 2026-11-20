use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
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
        Ok(output) if output.success => output.stdout,
        Ok(_) => {
            report
                .notes
                .push("The registered background-item query returned an error.".to_owned());
            push_check_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
        Err(reason) => {
            report.notes.push(format!(
                "The registered background-item query could not complete: {reason}."
            ));
            if reason != "the system command is unavailable" {
                report.truncated = true;
            }
            push_check_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
    };

    if output.is_empty() {
        push_check_status(&mut report, CheckOutcome::Clear);
        return report;
    }

    let output = match String::from_utf8(output) {
        Ok(output) => output,
        Err(_) => {
            report
                .notes
                .push("The registered background-item query returned non-UTF-8 output.".to_owned());
            push_check_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
    };
    let mut has_named_item = false;
    for line in output.lines() {
        let Some(name) = line.trim_start().strip_prefix("Name:") else {
            continue;
        };
        let name = safe_name(name);
        if name.is_empty() {
            continue;
        }
        has_named_item = true;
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

    if has_named_item {
        push_check_status(&mut report, CheckOutcome::Finding);
    } else {
        report.notes.push(
            "The registered background-item query returned output without recognized item names."
                .to_owned(),
        );
        push_check_status(&mut report, CheckOutcome::Incomplete);
    }
    report
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "No registered background items returned.",
        CheckOutcome::Finding => {
            "Registered background items were returned; review their findings."
        }
        CheckOutcome::Incomplete => "Status could not be determined; see scan notes.",
    };
    report.check_statuses.push(CheckStatus {
        section: "Background Items",
        check: "Registered background items (sfltool)",
        outcome,
        summary,
    });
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
