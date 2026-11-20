use super::{CheckOutcome, CheckStatus, Finding, Report};
use std::time::Duration;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_COMMAND_OUTPUT_BYTES: u64 = 256 * 1024;

pub(super) fn scan() -> Report {
    let mut report = Report::default();
    inspect_status(
        &mut report,
        "/usr/bin/csrutil",
        &["status"],
        &["system integrity protection status: enabled"],
        &["system integrity protection status: disabled"],
        "SIP",
        "System Integrity Protection (SIP): enabled",
        "critical",
        "System Integrity Protection (SIP) is disabled.",
    );
    inspect_status(
        &mut report,
        "/usr/bin/fdesetup",
        &["status"],
        &["filevault is on"],
        &["filevault is off"],
        "FileVault",
        "FileVault disk encryption: On",
        "warning",
        "FileVault disk encryption is off.",
    );
    inspect_status(
        &mut report,
        "/usr/libexec/ApplicationFirewall/socketfilterfw",
        &["--getglobalstate"],
        &["firewall is enabled", "state = 1"],
        &["firewall is disabled", "state = 0"],
        "Application Firewall",
        "Application Firewall: enabled",
        "warning",
        "The macOS Application Firewall is disabled.",
    );
    inspect_status(
        &mut report,
        "/usr/sbin/spctl",
        &["--status"],
        &["assessments enabled"],
        &["assessments disabled"],
        "Gatekeeper",
        "Gatekeeper: enabled",
        "critical",
        "Gatekeeper assessments are disabled.",
    );
    inspect_status(
        &mut report,
        "/usr/sbin/systemsetup",
        &["-getremotelogin"],
        &["remote login: off"],
        &["remote login: on"],
        "Remote Login",
        "Remote Login (SSH): off",
        "warning",
        "Remote Login (SSH) is on; confirm that you enabled it.",
    );
    inspect_remote_management(&mut report);
    report
}

fn inspect_status(
    report: &mut Report,
    executable: &str,
    arguments: &[&str],
    clear_phrases: &[&str],
    finding_phrases: &[&str],
    check: &'static str,
    clear_summary: &'static str,
    severity: &'static str,
    finding_detail: &'static str,
) {
    let output = match run_bounded(executable, arguments) {
        Ok(output) => output,
        Err(reason) => {
            report.notes.push(format!(
                "A Rust system posture check could not read {}: {reason}",
                command_label(executable)
            ));
            push_check_status(
                report,
                check,
                CheckOutcome::Incomplete,
                "Status could not be determined; see scan notes.",
            );
            return;
        }
    };
    let output = output.to_ascii_lowercase();
    if clear_phrases.iter().any(|phrase| output.contains(phrase)) {
        push_check_status(report, check, CheckOutcome::Clear, clear_summary);
        return;
    }
    if finding_phrases.iter().any(|phrase| output.contains(phrase)) {
        report.findings.push(Finding {
            category: "System security posture",
            severity,
            title: command_label(executable).to_owned(),
            detail: finding_detail.to_owned(),
            path: None,
        });
        report.score_penalty = report
            .score_penalty
            .saturating_add(if severity == "critical" { 30 } else { 4 });
        push_check_status(report, check, CheckOutcome::Finding, finding_detail);
        return;
    }
    report.notes.push(format!(
        "A Rust system posture check returned an unrecognized status for {}.",
        command_label(executable)
    ));
    push_check_status(
        report,
        check,
        CheckOutcome::Incomplete,
        "Status could not be determined; see scan notes.",
    );
}

fn inspect_remote_management(report: &mut Report) {
    match run_bounded("/bin/launchctl", &["list"]) {
        Ok(output) => {
            let output = output.to_ascii_lowercase();
            if output.contains("ardagent") || output.contains("screensharing") {
                report.findings.push(Finding {
                    category: "System security posture",
                    severity: "warning",
                    title: "Remote management agent is loaded".to_owned(),
                    detail: "A Screen Sharing or Remote Management agent is loaded; confirm that you enabled it.".to_owned(),
                    path: None,
                });
                report.score_penalty = report.score_penalty.saturating_add(4);
                push_check_status(
                    report,
                    "Remote Management",
                    CheckOutcome::Finding,
                    "A Screen Sharing or Remote Management agent is loaded.",
                );
            } else {
                push_check_status(
                    report,
                    "Remote Management",
                    CheckOutcome::Clear,
                    "No remote management agent loaded",
                );
            }
        }
        Err(reason) => {
            report.notes.push(format!(
                "A Rust system posture check could not read launch services: {reason}"
            ));
            push_check_status(
                report,
                "Remote Management",
                CheckOutcome::Incomplete,
                "Agent status could not be determined; see scan notes.",
            );
        }
    }
}

fn push_check_status(
    report: &mut Report,
    check: &'static str,
    outcome: CheckOutcome,
    summary: &'static str,
) {
    report.check_statuses.push(CheckStatus {
        section: "System Security Posture",
        check,
        outcome,
        summary,
    });
}

fn run_bounded(executable: &str, arguments: &[&str]) -> Result<String, &'static str> {
    let output = super::process::run_bounded_output(
        executable,
        arguments,
        COMMAND_TIMEOUT,
        MAX_COMMAND_OUTPUT_BYTES,
    )?;
    if !output.success {
        return Err("the system command returned an error");
    }
    String::from_utf8(output.stdout).map_err(|_| "the system command output was not UTF-8")
}

fn command_label(executable: &str) -> &'static str {
    match executable {
        "/usr/bin/csrutil" => "System Integrity Protection",
        "/usr/bin/fdesetup" => "FileVault",
        "/usr/libexec/ApplicationFirewall/socketfilterfw" => "Application Firewall",
        "/usr/sbin/spctl" => "Gatekeeper",
        "/usr/sbin/systemsetup" => "Remote Login",
        _ => "system posture",
    }
}
