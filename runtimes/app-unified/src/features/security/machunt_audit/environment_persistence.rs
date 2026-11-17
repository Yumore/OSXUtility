use super::Report;
use std::path::PathBuf;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    let environment_file = home.join(".MacOSX/environment.plist");
    if std::fs::metadata(environment_file).is_ok_and(|metadata| metadata.is_file()) {
        report.score_penalty = 12;
        report.other_findings = 1;
    }
    report
}
