use super::process::run_bounded_output;
use super::{limited_text, CheckOutcome, CheckStatus, Report};
use std::time::Duration;

const LSOF: &str = "/usr/sbin/lsof";
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OUTPUT_BYTES: u64 = 1024 * 1024;
const MAX_ROWS: usize = 40;
const MAX_ROW_CHARS: usize = 384;
const MAX_NOTE_CHARS: usize = 16 * 1024;

const LISTENING_ARGUMENTS: &[&str] = &["-nP", "-iTCP", "-sTCP:LISTEN"];
const ESTABLISHED_ARGUMENTS: &[&str] = &["-nP", "-iTCP", "-sTCP:ESTABLISHED"];

struct SocketRows {
    header: Option<String>,
    rows: Vec<String>,
    capped: bool,
    recognized: bool,
    observed_rows: bool,
}

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let privileged = unsafe { libc::geteuid() } == 0;
    if !privileged {
        report.notes.push(
            "The network audit ran without administrator privileges; sockets owned by other users may not be visible."
                .to_owned(),
        );
    }

    let (listening_incomplete, listening_empty) = append_inventory(
        &mut report,
        LISTENING_ARGUMENTS,
        privileged,
        !privileged,
        "Listening TCP sockets: ",
        "No TCP listening sockets were reported.",
        "The TCP listening-socket query was unavailable or incomplete; results may be incomplete.",
        "The TCP listening-socket inventory reached a display limit; results may be incomplete.",
    );
    push_check_status(
        &mut report,
        "Listening TCP sockets",
        listening_incomplete,
        listening_empty,
        "The listener inventory completed; review any displayed entries.",
        "No TCP listening sockets were reported.",
    );
    let (established_incomplete, established_empty) = append_inventory(
        &mut report,
        ESTABLISHED_ARGUMENTS,
        false,
        !privileged,
        "Established TCP connections: ",
        "No established TCP connections were reported.",
        "The established TCP-connection query was unavailable or incomplete; results may be incomplete.",
        "The established TCP-connection inventory reached a display limit; results may be incomplete.",
    );
    push_check_status(
        &mut report,
        "Established TCP connections",
        established_incomplete,
        established_empty,
        "The established-connection inventory completed; review any displayed entries.",
        "No established TCP connections were reported.",
    );
    report
}

fn append_inventory(
    report: &mut Report,
    arguments: &[&str],
    exclude_system_listeners: bool,
    visibility_limited: bool,
    note_prefix: &str,
    empty_note: &str,
    incomplete_note: &str,
    capped_note: &str,
) -> (bool, bool) {
    let output = match run_lsof(arguments) {
        Ok(output) => output,
        Err(()) => {
            mark_incomplete(report, incomplete_note);
            return (true, false);
        }
    };

    let successful = output.success;
    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let inventory = collect_rows(&output.stdout, exclude_system_listeners);
    let mut incomplete = !successful || !valid_utf8 || !inventory.recognized || inventory.capped;
    if visibility_limited {
        incomplete = true;
    }
    if !successful {
        mark_incomplete(report, incomplete_note);
    }
    if !valid_utf8 {
        mark_incomplete(
            report,
            "The socket inventory returned non-UTF-8 output; results may be incomplete.",
        );
    }
    if !inventory.recognized {
        mark_incomplete(
            report,
            "The socket inventory did not return a recognized lsof header.",
        );
    }
    if visibility_limited {
        report.truncated = true;
    }
    let empty = !inventory.observed_rows;
    if empty {
        if successful && inventory.recognized {
            report.notes.push(empty_note.to_owned());
        }
    } else {
        let mut lines = Vec::with_capacity(inventory.rows.len() + 1);
        if let Some(header) = inventory.header {
            lines.push(header);
        }
        lines.extend(inventory.rows);
        let note = format!("{note_prefix}{}", lines.join("\n"));
        report
            .notes
            .push(limited_text(&note, MAX_NOTE_CHARS.saturating_sub(1)));
    }
    if inventory.capped {
        mark_incomplete(report, capped_note);
    }
    (incomplete, empty)
}

fn run_lsof(arguments: &[&str]) -> Result<super::process::BoundedCommandOutput, ()> {
    run_bounded_output(LSOF, arguments, QUERY_TIMEOUT, MAX_OUTPUT_BYTES).map_err(|_| ())
}

fn collect_rows(output: &[u8], exclude_system_listeners: bool) -> SocketRows {
    let text = String::from_utf8_lossy(output);
    let lines = text.lines().collect::<Vec<_>>();
    let has_header = lines
        .first()
        .is_some_and(|line| line.split_whitespace().next() == Some("COMMAND"));
    let header_line = has_header.then(|| lines[0]);
    let data_lines = if has_header { &lines[1..] } else { &lines[..] };

    let mut rows = Vec::new();
    let mut capped = false;
    let mut observed_rows = false;
    for line in data_lines {
        if line.trim().is_empty() {
            continue;
        }
        observed_rows = true;
        if exclude_system_listeners && is_ignored_listener(line) {
            continue;
        }
        if rows.len() >= MAX_ROWS {
            capped = true;
            break;
        }
        let (row, row_capped) = safe_row(line);
        capped |= row_capped;
        rows.push(row);
    }

    let header = if rows.is_empty() {
        None
    } else {
        header_line.map(|line| {
            let (header, header_capped) = safe_row(line);
            capped |= header_capped;
            header
        })
    };
    SocketRows {
        header,
        rows,
        capped,
        recognized: has_header,
        observed_rows,
    }
}

fn is_ignored_listener(line: &str) -> bool {
    matches!(
        line.split_whitespace().next(),
        Some("rapportd" | "sharingd" | "ControlCe" | "launchd")
    )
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

fn push_check_status(
    report: &mut Report,
    check: &'static str,
    incomplete: bool,
    empty: bool,
    completed_summary: &'static str,
    empty_summary: &'static str,
) {
    let (outcome, summary) = if incomplete {
        (
            CheckOutcome::Incomplete,
            "Coverage could not be completed; see scan notes.",
        )
    } else if empty {
        (CheckOutcome::Clear, empty_summary)
    } else {
        (CheckOutcome::Clear, completed_summary)
    };
    report.check_statuses.push(CheckStatus {
        section: "Network Connections",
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
