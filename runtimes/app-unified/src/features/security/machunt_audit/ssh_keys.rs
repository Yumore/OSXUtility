use super::{CheckOutcome, CheckStatus, Report};
use regex::Regex;
use std::ffi::CString;
use std::fs;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

const MAX_KEY_FILE_BYTES: u64 = 1024 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let mut incomplete = home.is_none();
    let mut found = false;
    if home.is_none() {
        mark_incomplete(
            &mut report,
            "The home directory is unavailable; user SSH-key coverage is incomplete.",
        );
    }
    let mut paths = vec![PathBuf::from("/var/root/.ssh/authorized_keys")];
    if let Some(home) = home {
        paths.push(home.join(".ssh/authorized_keys"));
    }
    let non_key_line = Regex::new(r"^\s*#|^\s*$").expect("static authorized-key matcher is valid");
    for path in paths {
        match key_file_access(&path) {
            KeyFileAccess::Missing => continue,
            KeyFileAccess::Incomplete => {
                incomplete = true;
                mark_incomplete(
                    &mut report,
                    "An authorized_keys path could not be checked safely.",
                );
                continue;
            }
            KeyFileAccess::Readable => {}
        }
        let (key_count, file_incomplete) = count_authorized_keys(&path, &non_key_line);
        if key_count > 0 {
            found = true;
            report.score_penalty = report.score_penalty.saturating_add(4);
            report.other_findings = report.other_findings.saturating_add(1);
        }
        if file_incomplete {
            incomplete = true;
            mark_incomplete(
                &mut report,
                "An authorized_keys file could not be read completely.",
            );
        }
    }
    let (outcome, summary) = if incomplete {
        (
            CheckOutcome::Incomplete,
            "Some authorized_keys coverage could not be completed; see scan notes.",
        )
    } else if found {
        (
            CheckOutcome::Finding,
            "Readable authorized_keys files contain entries; confirm every key is expected.",
        )
    } else {
        (
            CheckOutcome::Clear,
            "No readable authorized_keys entries were found in the checked locations.",
        )
    };
    report.check_statuses.push(CheckStatus {
        section: "SSH Trust",
        check: "authorized_keys files",
        outcome,
        summary,
    });
    report
}

enum KeyFileAccess {
    Missing,
    Readable,
    Incomplete,
}

fn key_file_access(path: &Path) -> KeyFileAccess {
    match fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return KeyFileAccess::Missing;
        }
        Err(_) => return KeyFileAccess::Incomplete,
        Ok(metadata) if !metadata.is_file() => return KeyFileAccess::Incomplete,
        Ok(_) => {}
    }
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return KeyFileAccess::Incomplete;
    };
    if unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr(), libc::R_OK, libc::AT_EACCESS) } == 0
    {
        KeyFileAccess::Readable
    } else {
        KeyFileAccess::Incomplete
    }
}

fn count_authorized_keys(path: &Path, non_key_line: &Regex) -> (usize, bool) {
    let Ok(file) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    else {
        return (0, true);
    };
    let Ok(metadata) = file.metadata() else {
        return (0, true);
    };
    if !metadata.is_file() {
        return (0, true);
    }
    let mut bytes = Vec::new();
    let read_result = file.take(MAX_KEY_FILE_BYTES + 1).read_to_end(&mut bytes);
    let mut incomplete = read_result.is_err();
    if bytes.len() as u64 > MAX_KEY_FILE_BYTES {
        bytes.truncate(MAX_KEY_FILE_BYTES as usize);
        incomplete = true;
    }
    if std::str::from_utf8(&bytes).is_err() {
        incomplete = true;
    }
    let count = String::from_utf8_lossy(&bytes)
        .lines()
        .filter(|line| !non_key_line.is_match(line))
        .count();
    (count, incomplete)
}

fn mark_incomplete(report: &mut Report, note: &str) {
    report.truncated = true;
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}
