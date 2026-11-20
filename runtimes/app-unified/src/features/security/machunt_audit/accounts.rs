use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Report};
use regex::Regex;
use std::fs;
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

const DSCL: &str = "/usr/bin/dscl";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_OUTPUT_BYTES: u64 = 256 * 1024;
const MAX_USERS: usize = 1_000;
const MAX_SUDOERS_FILES: usize = 1_000;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_SCAN_TIME: Duration = Duration::from_secs(45);
const PERMISSIVE_SUDOERS: &str = r"NOPASSWD|ALL *= *\(ALL";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let started = Instant::now();
    let mut accounts_incomplete = false;
    let mut account_finding = false;
    let users = match run_bounded_output(
        DSCL,
        &[".", "-list", "/Users"],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    ) {
        Ok(output) => {
            let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
            let users = String::from_utf8_lossy(&output.stdout).into_owned();
            if !output.success || !valid_utf8 || users.split_whitespace().next().is_none() {
                incomplete(&mut report, "account list query");
                accounts_incomplete = true;
            }
            users
        }
        Err(_) => {
            incomplete(&mut report, "account list query");
            accounts_incomplete = true;
            String::new()
        }
    };

    for (index, user) in users.split_whitespace().enumerate() {
        if index >= MAX_USERS {
            incomplete(&mut report, "account scan");
            accounts_incomplete = true;
            break;
        }
        if user.len() > 255 {
            incomplete(&mut report, "account scan");
            accounts_incomplete = true;
            continue;
        }
        if started.elapsed() >= MAX_SCAN_TIME {
            incomplete(&mut report, "account scan");
            accounts_incomplete = true;
            break;
        }
        let (hidden, hidden_incomplete) = read_user_attribute(user, "IsHidden");
        let (shell, shell_incomplete) = read_user_attribute(user, "UserShell");
        let (uid, uid_incomplete) = read_user_attribute(user, "UniqueID");
        accounts_incomplete |= hidden_incomplete || shell_incomplete || uid_incomplete;
        if hidden_incomplete || shell_incomplete || uid_incomplete {
            incomplete(&mut report, "account attribute query");
        }

        let is_hidden = shell_value(&hidden);
        let user_shell = shell_value(&shell);
        let user_id = shell_value(&uid).trim().parse::<u32>().ok();
        if !matches!(is_hidden.as_str(), "" | "0" | "1")
            || user_id.is_none()
            || user_shell.is_empty()
        {
            incomplete(&mut report, "account attribute query");
            accounts_incomplete = true;
        }
        if is_hidden == "1"
            && user_id.is_some_and(|uid| uid >= 500)
            && user_shell != "/usr/bin/false"
            && user_shell != "/sbin/nologin"
        {
            add_finding(&mut report, 30);
            account_finding = true;
        }
    }
    push_check_status(
        &mut report,
        "Local user accounts",
        accounts_incomplete,
        account_finding,
        "No suspicious hidden login accounts were identified.",
        "A hidden login account was found; review the local account configuration.",
    );

    let (sudoers_incomplete, sudoers_finding) = if unsafe { libc::geteuid() } != 0 {
        add_finding(&mut report, 4);
        incomplete(&mut report, "sudoers scan");
        (true, true)
    } else {
        scan_sudoers(&mut report, started)
    };
    push_check_status(
        &mut report,
        "Sudoers drop-ins",
        sudoers_incomplete,
        sudoers_finding,
        "No permissive sudoers drop-in rules were found.",
        "A permissive sudoers rule was found; review the configuration.",
    );
    report
}

fn read_user_attribute(user: &str, attribute: &str) -> (String, bool) {
    let output = match run_bounded_output(
        DSCL,
        &[".", "-read", &format!("/Users/{user}"), attribute],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    ) {
        Ok(output) => output,
        Err(_) => return (String::new(), true),
    };
    let valid_utf8 = std::str::from_utf8(&output.stdout).is_ok();
    let output_text = String::from_utf8_lossy(&output.stdout).into_owned();
    let value = output_text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            if key.trim() == attribute {
                value.split_whitespace().next()
            } else {
                None
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let error_text =
        format!("{}{}", output_text, String::from_utf8_lossy(&output.stderr)).to_ascii_lowercase();
    let missing_optional_hidden = attribute == "IsHidden"
        && !output.success
        && value.is_empty()
        && error_text.contains("no such key");
    let incomplete = !valid_utf8 || (!output.success && !missing_optional_hidden);
    (value, incomplete)
}

fn scan_sudoers(report: &mut Report, started: Instant) -> (bool, bool) {
    let pattern = match Regex::new(PERMISSIVE_SUDOERS) {
        Ok(pattern) => pattern,
        Err(_) => {
            incomplete(report, "sudoers matcher");
            return (true, false);
        }
    };
    let directory = Path::new("/etc/sudoers.d");
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (false, false),
        Err(_) => {
            incomplete(report, "sudoers directory query");
            return (true, false);
        }
    };
    let mut incomplete_scan = false;
    let mut finding = false;
    for (index, entry) in entries.enumerate() {
        if started.elapsed() >= MAX_SCAN_TIME || index >= MAX_SUDOERS_FILES {
            incomplete(report, "sudoers scan");
            incomplete_scan = true;
            break;
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                incomplete(report, "sudoers directory entry");
                incomplete_scan = true;
                continue;
            }
        };
        let path = entry.path();
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_some_and(|name| name.starts_with('.') || name == "README") {
            continue;
        }
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                incomplete(report, "sudoers file query");
                incomplete_scan = true;
                continue;
            }
        }
        let (matched, file_incomplete) = file_contains(&path, &pattern);
        if matched {
            add_finding(report, 30);
            finding = true;
        }
        if file_incomplete {
            incomplete(report, "sudoers file scan");
            incomplete_scan = true;
        }
    }
    (incomplete_scan, finding)
}

fn shell_value(value: &str) -> String {
    value.trim_end_matches('\n').to_owned()
}

fn file_contains(path: &Path, pattern: &Regex) -> (bool, bool) {
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    else {
        return (false, true);
    };
    let Ok(metadata) = file.metadata() else {
        return (false, true);
    };
    if !metadata.is_file() {
        return (false, true);
    }
    let mut bytes = Vec::new();
    let read_result = file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes);
    let mut incomplete = read_result.is_err();
    if bytes.len() as u64 > MAX_FILE_BYTES {
        bytes.truncate(MAX_FILE_BYTES as usize);
        incomplete = true;
    }
    if std::str::from_utf8(&bytes).is_err() {
        incomplete = true;
    }
    let matched = String::from_utf8_lossy(&bytes)
        .lines()
        .any(|line| pattern.is_match(line));
    (matched, incomplete)
}

fn add_finding(report: &mut Report, penalty: u16) {
    report.score_penalty = report.score_penalty.saturating_add(penalty);
    report.other_findings = report.other_findings.saturating_add(1);
}

fn incomplete(report: &mut Report, scope: &str) {
    let note = format!("The Rust {scope} could not be fully inspected; results may be incomplete.");
    if !report.notes.contains(&note) {
        report.notes.push(note);
    }
    report.truncated = true;
}

fn push_check_status(
    report: &mut Report,
    check: &'static str,
    incomplete_scan: bool,
    finding: bool,
    clear_summary: &'static str,
    finding_summary: &'static str,
) {
    let (outcome, summary) = if incomplete_scan {
        (
            CheckOutcome::Incomplete,
            "Coverage could not be completed; see scan notes.",
        )
    } else if finding {
        (CheckOutcome::Finding, finding_summary)
    } else {
        (CheckOutcome::Clear, clear_summary)
    };
    report.check_statuses.push(CheckStatus {
        section: "Local Accounts and Sudo",
        check,
        outcome,
        summary,
    });
}
