#[cfg(target_os = "macos")]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(target_os = "macos")]
use std::io::Read;
#[cfg(target_os = "macos")]
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
#[path = "permission_audit/command_output.rs"]
mod command_output;
#[cfg(target_os = "macos")]
use command_output::CommandOutput;
#[path = "permission_audit/finding.rs"]
mod finding;
pub use finding::Finding;

#[cfg(target_os = "macos")]
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "macos")]
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_DETAIL_CHARS: usize = 512;
#[cfg(target_os = "macos")]
const MAX_APPLICATIONS: usize = 500;
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub permission_records: usize,
    pub applications_reviewed: usize,
    pub truncated: bool,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("Sensitive permission audits are available on macOS only.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let home = std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's home directory is unavailable.")?;
    let database = home.join("Library/Application Support/com.apple.TCC/TCC.db");
    std::fs::File::open(&database).map_err(|error| {
        format!(
            "Permission database is not readable; grant Full Disk Access to OSXUtility to inspect sensitive app permissions: {error}"
        )
    })?;

    let started = Instant::now();
    let schema = run_sqlite(&database, "PRAGMA table_info(access);")?;
    if schema.truncated {
        return Err("The permission database schema output exceeded its safety limit.".to_owned());
    }
    if !schema.status.success() {
        return Err(command_error(
            "sqlite3 could not inspect the permission database",
            &schema,
        ));
    }
    let columns = String::from_utf8_lossy(&schema.stdout)
        .lines()
        .filter_map(|line| line.split('|').nth(1))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    let granted_expression = if columns.contains("auth_value") {
        "auth_value = 2"
    } else if columns.contains("allowed") {
        "allowed = 1"
    } else {
        return Err(
            "The TCC permission database has an unsupported authorization schema.".to_owned(),
        );
    };
    if !["client", "service", "client_type"]
        .iter()
        .all(|column| columns.contains(*column))
    {
        return Err("The TCC permission database is missing required columns.".to_owned());
    }

    let query = format!(
        "SELECT client, service FROM access WHERE ({granted_expression}) AND client_type = 0 AND service IN ('kTCCServiceSystemPolicyAllFiles','kTCCServiceMicrophone','kTCCServiceCamera','kTCCServiceScreenCapture','kTCCServiceAccessibility');"
    );
    let permissions = run_sqlite(&database, &query)?;
    if permissions.truncated {
        return Err("Permission records exceeded the 2 MiB safety limit.".to_owned());
    }
    if !permissions.status.success() {
        return Err(command_error(
            "sqlite3 could not read permission records",
            &permissions,
        ));
    }

    let mut services_by_bundle = BTreeMap::<String, BTreeSet<String>>::new();
    let mut permission_records = 0usize;
    for line in String::from_utf8_lossy(&permissions.stdout).lines() {
        let Some((bundle_identifier, service_id)) = line.split_once('|') else {
            continue;
        };
        let Some(service_name) = service_name(service_id) else {
            continue;
        };
        if !valid_bundle_identifier(bundle_identifier) {
            continue;
        }
        permission_records = permission_records.saturating_add(1);
        services_by_bundle
            .entry(bundle_identifier.to_owned())
            .or_default()
            .insert(service_name.to_owned());
    }

    let candidates = services_by_bundle
        .into_iter()
        .filter(|(_, services)| services.len() >= 2)
        .collect::<Vec<_>>();
    let mut report = Report {
        permission_records,
        truncated: candidates.len() > MAX_APPLICATIONS,
        ..Report::default()
    };
    for (bundle_identifier, services) in candidates.into_iter().take(MAX_APPLICATIONS) {
        if started.elapsed() >= MAX_SCAN_TIME || report.findings.len() >= MAX_FINDINGS {
            report.truncated = true;
            break;
        }
        report.applications_reviewed = report.applications_reviewed.saturating_add(1);
        let service_names = services.into_iter().collect::<Vec<_>>();
        match application_path(&bundle_identifier) {
            Ok(Some(path)) => match verify_signature(&path) {
                Ok(output) => {
                    report.truncated |= output.truncated;
                    if output.status.success() && !output.timed_out {
                        continue;
                    }
                    let reason = diagnostic(&output);
                    report.findings.push(Finding {
                        bundle_identifier,
                        services: service_names,
                        application_path: Some(path),
                        detail: if output.timed_out {
                            "Code-signature verification timed out; review this app.".to_owned()
                        } else if reason.is_empty() {
                            "The app holds multiple sensitive permissions and its signature is unsigned or unverifiable.".to_owned()
                        } else {
                            format!("The app holds multiple sensitive permissions and its signature is unsigned or unverifiable: {reason}")
                        },
                    });
                }
                Err(error) => report.findings.push(Finding {
                    bundle_identifier,
                    services: service_names,
                    application_path: Some(path),
                    detail: format!("Could not verify the app's code signature: {error}"),
                }),
            },
            Ok(None) => report.findings.push(Finding {
                bundle_identifier,
                services: service_names,
                application_path: None,
                detail: "The app holds multiple sensitive permissions but Spotlight did not locate its .app bundle.".to_owned(),
            }),
            Err(error) => {
                report.truncated |= error.contains("safety limit");
                report.findings.push(Finding {
                    bundle_identifier,
                    services: service_names,
                    application_path: None,
                    detail: format!("The app holds multiple sensitive permissions but could not be located: {error}"),
                });
            }
        }
    }
    Ok(report)
}

#[cfg(target_os = "macos")]
fn service_name(service_id: &str) -> Option<&'static str> {
    match service_id {
        "kTCCServiceSystemPolicyAllFiles" => Some("Full Disk Access"),
        "kTCCServiceMicrophone" => Some("Microphone"),
        "kTCCServiceCamera" => Some("Camera"),
        "kTCCServiceScreenCapture" => Some("Screen Recording"),
        "kTCCServiceAccessibility" => Some("Accessibility"),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn valid_bundle_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

#[cfg(target_os = "macos")]
fn run_sqlite(database: &std::path::Path, query: &str) -> Result<CommandOutput, String> {
    let database = database.to_string_lossy();
    run_bounded(
        "/usr/bin/sqlite3",
        &["-readonly", "-separator", "|", database.as_ref(), query],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    )
}

#[cfg(target_os = "macos")]
fn application_path(bundle_identifier: &str) -> Result<Option<String>, String> {
    let query = format!("kMDItemCFBundleIdentifier == '{bundle_identifier}'");
    let output = run_bounded(
        "/usr/bin/mdfind",
        &[&query],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    )?;
    if output.timed_out {
        return Err("Spotlight lookup timed out.".to_owned());
    }
    if output.truncated {
        return Err("Spotlight results exceeded the 2 MiB safety limit.".to_owned());
    }
    if !output.status.success() {
        if output.status.code() == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
            return Ok(None);
        }
        return Err(command_error("Spotlight lookup failed", &output));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|path| path.starts_with('/') && path.len() <= 4096 && path.ends_with(".app"))
        .map(str::to_owned))
}

#[cfg(target_os = "macos")]
fn verify_signature(path: &str) -> Result<CommandOutput, String> {
    run_bounded(
        "/usr/bin/codesign",
        &["-v", path],
        COMMAND_TIMEOUT,
        256 * 1024,
    )
}

#[cfg(target_os = "macos")]
fn command_error(action: &str, output: &CommandOutput) -> String {
    let reason = diagnostic(output);
    if reason.is_empty() {
        let exit_status = output
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "terminated by signal".to_owned());
        format!("{action}: command exited with {exit_status} without diagnostic output.")
    } else {
        format!("{action}: {reason}")
    }
}

#[cfg(target_os = "macos")]
fn diagnostic(output: &CommandOutput) -> String {
    String::from_utf8_lossy(&output.stderr)
        .trim()
        .chars()
        .take(MAX_DETAIL_CHARS)
        .collect()
}

#[cfg(target_os = "macos")]
fn run_bounded(
    executable: &str,
    arguments: &[&str],
    timeout: Duration,
    maximum_output: usize,
) -> Result<CommandOutput, String> {
    let mut child = Command::new(executable)
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start {executable}: {error}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{executable} stdout was unavailable."));
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{executable} stderr was unavailable."));
    };
    let stdout_reader = std::thread::spawn(move || read_capped(stdout, maximum_output));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr, maximum_output));
    let (status, timed_out) = wait_bounded(&mut child, timeout)?;
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| format!("{executable} stdout reader stopped unexpectedly."))??;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| format!("{executable} stderr reader stopped unexpectedly."))??;
    Ok(CommandOutput {
        status,
        stdout,
        stderr,
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
    })
}

#[cfg(target_os = "macos")]
fn wait_bounded(child: &mut Child, timeout: Duration) -> Result<(ExitStatus, bool), String> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                return child
                    .wait()
                    .map(|status| (status, true))
                    .map_err(|error| format!("Could not stop timed-out command: {error}"));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for security command: {error}"));
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn read_capped(mut reader: impl Read, maximum: usize) -> Result<(Vec<u8>, bool), String> {
    let mut output = Vec::with_capacity(maximum.min(16 * 1024));
    let mut truncated = false;
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| format!("Could not read security command output: {error}"))?;
        if count == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
        truncated |= count > remaining;
    }
    Ok((output, truncated))
}
