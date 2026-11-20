use super::process::run_bounded_output;
use super::{limited_text, CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    scan_kernel_extensions(&mut report);
    scan_system_extensions(&mut report);
    report
}

fn scan_kernel_extensions(report: &mut Report) {
    let mut incomplete = false;
    let mut has_finding = false;
    if let Some((output, success)) = command_output(report, "/usr/sbin/kextstat", &[]) {
        if !success {
            note_incomplete(
                report,
                "kextstat returned an error; kernel-extension status is incomplete.",
            );
            incomplete = true;
        }

        let lines = output.lines().collect::<Vec<_>>();
        let mut third_party_lines = lines
            .iter()
            .copied()
            .filter(|line| !line.to_ascii_lowercase().contains("com.apple") && !line.is_empty());
        let has_header = third_party_lines.next().is_some_and(is_kext_header);
        if !has_header {
            note_incomplete(report, "kextstat output did not contain its expected table header; kernel-extension status is incomplete.");
            incomplete = true;
        }

        for line in third_party_lines {
            has_finding = true;
            push_finding(
                report,
                format!("Third-party kernel extension loaded: {}", safe_line(line)),
            );
        }
    } else {
        incomplete = true;
    }

    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_finding {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => {
            "No third-party kernel extensions were listed; macOS may restrict visibility."
        }
        CheckOutcome::Finding => {
            "Third-party kernel extensions were listed; review their findings."
        }
        CheckOutcome::Incomplete => {
            "Kernel-extension status could not be determined; see scan notes."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Kernel & System Extensions",
        check: "Third-party kernel extensions (kextstat)",
        outcome,
        summary,
    });
}

fn scan_system_extensions(report: &mut Report) {
    let mut incomplete = false;
    let mut has_finding = false;
    if let Some((output, success)) =
        command_output(report, "/usr/bin/systemextensionsctl", &["list"])
    {
        if !success {
            note_incomplete(
                report,
                "systemextensionsctl returned an error; system-extension status is incomplete.",
            );
            incomplete = true;
        }
        if output.trim().is_empty() {
            note_incomplete(
                report,
                "systemextensionsctl returned no list output; system-extension status is incomplete.",
            );
            incomplete = true;
        }

        for line in output.lines().filter(|line| {
            let line = line.to_ascii_lowercase();
            (line.contains("enabled") || line.contains("activated"))
                && !line.contains("com.apple")
                && !line.contains("teamid")
        }) {
            has_finding = true;
            push_finding(
                report,
                format!(
                    "Active third-party system extension requires review: {}",
                    safe_line(line)
                ),
            );
        }
    } else {
        incomplete = true;
    }

    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_finding {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => "No active third-party system extensions were listed.",
        CheckOutcome::Finding => {
            "Active third-party system extensions were listed; review their findings."
        }
        CheckOutcome::Incomplete => {
            "System-extension status could not be determined; see scan notes."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Kernel & System Extensions",
        check: "Active system extensions (systemextensionsctl)",
        outcome,
        summary,
    });
}

fn command_output(
    report: &mut Report,
    executable: &str,
    arguments: &[&str],
) -> Option<(String, bool)> {
    match run_bounded_output(executable, arguments, COMMAND_TIMEOUT, MAX_OUTPUT_BYTES) {
        Ok(output) => Some((
            String::from_utf8_lossy(&output.stdout).into_owned(),
            output.success,
        )),
        Err(reason) => {
            note_incomplete(
                report,
                &format!(
                    "A Rust extension query using {} could not complete: {reason}.",
                    executable.rsplit('/').next().unwrap_or(executable)
                ),
            );
            None
        }
    }
}

fn note_incomplete(report: &mut Report, message: &str) {
    if !report.notes.iter().any(|existing| existing == message) {
        report.notes.push(message.to_owned());
    }
    report.truncated = true;
}

fn is_kext_header(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    line.contains("index")
        && line.contains("refs")
        && line.contains("name")
        && line.contains("uuid")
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
