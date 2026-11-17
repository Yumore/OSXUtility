use super::Report;
use regex::Regex;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const SUSPICIOUS_COMMANDS: &str = r"curl .*\|.*sh|wget .*\|.*sh|base64 .*-d|/dev/tcp/|nc -|python[0-9]? -c|osascript -e .*(do shell|curl|http)";

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return report;
    };
    let paths = [
        home.join(".zshrc"),
        home.join(".zprofile"),
        home.join(".bash_profile"),
        home.join(".bashrc"),
        home.join(".profile"),
        PathBuf::from("/etc/zshrc"),
        PathBuf::from("/etc/profile"),
    ];
    let pattern = Regex::new(SUSPICIOUS_COMMANDS).expect("static Machunt shell pattern is valid");

    for path in paths {
        if !path.is_file() {
            continue;
        }
        let (matched, incomplete) = matching_startup_file(&path, &pattern);
        if matched {
            report.score_penalty = report.score_penalty.saturating_add(4);
            report.other_findings = report.other_findings.saturating_add(1);
        }
        if incomplete {
            report.notes.push(format!(
                "A Rust shell-startup query for {} could not read the complete file.",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("startup file")
            ));
            report.truncated = true;
        }
    }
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
    let contents = String::from_utf8_lossy(&contents);
    let matched = contents
        .lines()
        .any(|line| pattern.is_match(line) && !line.contains("path_helper"));
    (matched, incomplete)
}
