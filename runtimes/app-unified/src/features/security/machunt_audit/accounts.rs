use super::process::run_bounded_output;
use super::Report;
use regex::Regex;
use std::fs;
use std::io::Read;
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
    let users = match run_bounded_output(
        DSCL,
        &[".", "-list", "/Users"],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    ) {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err("the system command is unavailable") => String::new(),
        Err(_) => {
            report.notes.push(
                "The Rust local-account query could not complete; account status may be incomplete."
                    .to_owned(),
            );
            report.truncated = true;
            String::new()
        }
    };

    for (index, user) in users.split_whitespace().enumerate() {
        if index >= MAX_USERS {
            incomplete(&mut report, "account scan");
            break;
        }
        if user.len() > 255 {
            incomplete(&mut report, "account scan");
            continue;
        }
        if started.elapsed() >= MAX_SCAN_TIME {
            incomplete(&mut report, "account scan");
            break;
        }
        let hidden = read_user_attribute(user, "IsHidden", &mut report);
        let shell = read_user_attribute(user, "UserShell", &mut report);
        let uid = read_user_attribute(user, "UniqueID", &mut report);
        let is_hidden = shell_value(&hidden);
        let user_shell = shell_value(&shell);
        let user_id = shell_value(&uid).trim().parse::<u32>().ok();
        if is_hidden == "1"
            && user_id.is_some_and(|uid| uid >= 500)
            && user_shell != "/usr/bin/false"
            && user_shell != "/sbin/nologin"
        {
            add_finding(&mut report, 30);
        }
    }

    if unsafe { libc::geteuid() } != 0 {
        add_finding(&mut report, 4);
        return report;
    }

    let Some(pattern) = Regex::new(PERMISSIVE_SUDOERS).ok() else {
        report
            .notes
            .push("The Rust sudoers rule matcher could not be initialized.".to_owned());
        report.truncated = true;
        return report;
    };
    let directory = Path::new("/etc/sudoers.d");
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return report,
    };
    for (index, entry) in entries.enumerate() {
        if started.elapsed() >= MAX_SCAN_TIME || index >= MAX_SUDOERS_FILES {
            incomplete(&mut report, "sudoers scan");
            break;
        }
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'))
            || path.file_name().and_then(|name| name.to_str()) == Some("README")
            || !path.is_file()
        {
            continue;
        }
        let (matched, file_incomplete) = file_contains(&path, &pattern);
        if matched {
            add_finding(&mut report, 30);
        }
        if file_incomplete {
            incomplete(&mut report, "sudoers file scan");
        }
    }
    report
}

fn read_user_attribute(user: &str, attribute: &str, report: &mut Report) -> String {
    match run_bounded_output(
        DSCL,
        &[".", "-read", &format!("/Users/{user}"), attribute],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    ) {
        Ok(output) => String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect::<Vec<_>>()
            .join("\n"),
        Err("the system command is unavailable") => String::new(),
        Err(_) => {
            incomplete(report, "account attribute query");
            String::new()
        }
    }
}

fn shell_value(value: &str) -> String {
    value.trim_end_matches('\n').to_owned()
}

fn file_contains(path: &Path, pattern: &Regex) -> (bool, bool) {
    let Ok(file) = fs::File::open(path) else {
        return (false, true);
    };
    let mut bytes = Vec::new();
    let read_result = file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes);
    let mut incomplete = read_result.is_err();
    if bytes.len() as u64 > MAX_FILE_BYTES {
        bytes.truncate(MAX_FILE_BYTES as usize);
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
    let note =
        format!("The Rust {scope} reached an error or safety limit; results may be incomplete.");
    if !report.notes.contains(&note) {
        report.notes.push(note);
    }
    report.truncated = true;
}
