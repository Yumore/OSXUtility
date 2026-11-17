use super::process::run_bounded_output;
use super::Report;
use regex::Regex;
use std::time::Duration;

const SECURITY: &str = "/usr/bin/security";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT_BYTES: u64 = 2 * 1024 * 1024;
const CERTIFICATE_RECORD: &str = r"(?i)Cert [0-9]+:";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let mut certificate_found = false;
    let scopes: &[&[&str]] = if unsafe { libc::geteuid() } == 0 {
        &[&["dump-trust-settings"], &["dump-trust-settings", "-d"]]
    } else {
        &[&["dump-trust-settings"]]
    };
    let matcher = Regex::new(CERTIFICATE_RECORD).expect("static trust-setting matcher is valid");

    for arguments in scopes {
        match run_bounded_output(SECURITY, arguments, COMMAND_TIMEOUT, MAX_OUTPUT_BYTES) {
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.lines().any(|line| matcher.is_match(line)) {
                    certificate_found = true;
                }
            }
            Err("the system command is unavailable") => incomplete(&mut report),
            Err(_) => incomplete(&mut report),
        }
    }

    if certificate_found {
        report.score_penalty = 12;
        report.other_findings = 1;
    }
    report
}

fn incomplete(report: &mut Report) {
    let note = "The Rust trust-settings query could not complete; certificate trust status may be incomplete.";
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
    report.truncated = true;
}
