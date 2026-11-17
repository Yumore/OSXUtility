use super::process::run_bounded_output;
use super::Report;
use std::time::Duration;

const DEFAULTS: &str = "/usr/bin/defaults";
const DOMAIN: &str = "/Library/Preferences/com.apple.SoftwareUpdate";
const KEYS: [&str; 2] = ["ConfigDataInstall", "CriticalUpdateInstall"];
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_OUTPUT_BYTES: u64 = 64 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let mut disabled = false;
    for key in KEYS {
        match run_bounded_output(
            DEFAULTS,
            &["read", DOMAIN, key],
            COMMAND_TIMEOUT,
            MAX_OUTPUT_BYTES,
        ) {
            Ok(output) => {
                if String::from_utf8_lossy(&output.stdout).trim_end_matches('\n') == "0" {
                    disabled = true;
                }
            }
            Err("the system command is unavailable") => {
                incomplete(&mut report);
            }
            Err(_) => incomplete(&mut report),
        }
    }

    if disabled {
        report.score_penalty = 12;
        report.other_findings = 1;
    }
    report
}

fn incomplete(report: &mut Report) {
    let note = "The Rust automatic security-update query could not complete; update status may be incomplete.";
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
    report.truncated = true;
}
