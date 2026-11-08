#[cfg(target_os = "macos")]
use crate::startup_macos::{self, MacStartupKind};
#[cfg(target_os = "macos")]
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "macos")]
const MAX_LAUNCH_ITEMS: usize = 500;
#[cfg(target_os = "macos")]
const MAX_SIGNATURE_CHECKS: usize = 100;
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 200;
#[cfg(target_os = "macos")]
const MAX_WARNINGS: usize = 100;

#[derive(Clone, Debug)]
pub struct Finding {
    pub category: &'static str,
    pub title: String,
    pub detail: String,
    pub launch_item_path: String,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub launch_items_reviewed: usize,
    pub signatures_checked: usize,
    pub skipped_items: usize,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        Err("Launch-item signature checks are available on macOS only.".to_owned())
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let started = Instant::now();
    let startup = startup_macos::scan_for_security_audit()?;
    let mut report = Report {
        warnings: startup.warnings,
        truncated: startup.truncated,
        ..Report::default()
    };
    let mut signature_limit_reported = false;

    for item in startup.items {
        if item.kind == MacStartupKind::AppLogin || !item.enabled {
            continue;
        }
        if started.elapsed() >= MAX_SCAN_TIME || report.launch_items_reviewed >= MAX_LAUNCH_ITEMS {
            report.truncated = true;
            report
                .warnings
                .push("Launch-item audit reached its time or item limit.".to_owned());
            break;
        }
        report.launch_items_reviewed = report.launch_items_reviewed.saturating_add(1);

        if item.parse_failed {
            report.skipped_items = report.skipped_items.saturating_add(1);
            continue;
        }

        let Some(executable) = item.executable.as_deref() else {
            push_finding(
                &mut report,
                Finding {
                    category: category(item.kind),
                    title: format!("{} has no executable entry", item.label),
                    detail: format!(
                        "The {} plist does not specify Program or ProgramArguments.",
                        item.kind.label()
                    ),
                    launch_item_path: item.location,
                },
            );
            continue;
        };
        if executable.chars().any(char::is_control) {
            report.skipped_items = report.skipped_items.saturating_add(1);
            report.warnings.push(format!(
                "Skipped {} because its executable path contains control characters.",
                item.label
            ));
            continue;
        }
        if !Path::new(executable).exists() {
            push_finding(
                &mut report,
                Finding {
                    category: category(item.kind),
                    title: format!("{} points to a missing binary", item.label),
                    detail: format!("Executable path: {executable}"),
                    launch_item_path: item.location,
                },
            );
            continue;
        }

        if report.signatures_checked >= MAX_SIGNATURE_CHECKS {
            report.skipped_items = report.skipped_items.saturating_add(1);
            report.truncated = true;
            if !signature_limit_reported {
                report
                    .warnings
                    .push("Launch-item audit reached its code-signature check limit.".to_owned());
                signature_limit_reported = true;
            }
            continue;
        }
        report.signatures_checked = report.signatures_checked.saturating_add(1);
        match verify_signature(executable, started) {
            SignatureStatus::Valid => {}
            SignatureStatus::Unsigned => push_finding(
                &mut report,
                Finding {
                    category: category(item.kind),
                    title: format!(
                        "{} starts a binary with an unsigned or unverifiable signature",
                        item.label
                    ),
                    detail: format!("{}: {executable}", item.kind.label()),
                    launch_item_path: item.location,
                },
            ),
            SignatureStatus::TimedOut => {
                report.skipped_items = report.skipped_items.saturating_add(1);
                report.truncated = true;
                report.warnings.push(format!(
                    "Code-signature verification timed out for {}.",
                    item.label
                ));
            }
            SignatureStatus::Unavailable => {
                report.skipped_items = report.skipped_items.saturating_add(1);
                report.warnings.push(format!(
                    "Could not run code-signature verification for {}.",
                    item.label
                ));
            }
        }
    }
    if report.warnings.len() > MAX_WARNINGS {
        report.warnings.truncate(MAX_WARNINGS - 1);
        report
            .warnings
            .push("Additional launch-item scan warnings were omitted.".to_owned());
        report.truncated = true;
    }
    Ok(report)
}

#[cfg(target_os = "macos")]
fn category(kind: MacStartupKind) -> &'static str {
    match kind {
        MacStartupKind::SystemDaemon => "service",
        MacStartupKind::UserAgent | MacStartupKind::SystemAgent => "startup item",
        MacStartupKind::AppLogin => "application",
    }
}

#[cfg(target_os = "macos")]
fn push_finding(report: &mut Report, finding: Finding) {
    if report.findings.len() < MAX_FINDINGS {
        report.findings.push(finding);
    } else {
        report.truncated = true;
    }
}

#[cfg(target_os = "macos")]
enum SignatureStatus {
    Valid,
    Unsigned,
    TimedOut,
    Unavailable,
}

#[cfg(target_os = "macos")]
fn verify_signature(path: &str, started: Instant) -> SignatureStatus {
    if started.elapsed() >= MAX_SCAN_TIME {
        return SignatureStatus::TimedOut;
    }
    let mut child = match Command::new("/usr/bin/codesign")
        .arg("-v")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return SignatureStatus::Unavailable,
    };
    let command_started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    SignatureStatus::Valid
                } else {
                    SignatureStatus::Unsigned
                };
            }
            Ok(None)
                if command_started.elapsed() < COMMAND_TIMEOUT
                    && started.elapsed() < MAX_SCAN_TIME =>
            {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return SignatureStatus::TimedOut;
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return SignatureStatus::Unavailable;
            }
        }
    }
}
