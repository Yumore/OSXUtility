use super::process::run_bounded_output;
use super::{Finding, Report};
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
            Ok(output) => {
                let output = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
                has_profile_marker |= PROFILE_MARKERS.iter().any(|marker| output.contains(marker));
            }
            Err("the system command is unavailable") => {}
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
            "A Rust configuration-profile query could not be completed; profile status may be incomplete."
                .to_owned(),
        );
        report.truncated = true;
    }
    report
}
