use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Report};
use std::time::Duration;

const DEFAULTS: &str = "/usr/bin/defaults";
const DOMAIN: &str = "/Library/Preferences/com.apple.SoftwareUpdate";
const KEYS: [&str; 2] = ["ConfigDataInstall", "CriticalUpdateInstall"];
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_OUTPUT_BYTES: u64 = 64 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let mut disabled = false;
    let mut incomplete = false;
    for key in KEYS {
        match run_bounded_output(
            DEFAULTS,
            &["read", DOMAIN, key],
            COMMAND_TIMEOUT,
            MAX_OUTPUT_BYTES,
        ) {
            Ok(output) => {
                if !output.success {
                    incomplete = true;
                }
                match std::str::from_utf8(&output.stdout).map(str::trim) {
                    Ok("0") => disabled = true,
                    Ok("1") => {}
                    _ => incomplete = true,
                }
            }
            Err(_) => incomplete = true,
        }
    }

    if disabled {
        report.score_penalty = 12;
        report.other_findings = 1;
    }
    if incomplete {
        incomplete_note(&mut report);
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if disabled {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => "Automatic security-data and critical updates are enabled.",
        CheckOutcome::Finding => "Automatic security-data or critical updates are disabled.",
        CheckOutcome::Incomplete => {
            "One or more update settings could not be determined; see scan notes."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Software Updates",
        check: "Automatic security-data and critical updates",
        outcome,
        summary,
    });
    report
}

fn incomplete_note(report: &mut Report) {
    let note = "The Rust automatic security-update query could not determine both settings successfully; update status is incomplete.";
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
    report.truncated = true;
}
