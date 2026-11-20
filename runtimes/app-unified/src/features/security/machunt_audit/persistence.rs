use super::process::run_bounded_output;
use super::{CheckOutcome, CheckStatus, Finding, Report, MAX_FINDINGS};
use crate::startup_macos;
use std::path::Path;
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_COMMAND_OUTPUT_BYTES: u64 = 256 * 1024;
const MAX_PERSISTENCE_SCAN_TIME: Duration = Duration::from_secs(90);

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    let startup = match startup_macos::scan_for_machunt() {
        Ok(startup) => startup,
        Err(_) => {
            report
                .notes
                .push("The Rust LaunchAgent and LaunchDaemon scan could not complete.".to_owned());
            push_check_status(&mut report, CheckOutcome::Incomplete);
            return report;
        }
    };
    let mut incomplete = startup.truncated || !startup.warnings.is_empty();
    if !startup.warnings.is_empty() {
        report.notes.push(format!(
            "The Rust LaunchAgent scan reported {} warning(s).",
            startup.warnings.len()
        ));
    }
    if startup.truncated {
        incomplete = true;
        report.notes.push(
            "The Rust LaunchAgent inventory could not be fully inspected; some items may have been skipped."
                .to_owned(),
        );
    }

    let started = std::time::Instant::now();
    let mut needs_publisher_review = false;
    let mut has_unclassified_program = false;
    for item in startup.items.into_iter().filter(|item| item.enabled) {
        if started.elapsed().saturating_add(Duration::from_secs(8)) > MAX_PERSISTENCE_SCAN_TIME {
            report.truncated = true;
            incomplete = true;
            report.notes.push(
                "The Rust LaunchAgent signature scan reached its time limit; some items may not have been inspected."
                    .to_owned(),
            );
            break;
        }
        let Some(program) = item.audit_program else {
            has_unclassified_program = true;
            continue;
        };
        if program.is_empty() {
            has_unclassified_program = true;
            continue;
        }
        if program.len() > 4096 {
            incomplete = true;
            report.notes.push(
                "A LaunchAgent program path exceeded the command argument limit and was skipped."
                    .to_owned(),
            );
            continue;
        }
        let audit_label = Path::new(&item.location)
            .file_name()
            .and_then(|filename| filename.to_str())
            .unwrap_or(&item.label);
        match signature(&program) {
            Ok(Signature::Apple) => {}
            Ok(Signature::DeveloperId(team)) => match notarized(&program) {
                Ok(Some(false)) => {
                    needs_publisher_review = true;
                    let publisher = team
                        .filter(|team| !team.is_empty())
                        .map(|team| format!("Developer ID {team}"))
                        .unwrap_or_else(|| "Developer ID".to_owned());
                    push_finding(
                        &mut report,
                        audit_label,
                        &program,
                        &format!("{publisher}, NOT notarized — verify this vendor"),
                        4,
                    );
                }
                Err(_) => {
                    needs_publisher_review = true;
                    incomplete = true;
                    push_note_once(
                        &mut report,
                        "A Developer ID notarization check could not complete.",
                    );
                }
                Ok(Some(true) | None) => needs_publisher_review = true,
            },
            Ok(Signature::AdHoc) => {
                let reason =
                    signature_reason("AD-HOC signed — common in malware", item.run_at_load);
                push_finding(&mut report, audit_label, &program, &reason, 12);
            }
            Ok(Signature::Unsigned) => {
                let reason = signature_reason("UNSIGNED", item.run_at_load);
                push_finding(&mut report, audit_label, &program, &reason, 12);
            }
            Ok(Signature::Invalid) => {
                let reason = signature_reason("signature INVALID/broken", item.run_at_load);
                push_finding(&mut report, audit_label, &program, &reason, 12);
            }
            Err(_) => {
                incomplete = true;
                push_note_once(
                    &mut report,
                    "A code-signature check could not complete; that item was not classified.",
                );
            }
        }
        if suspicious_location(&program) {
            push_finding(
                &mut report,
                audit_label,
                &program,
                "runs from a suspicious/temp/hidden location",
                12,
            );
        }
    }

    if has_unclassified_program {
        incomplete = true;
        report.notes.push(
            "Some LaunchAgent or LaunchDaemon items had no Program or ProgramArguments path; their signatures could not be checked."
                .to_owned(),
        );
    }
    if needs_publisher_review {
        push_note_once(
            &mut report,
            "Developer ID launch items were found; confirm their publishers are known.",
        );
    }
    if report.truncated {
        incomplete = true;
    }
    let outcome = if incomplete {
        CheckOutcome::Incomplete
    } else if needs_publisher_review || !report.findings.is_empty() {
        CheckOutcome::Finding
    } else {
        CheckOutcome::Clear
    };
    push_check_status(&mut report, outcome);
    report
}

enum Signature {
    Apple,
    DeveloperId(Option<String>),
    AdHoc,
    Unsigned,
    Invalid,
}

fn signature(program: &str) -> Result<Signature, &'static str> {
    let output = match run_bounded_output(
        "/usr/bin/codesign",
        &["-dvv", program],
        COMMAND_TIMEOUT,
        MAX_COMMAND_OUTPUT_BYTES,
    ) {
        Ok(output) => format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ),
        Err(reason) => return Err(reason),
    };
    if output.contains("Authority=Apple") {
        Ok(Signature::Apple)
    } else if output.contains("Authority=Developer ID") {
        let team = output
            .lines()
            .find_map(|line| line.strip_prefix("TeamIdentifier="))
            .map(str::trim)
            .map(str::to_owned);
        Ok(Signature::DeveloperId(team))
    } else if output.contains("Signature=adhoc") {
        Ok(Signature::AdHoc)
    } else if output
        .to_ascii_lowercase()
        .contains("code object is not signed")
    {
        Ok(Signature::Unsigned)
    } else {
        Ok(Signature::Invalid)
    }
}

pub(super) fn is_apple_signed(program: &str) -> Result<bool, &'static str> {
    signature(program).map(|signature| matches!(signature, Signature::Apple))
}

fn notarized(program: &str) -> Result<Option<bool>, &'static str> {
    let output = run_bounded_output(
        "/usr/sbin/spctl",
        &["--assess", "--type", "execute", "-v", program],
        COMMAND_TIMEOUT,
        MAX_COMMAND_OUTPUT_BYTES,
    )?;
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .to_ascii_lowercase();
    if output.contains("accepted") {
        Ok(Some(true))
    } else if ["rejected", "denied", "unnotarized"]
        .iter()
        .any(|phrase| output.contains(phrase))
    {
        Ok(Some(false))
    } else {
        Ok(None)
    }
}

fn push_note_once(report: &mut Report, note: &str) {
    if !report.notes.iter().any(|existing| existing == note) {
        report.notes.push(note.to_owned());
    }
}

fn push_check_status(report: &mut Report, outcome: CheckOutcome) {
    let summary = match outcome {
        CheckOutcome::Clear => "LaunchAgent and LaunchDaemon scans completed with no review items.",
        CheckOutcome::Finding => {
            "Launch items need review; verify Developer ID publishers and review listed findings."
        }
        CheckOutcome::Incomplete => {
            "Launch item coverage is incomplete; see scan notes and review retained findings."
        }
    };
    report.check_statuses.push(CheckStatus {
        section: "Persistence",
        check: "LaunchAgents and LaunchDaemons",
        outcome,
        summary,
    });
}

fn signature_reason(reason: &str, run_at_load: bool) -> String {
    if run_at_load {
        format!("{reason}; RunAtLoad=true")
    } else {
        reason.to_owned()
    }
}

fn push_finding(report: &mut Report, label: &str, program: &str, reason: &str, score_penalty: u16) {
    let program = safe_text(program, 1024);
    let reason = safe_text(reason, 256);
    report.score_penalty = report.score_penalty.saturating_add(score_penalty);
    if report.findings.len() >= MAX_FINDINGS {
        if report.other_findings == 0 {
            push_note_once(
                report,
                "The Machunt LaunchAgent findings reached the display limit; additional items are hidden.",
            );
        }
        report.other_findings = report.other_findings.saturating_add(1);
        report.truncated = true;
        return;
    }
    report.findings.push(Finding {
        category: "Service",
        severity: "warning",
        title: "Suspicious service or launch daemon".to_owned(),
        detail: super::limited_text(
            &format!("{} → {} [{}]", safe_text(label, 256), program, reason),
            super::MAX_DETAIL_CHARS,
        ),
        path: Some(program),
    });
}

fn safe_text(value: &str, maximum: usize) -> String {
    let normalized = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    let normalized = normalized.trim();
    super::limited_text(normalized, maximum)
}

fn suspicious_location(program: &str) -> bool {
    program.starts_with("/tmp/")
        || program.starts_with("/private/tmp/")
        || program.starts_with("/var/tmp/")
        || program.contains("/Users/Shared/")
        || users_application_support_dotfile(program)
        || program.contains("/.hidden/")
}

fn users_application_support_dotfile(program: &str) -> bool {
    let Some(user_path) = program.strip_prefix("/Users/") else {
        return false;
    };
    let Some((username, remainder)) = user_path.split_once("/Library/Application Support/") else {
        return false;
    };
    !username.is_empty()
        && !username.contains('/')
        && remainder.starts_with('.')
        && !remainder.contains('/')
}
