#[cfg(target_os = "macos")]
use std::os::unix::process::CommandExt;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[path = "machunt_audit/finding.rs"]
mod finding;
pub use finding::Finding;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/accounts.rs"]
mod accounts;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/background_items.rs"]
mod background_items;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/configuration_profiles.rs"]
mod configuration_profiles;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/environment_persistence.rs"]
mod environment_persistence;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/hosts_mappings.rs"]
mod hosts_mappings;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/kernel_extensions.rs"]
mod kernel_extensions;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/known_iocs.rs"]
mod known_iocs;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/network_neighborhood.rs"]
mod network_neighborhood;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/persistence.rs"]
mod persistence;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/persistence_misc.rs"]
mod persistence_misc;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/process.rs"]
mod process;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/running_processes.rs"]
mod running_processes;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/security_updates.rs"]
mod security_updates;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/shell_startup.rs"]
mod shell_startup;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/ssh_keys.rs"]
mod ssh_keys;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/suid_files.rs"]
mod suid_files;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/system_posture.rs"]
mod system_posture;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/tcc_access.rs"]
mod tcc_access;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/trusted_certificates.rs"]
mod trusted_certificates;

#[cfg(target_os = "macos")]
const MAX_SCAN_TIME: Duration = Duration::from_secs(180);
#[cfg(target_os = "macos")]
const MAX_SUMMARY_BYTES: u64 = 2 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 300;
#[cfg(target_os = "macos")]
const MAX_DETAIL_CHARS: usize = 512;

#[cfg(target_os = "macos")]
const SIGKILL: i32 = 9;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub notes: Vec<String>,
    pub other_findings: usize,
    pub score: Option<u8>,
    pub grade: Option<String>,
    pub truncated: bool,
    pub(crate) score_penalty: u16,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("Machunt audits are available on macOS only.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let script = machunt_script_path()?;
    let work_directory = tempfile::Builder::new()
        .prefix("OSXUtility-Machunt-")
        .tempdir()
        .map_err(|error| format!("Could not prepare a private Machunt work directory: {error}"))?;
    let work_path = work_directory.path();
    let mut command = Command::new("/bin/bash");
    command
        .arg(&script)
        .args([
            "--json",
            "--redact",
            "--no-desktop",
            "--app-integration",
            "--native-system-posture",
            "--native-launch-persistence",
            "--native-background-items",
            "--native-persistence-misc",
            "--native-configuration-profiles",
            "--native-kernel-extensions",
            "--native-running-processes",
            "--native-hosts-mappings",
            "--native-suid-files",
            "--native-shell-startup",
            "--native-known-iocs",
            "--native-tcc-access",
            "--native-accounts",
            "--native-ssh-keys",
            "--native-network-neighborhood",
            "--native-security-updates",
            "--native-environment-persistence",
            "--native-trusted-certificates",
        ])
        .current_dir(work_path)
        .env("TMPDIR", work_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start Machunt: {error}"))?;
    let (status, timed_out) = wait_bounded(&mut child, MAX_SCAN_TIME)?;
    if timed_out {
        return Err("Machunt exceeded its 180-second safety limit.".to_owned());
    }
    if !status.success() {
        return Err(format!(
            "Machunt exited with status {}.",
            status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "terminated by signal".to_owned())
        ));
    }

    let summary = find_summary(work_path)?;
    let metadata = std::fs::symlink_metadata(&summary)
        .map_err(|error| format!("Could not inspect the Machunt summary: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("Machunt summary was not a regular file.".to_owned());
    }
    if metadata.len() > MAX_SUMMARY_BYTES {
        return Err("Machunt summary exceeded the 2 MiB safety limit.".to_owned());
    }
    let bytes = std::fs::read(&summary)
        .map_err(|error| format!("Could not read the Machunt summary: {error}"))?;
    let mut report = parse_summary(&bytes)?;
    merge_native_report(&mut report, system_posture::scan());
    merge_native_report(&mut report, persistence::scan());
    merge_native_report(&mut report, background_items::scan());
    merge_native_report(&mut report, persistence_misc::scan());
    merge_native_report(&mut report, configuration_profiles::scan());
    merge_native_report(&mut report, kernel_extensions::scan());
    merge_native_report(&mut report, running_processes::scan());
    merge_native_report(&mut report, hosts_mappings::scan());
    merge_native_report(&mut report, suid_files::scan());
    merge_native_report(&mut report, shell_startup::scan());
    merge_native_report(&mut report, known_iocs::scan());
    merge_native_report(&mut report, tcc_access::scan());
    merge_native_report(&mut report, accounts::scan());
    merge_native_report(&mut report, ssh_keys::scan());
    merge_native_report(&mut report, network_neighborhood::scan());
    merge_native_report(&mut report, security_updates::scan());
    merge_native_report(&mut report, environment_persistence::scan());
    merge_native_report(&mut report, trusted_certificates::scan());
    Ok(report)
}

#[cfg(target_os = "macos")]
fn merge_native_report(report: &mut Report, mut native: Report) {
    for finding in native.findings.drain(..) {
        if report.findings.len() < MAX_FINDINGS {
            report.findings.push(finding);
        } else {
            report.other_findings = report.other_findings.saturating_add(1);
            report.truncated = true;
        }
    }
    report.other_findings = report.other_findings.saturating_add(native.other_findings);
    report.truncated |= native.truncated;
    report.notes.extend(native.notes);
    if let Some(score) = report.score {
        let updated = score.saturating_sub(native.score_penalty.min(u8::MAX as u16) as u8);
        report.score = Some(updated);
        report.grade = Some(grade_for_score(updated).to_owned());
    }
    report.findings.sort_by(|left, right| {
        severity_rank(right.severity)
            .cmp(&severity_rank(left.severity))
            .then_with(|| left.category.cmp(&right.category))
            .then_with(|| left.title.cmp(&right.title))
    });
}

#[cfg(target_os = "macos")]
fn machunt_script_path() -> Result<PathBuf, String> {
    let packaged_script = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .and_then(|macos_directory| macos_directory.parent().map(Path::to_path_buf))
        .map(|contents| contents.join("Resources/machunt.sh"));
    if let Some(path) = packaged_script.filter(|path| path.is_file()) {
        return Ok(path);
    }
    let source_script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../OSXUtility/Resources/machunt.sh");
    if source_script.is_file() {
        return Ok(source_script);
    }
    Err("The bundled MIT-licensed Machunt v2.0.0 script was not found.".to_owned())
}

#[cfg(target_os = "macos")]
fn find_summary(work_directory: &Path) -> Result<PathBuf, String> {
    let mut summaries = std::fs::read_dir(work_directory)
        .map_err(|error| format!("Could not inspect the Machunt work directory: {error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("machunt_summary_") && name.ends_with(".json"))
        })
        .collect::<Vec<_>>();
    summaries.sort();
    summaries
        .pop()
        .ok_or_else(|| "Machunt did not produce a JSON summary.".to_owned())
}

#[cfg(target_os = "macos")]
fn parse_summary(bytes: &[u8]) -> Result<Report, String> {
    let summary: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("Machunt returned invalid JSON: {error}"))?;
    if summary.get("tool").and_then(serde_json::Value::as_str) != Some("machunt") {
        return Err("Machunt returned an unexpected summary format.".to_owned());
    }
    let privileged = summary
        .get("privileged")
        .and_then(serde_json::Value::as_bool)
        .ok_or("Machunt summary did not include privilege status.")?;
    let records = summary
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or("Machunt summary did not include a findings list.")?;
    let mut findings = Vec::new();
    let mut truncated = false;
    let mut other_findings = 0usize;
    for record in records {
        let Some(finding) = parse_finding(record) else {
            other_findings = other_findings.saturating_add(1);
            continue;
        };
        if findings.len() >= MAX_FINDINGS {
            truncated = true;
            break;
        }
        findings.push(finding);
    }
    findings.sort_by(|left, right| {
        severity_rank(right.severity)
            .cmp(&severity_rank(left.severity))
            .then_with(|| left.category.cmp(right.category))
            .then_with(|| left.title.cmp(&right.title))
    });
    let notes = if privileged {
        vec!["Machunt completed with elevated privileges.".to_owned()]
    } else {
        vec!["Machunt ran without administrator privileges; visibility into some system-owned services and extensions may be limited.".to_owned()]
    };
    Ok(Report {
        findings,
        notes,
        other_findings,
        score: summary
            .get("score")
            .and_then(serde_json::Value::as_u64)
            .and_then(|score| u8::try_from(score).ok()),
        grade: summary
            .get("grade")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
        truncated,
        score_penalty: 0,
    })
}

#[cfg(target_os = "macos")]
fn grade_for_score(score: u8) -> &'static str {
    match score {
        90..=100 => "A",
        80..=89 => "B",
        70..=79 => "C",
        60..=69 => "D",
        _ => "F",
    }
}

#[cfg(target_os = "macos")]
fn parse_finding(record: &serde_json::Value) -> Option<Finding> {
    let module = record.get("module")?.as_str()?.to_lowercase();
    let (category, title) = if module.contains("launchagents & launchdaemons") {
        ("Service", "Suspicious service or launch daemon".to_owned())
    } else if module.contains("login items & background tasks") {
        let message = record.get("message")?.as_str()?;
        let title = message
            .strip_prefix("Registered background item:")
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| limited_text(value, 256))
            .unwrap_or_else(|| "Startup item requires review".to_owned());
        ("Startup item", title)
    } else if module.contains("kernel & system extensions") {
        (
            "Driver",
            "Third-party kernel or system extension".to_owned(),
        )
    } else if module.contains("running processes") {
        ("Rootkit", "Suspicious running process".to_owned())
    } else if module.contains("dns & hosts file tampering") {
        ("Hosts", "Custom Hosts mapping".to_owned())
    } else {
        return None;
    };
    let severity = match record
        .get("severity")?
        .as_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "crit" => "critical",
        "high" | "med" => "warning",
        _ => "info",
    };
    let message = record.get("message")?.as_str()?;
    let detail = if category == "Startup item" && message.starts_with("Registered background item:")
    {
        "Registered macOS background item. Review its publisher and status in System Settings → General → Login Items.".to_owned()
    } else {
        limited_text(message, MAX_DETAIL_CHARS)
    };
    Some(Finding {
        category,
        severity,
        title,
        detail,
        path: (category == "Hosts").then(|| "/etc/hosts".to_owned()),
    })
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
fn limited_text(value: &str, maximum: usize) -> String {
    let mut characters = value.chars();
    let prefix = characters.by_ref().take(maximum).collect::<String>();
    if characters.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

#[cfg(target_os = "macos")]
fn wait_bounded(child: &mut Child, timeout: Duration) -> Result<(ExitStatus, bool), String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(None) => {
                terminate_group(child);
                return child
                    .wait()
                    .map(|status| (status, true))
                    .map_err(|error| format!("Could not stop timed-out Machunt: {error}"));
            }
            Err(error) => {
                terminate_group(child);
                let _ = child.wait();
                return Err(format!("Could not wait for Machunt: {error}"));
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn terminate_group(child: &mut Child) {
    if let Ok(process_group) = i32::try_from(child.id()) {
        if process_group > 0 {
            unsafe {
                kill(-process_group, SIGKILL);
            }
        }
    }
    let _ = child.kill();
}

#[cfg(target_os = "macos")]
#[link(name = "System")]
unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}
