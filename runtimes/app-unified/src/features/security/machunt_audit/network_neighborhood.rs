use super::process::run_bounded_output;
use super::Report;
use regex::Regex;
use std::collections::HashMap;
use std::time::Duration;

const ARP: &str = "arp";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;
const MAC_ADDRESS: &str = r"([0-9a-f]{1,2}:){5}[0-9a-f]{1,2}";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let output = match run_bounded_output(ARP, &["-an"], COMMAND_TIMEOUT, MAX_OUTPUT_BYTES) {
        Ok(output) => output.stdout,
        Err("the system command is unavailable") => return report,
        Err(_) => {
            report.notes.push(
                "The Rust ARP-neighbor query could not complete; duplicate-MAC status may be incomplete."
                    .to_owned(),
            );
            report.truncated = true;
            return report;
        }
    };

    let matcher = Regex::new(MAC_ADDRESS).expect("static ARP address matcher is valid");
    let mut addresses = HashMap::<String, usize>::new();
    for address in matcher.find_iter(&String::from_utf8_lossy(&output)) {
        let count = addresses.entry(address.as_str().to_owned()).or_default();
        *count = count.saturating_add(1);
    }
    if addresses.values().any(|count| *count > 1) {
        report.score_penalty = 4;
        report.other_findings = 1;
    }
    report
}
