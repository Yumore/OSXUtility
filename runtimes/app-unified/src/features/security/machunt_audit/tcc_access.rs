use super::process::run_bounded_stdout_draining;
use super::{CheckOutcome, CheckStatus, Report};
mod grant;
use self::grant::TccGrant;
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const SQLITE_EXECUTABLE: &str = "/usr/bin/sqlite3";
const TCC_QUERY: &str = "PRAGMA temp_store=MEMORY; SELECT hex(service) || '|' || hex(client) || '|' || CASE auth_value WHEN 2 THEN 'ALLOW' WHEN 3 THEN 'ALLOW' WHEN 0 THEN 'deny' ELSE 'set' END FROM access WHERE auth_value>0 ORDER BY service LIMIT 201;";
const TCC_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_TCC_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_TCC_GRANT_ROWS: usize = 200;
const MAX_TCC_FIELD_CHARS: usize = 192;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    if !executable_available(SQLITE_EXECUTABLE) {
        add_finding(&mut report);
        report
            .notes
            .push("The TCC SQLite query is unavailable; grant coverage is incomplete.".to_owned());
        push_check_status(&mut report, CheckOutcome::Incomplete);
        return report;
    }

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let user_database = home.join("Library/Application Support/com.apple.TCC/TCC.db");
    let (user_rows, user_incomplete) =
        scan_database(&user_database, "User", MAX_TCC_GRANT_ROWS, &mut report);
    let mut displayed_rows = user_rows;
    let mut incomplete = user_incomplete;

    if unsafe { libc::geteuid() } == 0 {
        let system_database = Path::new("/Library/Application Support/com.apple.TCC/TCC.db");
        let remaining_rows = MAX_TCC_GRANT_ROWS.saturating_sub(displayed_rows);
        let (system_rows, system_incomplete) =
            scan_database(system_database, "System", remaining_rows, &mut report);
        displayed_rows = displayed_rows.saturating_add(system_rows);
        incomplete |= system_incomplete;
    }

    if displayed_rows == 0 && !incomplete {
        report
            .notes
            .push("No authorized TCC grants were returned from the readable databases.".to_owned());
    }

    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if displayed_rows > 0 {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_check_status(&mut report, outcome);
    report
}

fn scan_database(
    database: &Path,
    scope: &str,
    row_capacity: usize,
    report: &mut Report,
) -> (usize, bool) {
    if !readable(database) {
        add_finding(report);
        report.notes.push(unreadable_note(scope).to_owned());
        return (0, true);
    }
    if !read_only_open_without_sidecar_writes(database) {
        report.notes.push(sidecar_note(scope).to_owned());
        return (0, true);
    }

    let arguments = [
        OsStr::new("-readonly"),
        database.as_os_str(),
        OsStr::new(TCC_QUERY),
    ];
    let output = match run_bounded_stdout_draining(
        SQLITE_EXECUTABLE,
        &arguments,
        TCC_TIMEOUT,
        MAX_TCC_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => {
            report.notes.push(
                "The TCC SQLite query could not run; grant coverage is incomplete.".to_owned(),
            );
            return (0, true);
        }
    };

    let mut incomplete = output.timed_out || output.truncated || !output.success;
    let mut malformed_rows = false;
    let mut display_limit_reached = false;
    let mut identifier_limit_reached = false;
    let mut rows = 0_usize;

    for line in output.stdout.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let Some(grant) = TccGrant::parse(line) else {
            malformed_rows = true;
            incomplete = true;
            continue;
        };
        if rows >= row_capacity {
            display_limit_reached = true;
            incomplete = true;
            break;
        }

        let (service, service_was_limited) = display_identifier(&grant.service);
        let (client, client_was_limited) = display_identifier(&grant.client);
        identifier_limit_reached |= service_was_limited || client_was_limited;
        report.notes.push(format!(
            "TCC grant: {}\t{}\t{}\t{}",
            scope, service, client, grant.authorization
        ));
        rows += 1;
    }

    if output.timed_out {
        report
            .notes
            .push("The TCC SQLite query timed out; available grant rows are partial.".to_owned());
    }
    if output.truncated {
        report.notes.push(
            "The TCC SQLite output reached its 512 KiB limit; available grant rows are partial."
                .to_owned(),
        );
    }
    if !output.success {
        report.notes.push(
            "The TCC SQLite query returned an error; available grant rows are partial.".to_owned(),
        );
    }
    if malformed_rows {
        report
            .notes
            .push("Some TCC grant rows could not be decoded; results are incomplete.".to_owned());
    }
    if display_limit_reached {
        report.notes.push(
            "TCC grant results reached the 200-row display limit; more rows may exist.".to_owned(),
        );
    }
    if identifier_limit_reached {
        incomplete = true;
        report.notes.push(
            "A TCC grant identifier reached the display limit; results are incomplete.".to_owned(),
        );
    }

    (rows, incomplete)
}

fn unreadable_note(scope: &str) -> &'static str {
    match scope {
        "User" => "User TCC database is unreadable; grant coverage is incomplete.",
        "System" => "System TCC database is unreadable; grant coverage is incomplete.",
        _ => "TCC database is unreadable; grant coverage is incomplete.",
    }
}

fn sidecar_note(scope: &str) -> &'static str {
    match scope {
        "User" => {
            "User TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete."
        }
        "System" => {
            "System TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete."
        }
        _ => "TCC database cannot be queried safely without creating SQLite sidecars; grant coverage is incomplete.",
    }
}

fn read_only_open_without_sidecar_writes(database: &Path) -> bool {
    let Ok(mut file) = File::open(database) else {
        return false;
    };
    let mut header = [0_u8; 20];
    if file.read_exact(&mut header).is_err() {
        return false;
    }

    match (header[18], header[19]) {
        (1, 1) => true,
        (2, 2) => {
            readable(&sidecar_path(database, "-wal")) && readable(&sidecar_path(database, "-shm"))
        }
        _ => false,
    }
}

fn sidecar_path(database: &Path, suffix: &str) -> PathBuf {
    let mut path = OsString::from(database.as_os_str());
    path.push(suffix);
    PathBuf::from(path)
}

fn display_identifier(value: &str) -> (String, bool) {
    let mut normalized = value.chars().map(|character| {
        if character.is_control() || character == '|' {
            ' '
        } else {
            character
        }
    });
    let mut displayed = normalized
        .by_ref()
        .take(MAX_TCC_FIELD_CHARS)
        .collect::<String>();
    let truncated = normalized.next().is_some();
    if let Some(service) = displayed.strip_prefix("kTCCService") {
        displayed = service.to_owned();
    }
    (displayed.trim().to_owned(), truncated)
}

fn executable_available(path: &str) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.mode() & 0o111 != 0)
}

fn readable(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::access(path.as_ptr(), libc::R_OK) == 0 }
}

fn add_finding(report: &mut Report) {
    report.score_penalty = report.score_penalty.saturating_add(4);
    report.other_findings = report.other_findings.saturating_add(1);
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "No authorized TCC grants were found in the readable databases.",
        CheckOutcome::Finding => {
            "Authorized TCC grants were listed for manual review; grants do not change the risk score."
        }
        CheckOutcome::Incomplete => "TCC grant coverage is incomplete; see scan notes.",
    };
    report.check_statuses.push(CheckStatus {
        section: "TCC Privacy",
        check: "Authorized service grants",
        outcome,
        summary,
    });
}
