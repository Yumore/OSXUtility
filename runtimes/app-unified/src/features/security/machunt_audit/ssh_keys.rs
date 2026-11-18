use super::Report;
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
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return report;
    };
    let paths = [
        PathBuf::from("/var/root/.ssh/authorized_keys"),
        home.join(".ssh/authorized_keys"),
    ];
    let non_key_line = Regex::new(r"^\s*#|^\s*$").expect("static authorized-key matcher is valid");
    for path in paths {
        if !readable(&path) {
            continue;
        }
        let (key_count, incomplete) = count_authorized_keys(&path, &non_key_line);
        if key_count > 0 {
            report.score_penalty = report.score_penalty.saturating_add(4);
            report.other_findings = report.other_findings.saturating_add(1);
        }
        if incomplete {
            report.truncated = true;
            report.notes.push(
                "An authorized_keys file could not be read completely; SSH-key status may be incomplete."
                    .to_owned(),
            );
        }
    }
    report
}

fn readable(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr(), libc::R_OK, libc::AT_EACCESS) == 0 }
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
    let count = String::from_utf8_lossy(&bytes)
        .lines()
        .filter(|line| !non_key_line.is_match(line))
        .count();
    (count, incomplete)
}
