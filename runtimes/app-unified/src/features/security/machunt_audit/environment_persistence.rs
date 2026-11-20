use super::{CheckOutcome, CheckStatus, Report};
use std::path::PathBuf;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let Some(home) = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    else {
        report.notes.push(
            "The home directory is unavailable; environment persistence status is incomplete."
                .to_owned(),
        );
        report.truncated = true;
        push_status(&mut report, CheckOutcome::Incomplete);
        return report;
    };
    let environment_file = home.join(".MacOSX/environment.plist");
    let outcome = match std::fs::metadata(environment_file) {
        Ok(metadata) if metadata.is_file() => {
            report.score_penalty = 12;
            report.other_findings = 1;
            CheckOutcome::Finding
        }
        Ok(_) => CheckOutcome::Clear,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => CheckOutcome::Clear,
        Err(_) => {
            report.notes.push(
                "The legacy environment.plist could not be checked; environment persistence status is incomplete."
                    .to_owned(),
            );
            report.truncated = true;
            CheckOutcome::Incomplete
        }
    };
    push_status(&mut report, outcome);
    report
}

fn push_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "No legacy environment.plist file was found.",
        CheckOutcome::Finding => "A legacy environment.plist file was found; review the finding.",
        CheckOutcome::Incomplete => {
            "Environment persistence status could not be determined; see scan notes."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Environment Persistence",
        check: "Legacy environment.plist",
        outcome,
        summary,
    });
}
