use super::process::run_bounded_output;
use super::{limited_text, CheckOutcome, CheckStatus, Report};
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
    let (output, command_succeeded) = match query_scutil(&["--dns"]) {
        Ok(output) => output,
        Err(()) => {
            report.notes.push(
                "The DNS server query failed or was incomplete; results may be incomplete."
                    .to_owned(),
            );
            push_dns_status(report, CheckOutcome::Incomplete);
            return;
        }
    };

    let (output_text, mut incomplete) = decode_output(
        &output,
        "The DNS server query returned non-UTF-8 output; results may be incomplete.",
        report,
    );
    if !command_succeeded {
        report.notes.push(
            "The DNS server query failed or was incomplete; results may be incomplete.".to_owned(),
        );
        incomplete = true;
    }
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

    let has_rows = !rows.is_empty();
    if !has_rows {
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
        incomplete = true;
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if has_rows {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_dns_status(report, outcome);
}

fn append_proxy_settings(report: &mut Report) {
    let (output, command_succeeded) = match query_scutil(&["--proxy"]) {
        Ok(output) => output,
        Err(()) => {
            report.notes.push(
                "The network proxy query failed or was incomplete; results may be incomplete."
                    .to_owned(),
            );
            push_proxy_status(report, CheckOutcome::Incomplete);
            return;
        }
    };

    let mut rows = Vec::new();
    let mut capped = false;
    let (output_text, mut incomplete) = decode_output(
        &output,
        "The network proxy query returned non-UTF-8 output; results may be incomplete.",
        report,
    );
    if !command_succeeded {
        report.notes.push(
            "The network proxy query failed or was incomplete; results may be incomplete."
                .to_owned(),
        );
        incomplete = true;
    }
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
        incomplete = true;
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if !rows.is_empty() {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_proxy_status(report, outcome);
}

fn decode_output(output: &[u8], note: &str, report: &mut Report) -> (String, bool) {
    match std::str::from_utf8(output) {
        Ok(text) => (text.to_owned(), false),
        Err(_) => {
            report.notes.push(note.to_owned());
            (String::from_utf8_lossy(output).into_owned(), true)
        }
    }
}

fn push_dns_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "DNS server query completed with no nameserver entries.",
        CheckOutcome::Finding => "DNS nameserver values were listed for review.",
        CheckOutcome::Incomplete => "DNS server coverage is incomplete; see query notes.",
    };
    push_status(report, "Configured DNS servers", outcome, summary);
}

fn push_proxy_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "Network proxy query completed with no matching settings.",
        CheckOutcome::Finding => "Network proxy settings were listed for review.",
        CheckOutcome::Incomplete => "Network proxy coverage is incomplete; see query notes.",
    };
    push_status(report, "Network proxy settings", outcome, summary);
}

fn push_status(
    report: &mut Report,
    check: &'static str,
    outcome: CheckOutcome,
    summary: &'static str,
) {
    report.check_statuses.push(CheckStatus {
        section: "Network Settings",
        check,
        outcome,
        summary,
    });
}

fn query_scutil(arguments: &[&str]) -> Result<(Vec<u8>, bool), ()> {
    let output =
        run_bounded_output(SCUTIL, arguments, QUERY_TIMEOUT, MAX_OUTPUT_BYTES).map_err(|_| ())?;
    Ok((output.stdout, output.success))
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
