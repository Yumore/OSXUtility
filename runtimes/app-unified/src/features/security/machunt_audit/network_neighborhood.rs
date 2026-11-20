use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Report};
use regex::Regex;
use std::collections::HashMap;
use std::time::Duration;

const ARP: &str = "arp";
const ROUTE: &str = "route";
const IP_CONFIG: &str = "ipconfig";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const INFO_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;
const MAX_INFO_OUTPUT_BYTES: u64 = 256 * 1024;
const MAX_DISPLAY_ROWS: usize = 40;
const MAX_DISPLAY_LINE_CHARS: usize = 384;
const MAX_DISPLAY_VALUE_CHARS: usize = 128;
const MAC_ADDRESS: &str = r"([0-9a-f]{1,2}:){5}[0-9a-f]{1,2}";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let gateway_incomplete = scan_default_gateway(&mut report);
    push_check_status(
        &mut report,
        "Default gateway",
        gateway_incomplete,
        false,
        "The gateway query completed; see scan notes for available details.",
    );
    let wifi_incomplete = scan_wifi_network(&mut report);
    push_check_status(
        &mut report,
        "Wi-Fi network",
        wifi_incomplete,
        false,
        "The Wi-Fi query completed; see scan notes for available details.",
    );

    let output = match run_bounded_output(ARP, &["-an"], COMMAND_TIMEOUT, MAX_OUTPUT_BYTES) {
        Ok(output) => output,
        Err(_) => {
            mark_incomplete(
                &mut report,
                "The ARP-neighbor query failed or was incomplete; results may be incomplete.",
            );
            push_check_status(
                &mut report,
                "ARP duplicate MACs",
                true,
                false,
                "No duplicate MAC addresses were found in the checked ARP table.",
            );
            return report;
        }
    };

    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let text = String::from_utf8_lossy(&output.stdout);
    append_arp_neighbors(&mut report, &text);

    let matcher = Regex::new(MAC_ADDRESS).expect("static ARP address matcher is valid");
    let has_recognized_address = matcher.is_match(&text);
    let mut addresses = HashMap::<String, usize>::new();
    for address in matcher.find_iter(&text) {
        let count = addresses.entry(address.as_str().to_owned()).or_default();
        *count = count.saturating_add(1);
    }
    let mut duplicate_addresses: Vec<String> = addresses
        .iter()
        .filter(|(_, count)| **count > 1)
        .map(|(address, _)| address.clone())
        .collect();
    duplicate_addresses.sort_unstable();
    if !duplicate_addresses.is_empty() {
        report.score_penalty = 4;
        report.other_findings = 1;
        report.notes.push(format!(
            "Same MAC appears for multiple IPs: {}",
            duplicate_addresses
                .iter()
                .take(MAX_DISPLAY_ROWS)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
        if duplicate_addresses.len() > MAX_DISPLAY_ROWS {
            report.notes.push(
                "The duplicate-MAC list reached a display limit; results may be incomplete."
                    .to_owned(),
            );
        }
    }
    let arp_incomplete =
        !output.success || !valid_utf8 || (!text.trim().is_empty() && !has_recognized_address);
    if !output.success {
        mark_incomplete(
            &mut report,
            "The ARP-neighbor query failed or was incomplete; results may be incomplete.",
        );
    }
    if !valid_utf8 {
        mark_incomplete(
            &mut report,
            "The ARP-neighbor query returned non-UTF-8 output; results may be incomplete.",
        );
    }
    if !text.trim().is_empty() && !has_recognized_address {
        mark_incomplete(
            &mut report,
            "The ARP-neighbor query returned no recognizable hardware addresses.",
        );
    }
    push_check_status(
        &mut report,
        "ARP duplicate MACs",
        arp_incomplete,
        !duplicate_addresses.is_empty(),
        "No duplicate MAC addresses were found in the checked ARP table.",
    );
    report
}

fn scan_default_gateway(report: &mut Report) -> bool {
    let output = match run_bounded_output(
        ROUTE,
        &["-n", "get", "default"],
        INFO_COMMAND_TIMEOUT,
        MAX_INFO_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            mark_incomplete(
                report,
                "The default-gateway query was unavailable or incomplete.",
            );
            return true;
        }
    };
    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let text = String::from_utf8_lossy(&output.stdout);
    let gateway = text.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        (fields.next() == Some("gateway:"))
            .then(|| fields.next())
            .flatten()
    });
    if let Some(gateway) = gateway {
        let (gateway, truncated) = sanitize_value(gateway, MAX_DISPLAY_VALUE_CHARS);
        if !gateway.is_empty() {
            report.notes.push(format!("Default gateway: {gateway}"));
        }
        if truncated {
            report
                .notes
                .push("The default-gateway value reached a display limit.".to_owned());
        }
    } else if output.success {
        report
            .notes
            .push("No default gateway was reported.".to_owned());
    }
    let incomplete = !output.success || !valid_utf8;
    if !output.success {
        mark_incomplete(
            report,
            "The default-gateway query was unavailable or incomplete.",
        );
    }
    if !valid_utf8 {
        mark_incomplete(
            report,
            "The default-gateway query returned non-UTF-8 output.",
        );
    }
    incomplete
}

fn scan_wifi_network(report: &mut Report) -> bool {
    let output = match run_bounded_output(
        IP_CONFIG,
        &["getsummary", "en0"],
        INFO_COMMAND_TIMEOUT,
        MAX_INFO_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            mark_incomplete(
                report,
                "The Wi-Fi network query was unavailable or incomplete.",
            );
            return true;
        }
    };
    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let text = String::from_utf8_lossy(&output.stdout);
    let ssid = text
        .lines()
        .find_map(|line| line.split_once(" SSID : ").map(|(_, value)| value.trim()));
    if let Some(ssid) = ssid.filter(|ssid| !ssid.is_empty()) {
        let (ssid, truncated) = sanitize_value(ssid, MAX_DISPLAY_VALUE_CHARS);
        if !ssid.is_empty() {
            report
                .notes
                .push(format!("Current Wi-Fi network (en0): {ssid}"));
        }
        if truncated {
            report
                .notes
                .push("The Wi-Fi network name reached a display limit.".to_owned());
        }
    } else if output.success {
        report
            .notes
            .push("No Wi-Fi network name was reported for en0.".to_owned());
    }
    let incomplete = !output.success || !valid_utf8;
    if !output.success {
        mark_incomplete(
            report,
            "The Wi-Fi network query was unavailable or incomplete.",
        );
    }
    if !valid_utf8 {
        mark_incomplete(report, "The Wi-Fi network query returned non-UTF-8 output.");
    }
    incomplete
}

fn append_arp_neighbors(report: &mut Report, output: &str) {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        report
            .notes
            .push("No ARP neighbors were reported.".to_owned());
        return;
    }

    let mut rows = Vec::with_capacity(lines.len().min(MAX_DISPLAY_ROWS));
    let mut truncated = lines.len() > MAX_DISPLAY_ROWS;
    for line in lines.iter().take(MAX_DISPLAY_ROWS) {
        let (line, line_truncated) = sanitize_value(line, MAX_DISPLAY_LINE_CHARS);
        truncated |= line_truncated;
        if !line.is_empty() {
            rows.push(line);
        }
    }
    if !rows.is_empty() {
        report
            .notes
            .push(format!("ARP neighbors: {}", rows.join(" · ")));
    }
    if truncated {
        report.notes.push(
            "The ARP-neighbor inventory reached a display limit; results may be incomplete."
                .to_owned(),
        );
    }
}

fn sanitize_value(value: &str, max_chars: usize) -> (String, bool) {
    let mut sanitized = String::with_capacity(value.len().min(max_chars));
    let mut characters = value
        .chars()
        .filter(|character| !character.is_control())
        .peekable();
    for character in characters.by_ref().take(max_chars) {
        sanitized.push(character);
    }
    (sanitized, characters.next().is_some())
}

fn push_check_status(
    report: &mut Report,
    check: &'static str,
    incomplete: bool,
    finding: bool,
    clear_summary: &'static str,
) {
    let (outcome, summary) = if incomplete {
        (
            CheckOutcome::Incomplete,
            "Coverage could not be completed; see scan notes.",
        )
    } else if finding {
        (
            CheckOutcome::Finding,
            "Repeated MAC addresses were reported; review the scan notes.",
        )
    } else {
        (CheckOutcome::Clear, clear_summary)
    };
    report.check_statuses.push(CheckStatus {
        section: "Network Neighborhood",
        check,
        outcome,
        summary,
    });
}

fn mark_incomplete(report: &mut Report, note: &str) {
    report.truncated = true;
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}
