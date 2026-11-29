#[cfg(target_os = "macos")]
use std::process::{Child, ExitStatus};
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
#[path = "machunt_audit/baseline.rs"]
mod baseline;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/browser_extensions.rs"]
mod browser_extensions;
#[path = "machunt_audit/cli.rs"]
mod cli;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/configuration_profiles.rs"]
mod configuration_profiles;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/environment_persistence.rs"]
mod environment_persistence;
#[path = "machunt_audit/export.rs"]
pub mod export;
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
#[path = "machunt_audit/network_connections.rs"]
mod network_connections;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/network_neighborhood.rs"]
mod network_neighborhood;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/network_settings.rs"]
mod network_settings;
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
#[path = "machunt_audit/quarantined_downloads.rs"]
mod quarantined_downloads;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/recent_configuration_files.rs"]
mod recent_configuration_files;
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
pub(crate) use system_posture::{read_application_firewall, ApplicationFirewallState};
#[cfg(target_os = "macos")]
#[path = "machunt_audit/tcc_access.rs"]
mod tcc_access;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/trusted_certificates.rs"]
mod trusted_certificates;
#[cfg(target_os = "macos")]
#[path = "machunt_audit/unified_log.rs"]
mod unified_log;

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
    #[cfg(target_os = "macos")]
    pub(crate) check_statuses: Vec<CheckStatus>,
    pub other_findings: usize,
    pub score: Option<u8>,
    pub grade: Option<String>,
    pub truncated: bool,
    pub deep_log_requested: bool,
    pub deep_log_incomplete: bool,
    pub baseline_snapshot: Option<Vec<String>>,
    pub(crate) score_penalty: u16,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckOutcome {
    Clear,
    Finding,
    Incomplete,
}

#[cfg(target_os = "macos")]
#[derive(Clone, Debug)]
pub(crate) struct CheckStatus {
    pub section: &'static str,
    pub check: &'static str,
    pub outcome: CheckOutcome,
    pub summary: &'static str,
}

#[derive(Clone, Copy, Default)]
struct NativeCollectorSkips {
    system_posture: bool,
    launch_persistence: bool,
    background_items: bool,
    persistence_misc: bool,
    configuration_profiles: bool,
    kernel_extensions: bool,
    running_processes: bool,
    hosts_mappings: bool,
    suid_files: bool,
    shell_startup: bool,
    known_iocs: bool,
    tcc_access: bool,
    accounts: bool,
    ssh_keys: bool,
    network_neighborhood: bool,
    security_updates: bool,
    environment_persistence: bool,
    trusted_certificates: bool,
}

#[derive(Clone, Copy, Default)]
struct CliScanOptions {
    include_deep_unified_log: bool,
    app_integration: bool,
    native: NativeCollectorSkips,
}

pub fn run_cli(arguments: &[std::ffi::OsString]) -> i32 {
    cli::run(arguments)
}

pub fn scan() -> Result<Report, String> {
    scan_with_options(false)
}

pub fn scan_with_options(include_deep_unified_log: bool) -> Result<Report, String> {
    scan_for_cli(CliScanOptions {
        include_deep_unified_log,
        ..CliScanOptions::default()
    })
}

fn scan_for_cli(options: CliScanOptions) -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = options;
        return Err("Machunt audits are available on macOS only.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos(options)
    }
}

pub fn accept_baseline(snapshot: &[String]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        return baseline::accept_current(snapshot);
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = snapshot;
        Err("Machunt baselines are available on macOS only.".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn scan_macos(options: CliScanOptions) -> Result<Report, String> {
    let privileged = unsafe { libc::geteuid() } == 0;
    let mut report = Report {
        notes: vec![if privileged {
            "Machunt completed with elevated privileges.".to_owned()
        } else {
            "Machunt ran without administrator privileges; visibility into some system-owned services and extensions may be limited.".to_owned()
        }],
        score: Some(100),
        grade: Some("A".to_owned()),
        ..Report::default()
    };
    let native = if options.app_integration {
        options.native
    } else {
        NativeCollectorSkips::default()
    };
    if options.app_integration {
        report.notes.push(
            "App-integration mode skipped Apple Events, persistent baselines, and standalone-only network, browser-extension, recent-file, and quarantined-download checks.".to_owned(),
        );
        let skipped = [
            (native.system_posture, "system posture"),
            (native.launch_persistence, "launch persistence"),
            (native.background_items, "background items"),
            (native.persistence_misc, "miscellaneous persistence"),
            (native.configuration_profiles, "configuration profiles"),
            (native.kernel_extensions, "kernel extensions"),
            (native.running_processes, "running processes"),
            (native.hosts_mappings, "Hosts-file mappings"),
            (native.suid_files, "SUID/SGID files"),
            (native.shell_startup, "shell startup"),
            (native.known_iocs, "known IOC paths"),
            (native.tcc_access, "TCC access"),
            (native.accounts, "local accounts"),
            (native.ssh_keys, "SSH keys"),
            (native.network_neighborhood, "network neighborhood"),
            (native.security_updates, "security updates"),
            (native.environment_persistence, "environment persistence"),
            (native.trusted_certificates, "trusted certificates"),
        ]
        .into_iter()
        .filter_map(|(enabled, name)| enabled.then_some(name))
        .collect::<Vec<_>>();
        if !skipped.is_empty() {
            report.notes.push(format!(
                "Native host integration owns these skipped checks: {}.",
                skipped.join(", ")
            ));
        }
    }
    if !native.system_posture {
        merge_native_report(&mut report, system_posture::scan());
    }
    if !native.launch_persistence {
        merge_native_report(&mut report, persistence::scan());
    }
    if !native.background_items {
        merge_native_report(&mut report, background_items::scan());
    }
    if !options.app_integration {
        merge_native_report(&mut report, browser_extensions::scan());
        merge_native_report(&mut report, quarantined_downloads::scan());
    }
    if !native.persistence_misc {
        merge_native_report(&mut report, persistence_misc::scan());
    }
    if !native.configuration_profiles {
        merge_native_report(&mut report, configuration_profiles::scan());
    }
    if !native.kernel_extensions {
        merge_native_report(&mut report, kernel_extensions::scan());
    }
    if !native.running_processes {
        merge_native_report(&mut report, running_processes::scan());
    }
    if !native.hosts_mappings {
        merge_native_report(&mut report, hosts_mappings::scan());
    }
    if !native.suid_files {
        merge_native_report(&mut report, suid_files::scan());
    }
    if !native.shell_startup {
        merge_native_report(&mut report, shell_startup::scan());
    }
    if !native.known_iocs {
        merge_native_report(&mut report, known_iocs::scan());
    }
    if !native.tcc_access {
        merge_native_report(&mut report, tcc_access::scan());
    }
    if !native.accounts {
        merge_native_report(&mut report, accounts::scan());
    }
    if !native.ssh_keys {
        merge_native_report(&mut report, ssh_keys::scan());
    }
    if !native.network_neighborhood {
        merge_native_report(&mut report, network_neighborhood::scan());
    }
    if !options.app_integration {
        merge_native_report(&mut report, network_settings::scan());
    }
    if !options.app_integration {
        merge_native_report(&mut report, network_connections::scan());
        merge_native_report(&mut report, recent_configuration_files::scan());
    }
    if !native.security_updates {
        merge_native_report(&mut report, security_updates::scan());
    }
    if !native.environment_persistence {
        merge_native_report(&mut report, environment_persistence::scan());
    }
    if !native.trusted_certificates {
        merge_native_report(&mut report, trusted_certificates::scan());
    }
    if !options.app_integration {
        merge_native_report(&mut report, baseline::scan());
    }
    if options.include_deep_unified_log {
        merge_native_report(&mut report, unified_log::scan());
    }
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
    report.deep_log_requested |= native.deep_log_requested;
    report.deep_log_incomplete |= native.deep_log_incomplete;
    if native.baseline_snapshot.is_some() {
        report.baseline_snapshot = native.baseline_snapshot.take();
    }
    report.notes.extend(native.notes);
    report.check_statuses.extend(native.check_statuses);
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
