use super::{CheckOutcome, CheckStatus, Report};
use regex::Regex;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const SUSPICIOUS_COMMANDS: &str = r"curl .*\|.*sh|wget .*\|.*sh|base64 .*-d|/dev/tcp/|nc -|python[0-9]? -c|osascript -e .*(do shell|curl|http)";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let mut incomplete = home.is_none();
    let mut matched_any = false;
    let mut paths = Vec::with_capacity(7);
    if let Some(home) = home {
        paths.extend([
            home.join(".zshrc"),
            home.join(".zprofile"),
            home.join(".bash_profile"),
            home.join(".bashrc"),
            home.join(".profile"),
        ]);
    } else {
        push_note_once(
            &mut report,
            "The home directory is unavailable; user shell-startup coverage is incomplete.",
        );
    }
    paths.extend([PathBuf::from("/etc/zshrc"), PathBuf::from("/etc/profile")]);
    let pattern = Regex::new(SUSPICIOUS_COMMANDS).expect("static Machunt shell pattern is valid");

    for path in paths {
        let metadata = match std::fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                incomplete = true;
                add_incomplete_note(&mut report, &path);
                continue;
            }
        };
        if !metadata.is_file() {
            continue;
        }
        let (matched, file_incomplete) = matching_startup_file(&path, &pattern);
        if matched {
            matched_any = true;
            report.score_penalty = report.score_penalty.saturating_add(4);
            report.other_findings = report.other_findings.saturating_add(1);
        }
        if file_incomplete {
            incomplete = true;
            add_incomplete_note(&mut report, &path);
        }
    }
    if incomplete {
        report.truncated = true;
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if matched_any {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    let summary = match outcome {
        CheckOutcome::Clear => {
            "No suspicious command patterns were found in checked startup files."
        }
        CheckOutcome::Finding => {
            "Suspicious command patterns were found in startup files; review findings."
        }
        CheckOutcome::Incomplete => {
            "Some shell-startup coverage could not be completed; see scan notes."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Shell and Environment Tampering",
        check: "Shell startup files",
        outcome,
        summary,
    });
    report
}

fn matching_startup_file(path: &Path, pattern: &Regex) -> (bool, bool) {
    let Ok(file) = File::open(path) else {
        return (false, true);
    };
    let mut contents = Vec::new();
    let read_result = file.take(MAX_FILE_BYTES + 1).read_to_end(&mut contents);
    let mut incomplete = read_result.is_err();
    if contents.len() as u64 > MAX_FILE_BYTES {
        contents.truncate(MAX_FILE_BYTES as usize);
        incomplete = true;
    }
    if std::str::from_utf8(&contents).is_err() {
        incomplete = true;
    }
    let contents = String::from_utf8_lossy(&contents);
    let matched = contents
        .lines()
        .any(|line| pattern.is_match(line) && !line.contains("path_helper"));
    (matched, incomplete)
}

fn add_incomplete_note(report: &mut Report, path: &Path) {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("startup file");
    push_note_once(
        report,
        &format!("A Rust shell-startup query for {name} could not read the complete file."),
    );
}

fn push_note_once(report: &mut Report, note: &str) {
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}
