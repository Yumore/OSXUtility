use super::process::run_bounded_output;
use super::{limited_text, Report};
use std::collections::BTreeSet;
use std::time::Duration;

const SCUTIL: &str = "/usr/sbin/scutil";
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;
const MAX_ROWS: usize = 24;
const MAX_ROW_CHARS: usize = 256;
const MAX_NOTE_CHARS: usize = 8192;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    append_dns_servers(&mut report);
    append_proxy_settings(&mut report);
    report
}

fn append_dns_servers(report: &mut Report) {
    let output = match query_scutil(&["--dns"]) {
        Ok(output) => output,
        Err(()) => {
            report.notes.push(
                "The DNS server query failed or was incomplete; results may be incomplete."
                    .to_owned(),
            );
            return;
        }
    };

    let output_text = String::from_utf8_lossy(&output);
    let mut rows = BTreeSet::new();
    let mut capped = false;
    for line in output_text.lines() {
        if !line.contains("nameserver[") {
            continue;
        }
        let (row, row_capped) = safe_row(line);
        capped |= row_capped;
        if rows.contains(&row) {
            continue;
        }
        if rows.len() >= MAX_ROWS {
            capped = true;
            break;
        }
        rows.insert(row);
    }

    if rows.is_empty() {
        report
            .notes
            .push("No DNS nameserver rows were reported.".to_owned());
    } else {
        report.notes.push(limited_text(
            &format!(
                "Configured DNS servers: {}",
                rows.into_iter().collect::<Vec<_>>().join("; ")
            ),
            MAX_NOTE_CHARS,
        ));
    }
    if capped {
        report.notes.push(
            "The DNS server inventory reached a display limit; results may be incomplete."
                .to_owned(),
        );
    }
}

fn append_proxy_settings(report: &mut Report) {
    let output = match query_scutil(&["--proxy"]) {
        Ok(output) => output,
        Err(()) => {
            report.notes.push(
                "The network proxy query failed or was incomplete; results may be incomplete."
                    .to_owned(),
            );
            return;
        }
    };

    let mut rows = Vec::new();
    let mut capped = false;
    let output_text = String::from_utf8_lossy(&output);
    for line in output_text.lines() {
        if !is_proxy_setting(line) {
            continue;
        }
        let (row, row_capped) = safe_row(line);
        capped |= row_capped;
        if rows.len() >= MAX_ROWS {
            capped = true;
            break;
        }
        rows.push(row);
    }

    if rows.is_empty() {
        report
            .notes
            .push("No network proxy rows were reported.".to_owned());
    } else {
        report.notes.push(limited_text(
            &format!("Network proxies: {}", rows.join("; ")),
            MAX_NOTE_CHARS,
        ));
    }
    if capped {
        report.notes.push(
            "The network proxy inventory reached a display limit; results may be incomplete."
                .to_owned(),
        );
    }
}

fn query_scutil(arguments: &[&str]) -> Result<Vec<u8>, ()> {
    let output =
        run_bounded_output(SCUTIL, arguments, QUERY_TIMEOUT, MAX_OUTPUT_BYTES).map_err(|_| ())?;
    output.success.then_some(output.stdout).ok_or(())
}

fn is_proxy_setting(line: &str) -> bool {
    let normalized = line.to_ascii_lowercase();
    ["enable", "proxy", "https", "http "]
        .iter()
        .any(|pattern| normalized.contains(pattern))
}

fn safe_row(line: &str) -> (String, bool) {
    let sanitized = line
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let sanitized = sanitized.trim();
    let capped = sanitized.chars().count() > MAX_ROW_CHARS;
    let row = if capped {
        let prefix = sanitized
            .chars()
            .take(MAX_ROW_CHARS.saturating_sub(1))
            .collect::<String>();
        format!("{prefix}…")
    } else {
        sanitized.to_owned()
    };
    (row, capped)
}
