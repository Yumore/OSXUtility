use super::process::run_bounded_output;
use super::{Finding, Report};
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
            return report;
        }
    };
    if !startup.warnings.is_empty() {
        report.notes.push(format!(
            "The Rust LaunchAgent scan reported {} warning(s).",
            startup.warnings.len()
        ));
    }
    if startup.truncated {
        report.notes.push(
            "The Rust LaunchAgent scan reached a safety limit; some items may not have been inspected."
                .to_owned(),
        );
    }

    let started = std::time::Instant::now();
    for item in startup.items.into_iter().filter(|item| item.enabled) {
        if started.elapsed().saturating_add(Duration::from_secs(8)) > MAX_PERSISTENCE_SCAN_TIME {
            report.truncated = true;
            report.notes.push(
                "The Rust LaunchAgent signature scan reached its time limit; some items may not have been inspected."
                    .to_owned(),
            );
            break;
        }
        let Some(program) = item.audit_program else {
            continue;
        };
        if program.is_empty() {
            continue;
        }
        if program.len() > 4096 {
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
                Err(_) => push_note_once(
                    &mut report,
                    "A Developer ID notarization check could not complete.",
                ),
                Ok(Some(true) | None) => {}
            },
            Ok(Signature::AdHoc) => push_finding(
                &mut report,
                audit_label,
                &program,
                "AD-HOC signed — common in malware",
                12,
            ),
            Ok(Signature::Unsigned) => {
                push_finding(&mut report, audit_label, &program, "UNSIGNED", 12)
            }
            Ok(Signature::Invalid) => push_finding(
                &mut report,
                audit_label,
                &program,
                "signature INVALID/broken",
                12,
            ),
            Err(_) => push_note_once(
                &mut report,
                "A code-signature check could not complete; that item was not classified.",
            ),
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
        Err("the system command is unavailable") => return Ok(Signature::Invalid),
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

fn push_finding(report: &mut Report, label: &str, program: &str, reason: &str, score_penalty: u16) {
    let program = safe_text(program, 1024);
    let reason = safe_text(reason, 256);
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
    report.score_penalty = report.score_penalty.saturating_add(score_penalty);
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
