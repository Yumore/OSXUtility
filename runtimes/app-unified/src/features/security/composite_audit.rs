#[cfg(target_os = "macos")]
use crate::{
    community_signatures, hosts, launch_items, machunt_audit, malware_markers, network_processes,
    permission_audit, platform, process_visibility, security,
};
#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
const MAX_TOTAL_SCAN_TIME: Duration = Duration::from_secs(15 * 60);
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 1_000;

#[derive(Clone, Debug)]
pub struct Section {
    pub name: &'static str,
    pub status: &'static str,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub severity: &'static str,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub path: Option<String>,
    pub message_key: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub sections: Vec<Section>,
    pub findings: Vec<Finding>,
    pub truncated: bool,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        Err("The BeagleX composite audit is available on macOS only.".to_owned())
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let started = Instant::now();
    let mut report = Report::default();
    scan_clamav(&mut report, started);
    scan_launch_items(&mut report, started);
    scan_network_processes(&mut report, started);
    scan_permissions(&mut report, started);
    scan_malware_markers(&mut report, started);
    scan_process_visibility(&mut report, started);
    scan_hosts_integrity(&mut report, started);
    scan_machunt(&mut report, started);
    report.findings.sort_by(|left, right| {
        severity_rank(right.severity)
            .cmp(&severity_rank(left.severity))
            .then_with(|| left.category.cmp(&right.category))
            .then_with(|| left.title.cmp(&right.title))
    });
    Ok(report)
}

#[cfg(target_os = "macos")]
fn scan_clamav(report: &mut Report, started: Instant) {
    if !check_time(report, started, "ClamAV") {
        return;
    }
    if platform::clamav_executable().is_none() {
        section(
            report,
            "ClamAV files",
            "unavailable",
            "ClamAV clamscan is not installed; file scanning was skipped.",
        );
        return;
    }
    if platform::clamav_database_directory().is_none()
        && community_signatures::active_database_directory().is_none()
    {
        section(
            report,
            "ClamAV files",
            "unavailable",
            "No ClamAV signature database is installed; file scanning was skipped.",
        );
        return;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let targets = [
        home.map(|home| home.join("Library/LaunchAgents")),
        Some(PathBuf::from("/Library/LaunchAgents")),
        Some(PathBuf::from("/Library/LaunchDaemons")),
        Some(PathBuf::from("/tmp")),
    ]
    .into_iter()
    .flatten()
    .filter(|path| path.exists())
    .collect::<Vec<_>>();
    if targets.is_empty() {
        section(
            report,
            "ClamAV files",
            "unavailable",
            "None of the configured common malware scan locations exists.",
        );
        return;
    }
    match security::scan_targets_read_only(&targets) {
        Ok(result) => {
            for threat in &result.summary.threats {
                finding(
                    report,
                    Finding {
                        severity: "critical",
                        category: "malware file".to_owned(),
                        title: threat.virus.clone(),
                        detail: "ClamAV reported a detection in a common malware scan location. Review the file before taking action.".to_owned(),
                        path: Some(threat.path.clone()),
                        message_key: None,
                    },
                );
            }
            let findings_truncated =
                result.summary.infected_files > result.summary.threats.len() as u64;
            let mut detail = format!(
                "Scanned {} file(s) across {} location(s); {} detection(s), ClamAV exit status {}.",
                result.summary.scanned_files,
                result.targets.len(),
                result.summary.infected_files,
                result
                    .exit_code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "unknown".to_owned())
            );
            if result.timed_out {
                detail.push_str(" Time limit reached.");
            }
            if result.signatures_outdated {
                detail.push_str(" Signatures are outdated.");
            }
            if findings_truncated {
                detail.push_str(" Detection list reached its 500-item limit.");
            }
            let status = if result.timed_out || result.truncated || findings_truncated {
                "partial"
            } else if matches!(result.exit_code, Some(0 | 1)) && result.signatures_outdated {
                "partial"
            } else if matches!(result.exit_code, Some(0 | 1)) {
                "complete"
            } else {
                "failed"
            };
            if findings_truncated {
                report.truncated = true;
            }
            if status == "failed" {
                if let Some(diagnostic) = first_diagnostic_line(&result.output) {
                    detail.push_str(" Diagnostic: ");
                    detail.push_str(&diagnostic);
                }
            }
            report.truncated |= result.timed_out || result.truncated;
            section(report, "ClamAV files", status, detail);
        }
        Err(error) => section(report, "ClamAV files", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_launch_items(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Launch item signatures") {
        return;
    }
    match launch_items::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: "warning",
                        category: item.category.to_owned(),
                        title: item.title.clone(),
                        detail: item.detail.clone(),
                        path: Some(item.launch_item_path.clone()),
                        message_key: item.message_key,
                    },
                );
            }
            let status =
                if result.truncated || result.skipped_items > 0 || !result.warnings.is_empty() {
                    "partial"
                } else {
                    "complete"
                };
            let mut detail = format!(
                "Reviewed {} active item(s), checked {} code signature(s), and found {} review item(s); {} skipped.",
                result.launch_items_reviewed,
                result.signatures_checked,
                result.findings.len(),
                result.skipped_items
            );
            if let Some(warning) = result.warnings.first() {
                detail.push_str(" ");
                detail.push_str(warning);
            }
            report.truncated |= result.truncated;
            section(report, "Launch item signatures", status, detail);
        }
        Err(error) => section(report, "Launch item signatures", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_network_processes(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Network process signatures") {
        return;
    }
    match network_processes::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: "warning",
                        category: "network process".to_owned(),
                        title: format!("PID {} requires signature review", item.pid),
                        detail: item.detail.clone(),
                        path: Some(item.path.clone()),
                        message_key: None,
                    },
                );
            }
            let status = if result.truncated || result.skipped_processes > 0 {
                "partial"
            } else {
                "complete"
            };
            report.truncated |= result.truncated;
            section(
                report,
                "Network process signatures",
                status,
                format!(
                    "Checked {} of {} established TCP process(es); {} review item(s), {} skipped.",
                    result.signatures_checked,
                    result.active_tcp_processes,
                    result.findings.len(),
                    result.skipped_processes
                ),
            );
        }
        Err(error) => section(report, "Network process signatures", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_permissions(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Sensitive permissions") {
        return;
    }
    match permission_audit::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: if item.application_path.is_some() {
                            "critical"
                        } else {
                            "info"
                        },
                        category: "sensitive permissions".to_owned(),
                        title: format!("{} sensitive permissions", item.bundle_identifier),
                        detail: format!("{}: {}", item.services.join(", "), item.detail),
                        path: item.application_path.clone(),
                        message_key: None,
                    },
                );
            }
            let status = if result.truncated {
                "partial"
            } else {
                "complete"
            };
            report.truncated |= result.truncated;
            section(
                report,
                "Sensitive permissions",
                status,
                format!(
                    "Read {} sensitive grant(s), reviewed {} app(s), and found {} item(s) for review.",
                    result.permission_records,
                    result.applications_reviewed,
                    result.findings.len()
                ),
            );
        }
        Err(error) => section(report, "Sensitive permissions", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_malware_markers(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Known malware path markers") {
        return;
    }
    match malware_markers::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: "warning",
                        category: "known malware path marker".to_owned(),
                        title: format!("Possible {} path marker", item.family),
                        detail: "A path marker matched; this does not prove the item is infected."
                            .to_owned(),
                        path: Some(item.path.display().to_string()),
                        message_key: None,
                    },
                );
            }
            let status = if result.truncated || result.skipped_entries > 0 {
                "partial"
            } else {
                "complete"
            };
            report.truncated |= result.truncated;
            section(
                report,
                "Known malware path markers",
                status,
                format!(
                    "Visited {} entry/entries, found {} possible marker(s), and skipped {}.",
                    result.scanned_entries,
                    result.findings.len(),
                    result.skipped_entries
                ),
            );
        }
        Err(error) => section(report, "Known malware path markers", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_process_visibility(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Process visibility cross-check") {
        return;
    }
    match process_visibility::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: "warning",
                        category: "process visibility".to_owned(),
                        title: format!("PID {} appeared only in {}", item.pid, item.source),
                        detail: "Persistent process-list difference; review with another scanner."
                            .to_owned(),
                        path: item.path.clone(),
                        message_key: None,
                    },
                );
            }
            let status = if result.truncated {
                "partial"
            } else {
                "complete"
            };
            report.truncated |= result.truncated;
            section(
                report,
                "Process visibility cross-check",
                status,
                format!(
                    "Compared {} libproc and {} /bin/ps process IDs; {} persistent difference(s).",
                    result.libproc_process_count,
                    result.ps_process_count,
                    result.findings.len()
                ),
            );
        }
        Err(error) => section(report, "Process visibility cross-check", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_hosts_integrity(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Hosts integrity") {
        return;
    }
    match hosts::inspect_integrity() {
        Ok(result) => {
            let (status, detail, issue) = match result.status {
                hosts::IntegrityStatus::Intact => (
                    "complete",
                    "The OSXUtility-managed Hosts block matches a saved fingerprint.".to_owned(),
                    false,
                ),
                hosts::IntegrityStatus::NotManaged => (
                    "complete",
                    "No OSXUtility-managed Hosts block is present.".to_owned(),
                    false,
                ),
                hosts::IntegrityStatus::MissingFingerprint => (
                    "partial",
                    "A managed Hosts block exists, but there is no saved fingerprint baseline."
                        .to_owned(),
                    true,
                ),
                hosts::IntegrityStatus::InvalidMarkers => (
                    "partial",
                    "The managed Hosts block markers are invalid or duplicated.".to_owned(),
                    true,
                ),
                hosts::IntegrityStatus::Changed => (
                    "partial",
                    "The managed Hosts block differs from its saved fingerprint.".to_owned(),
                    true,
                ),
            };
            if issue {
                finding(
                    report,
                    Finding {
                        severity: "warning",
                        category: "Hosts integrity".to_owned(),
                        title: result.status.label().to_owned(),
                        detail: detail.clone(),
                        path: Some("/etc/hosts".to_owned()),
                        message_key: None,
                    },
                );
            }
            section(report, "Hosts integrity", status, detail);
        }
        Err(error) => section(report, "Hosts integrity", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn scan_machunt(report: &mut Report, started: Instant) {
    if !check_time(report, started, "Machunt system audit") {
        return;
    }
    match machunt_audit::scan() {
        Ok(result) => {
            for item in &result.findings {
                finding(
                    report,
                    Finding {
                        severity: item.severity,
                        category: item.category.to_owned(),
                        title: item.title.clone(),
                        detail: item.detail.clone(),
                        path: item.path.clone(),
                        message_key: None,
                    },
                );
            }
            let limited = result.truncated
                || result.other_findings > 0
                || result
                    .notes
                    .iter()
                    .any(|note| note.contains("without administrator privileges"));
            let mut detail = format!(
                "Machunt score {} ({}) with {} mapped finding(s); {} additional finding(s) were not mapped.",
                result
                    .score
                    .map(|score| score.to_string())
                    .unwrap_or_else(|| "unknown".to_owned()),
                result.grade.as_deref().unwrap_or("no grade"),
                result.findings.len(),
                result.other_findings
            );
            for note in result.notes.iter().take(2) {
                detail.push_str(" ");
                detail.push_str(note);
            }
            let status = if limited { "partial" } else { "complete" };
            report.truncated |= result.truncated;
            section(report, "Machunt system audit", status, detail);
        }
        Err(error) => section(report, "Machunt system audit", "failed", error),
    }
}

#[cfg(target_os = "macos")]
fn check_time(report: &mut Report, started: Instant, name: &'static str) -> bool {
    if started.elapsed() < MAX_TOTAL_SCAN_TIME {
        return true;
    }
    report.truncated = true;
    section(
        report,
        name,
        "skipped",
        "The composite audit reached its 15-minute total time limit before this check started.",
    );
    false
}

#[cfg(target_os = "macos")]
fn section(
    report: &mut Report,
    name: &'static str,
    status: &'static str,
    detail: impl Into<String>,
) {
    report.sections.push(Section {
        name,
        status,
        detail: detail.into(),
    });
}

#[cfg(target_os = "macos")]
fn finding(report: &mut Report, finding: Finding) {
    if report.findings.len() < MAX_FINDINGS {
        report.findings.push(finding);
    } else {
        report.truncated = true;
    }
}

#[cfg(target_os = "macos")]
fn severity_rank(severity: &str) -> u8 {
    match severity {
        "critical" => 2,
        "warning" => 1,
        _ => 0,
    }
}

#[cfg(target_os = "macos")]
fn first_diagnostic_line(output: &str) -> Option<String> {
    let source = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let mut characters = source.chars().filter(|character| !character.is_control());
    let mut line = characters.by_ref().take(512).collect::<String>();
    if line.is_empty() {
        return None;
    }
    if characters.next().is_some() {
        line.push('…');
    }
    Some(line)
}
