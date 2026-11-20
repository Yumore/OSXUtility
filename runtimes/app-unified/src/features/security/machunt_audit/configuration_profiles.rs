use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;
const PROFILE_MARKERS: [&str; 3] = ["attribute", "profileidentifier", "_computerlevel"];

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let mut has_profile_marker = false;
    let mut incomplete = false;
    for arguments in [["list", "-all"].as_slice(), ["show"].as_slice()] {
        match run_bounded_output(
            "/usr/bin/profiles",
            arguments,
            COMMAND_TIMEOUT,
            MAX_OUTPUT_BYTES,
        ) {
            Ok(query) => {
                let text = String::from_utf8_lossy(&query.stdout).to_ascii_lowercase();
                has_profile_marker |= PROFILE_MARKERS.iter().any(|marker| text.contains(marker));
                if !query.success {
                    incomplete = true;
                }
            }
            Err(_) => incomplete = true,
        }
    }

    if has_profile_marker {
        report.findings.push(Finding {
            category: "Configuration",
            severity: "warning",
            title: "Configuration profile(s) installed".to_owned(),
            detail: "Configuration profile data was detected. Review installed profiles and forced settings in System Settings."
                .to_owned(),
            path: None,
        });
        report.score_penalty = 12;
    }
    if incomplete {
        report.notes.push(
            "A configuration-profile query could not complete successfully; profile status is incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_profile_marker {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => "No configuration-profile markers were returned.",
        CheckOutcome::Finding => {
            "Configuration-profile data was detected; review installed profiles."
        }
        CheckOutcome::Incomplete => "Profile status could not be determined; see scan notes.",
    };
    report.check_statuses.push(CheckStatus {
        section: "Configuration Profiles",
        check: "Installed profiles (profiles)",
        outcome,
        summary,
    });
    report
}
