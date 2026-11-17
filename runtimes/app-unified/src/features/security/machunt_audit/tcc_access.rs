use super::Report;
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    if !command_available("sqlite3") {
        add_finding(&mut report);
        return report;
    }

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let user_database = home.join("Library/Application Support/com.apple.TCC/TCC.db");
    if !readable(&user_database) {
        add_finding(&mut report);
    }
    if unsafe { libc::geteuid() } == 0
        && !readable(Path::new(
            "/Library/Application Support/com.apple.TCC/TCC.db",
        ))
    {
        add_finding(&mut report);
    }
    report
}

fn command_available(command: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    path.as_bytes()
        .split(|byte| *byte == b':')
        .map(|directory| PathBuf::from(std::ffi::OsStr::from_bytes(directory)))
        .any(|directory| {
            let candidate = directory.join(command);
            candidate.is_file()
                && std::fs::metadata(candidate).is_ok_and(|metadata| metadata.mode() & 0o111 != 0)
        })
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
