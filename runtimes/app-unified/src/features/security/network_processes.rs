#[cfg(target_os = "macos")]
use std::collections::BTreeSet;
#[cfg(target_os = "macos")]
use std::io::Read;
#[cfg(target_os = "macos")]
use std::process::{Child, Command, ExitStatus, Stdio};
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[path = "network_processes/finding.rs"]
mod finding;
pub use finding::Finding;

#[cfg(target_os = "macos")]
const MAX_SCAN_TIME: Duration = Duration::from_secs(30);
#[cfg(target_os = "macos")]
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_os = "macos")]
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
#[cfg(target_os = "macos")]
const MAX_CONNECTION_PROCESSES: usize = 10_000;
#[cfg(target_os = "macos")]
const MAX_SIGNATURE_CHECKS: usize = 100;
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 100;

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub active_tcp_processes: usize,
    pub signatures_checked: usize,
    pub skipped_processes: usize,
    pub truncated: bool,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("Unsigned network-process checks are available on macOS only.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let started = Instant::now();
    let lsof = run_bounded(
        "/usr/sbin/lsof",
        &["-nP", "-iTCP", "-sTCP:ESTABLISHED", "-F", "p"],
        COMMAND_TIMEOUT,
        MAX_OUTPUT_BYTES,
    )?;
    let (lsof_status, lsof_stdout, lsof_stderr, lsof_timed_out, lsof_truncated) = lsof;
    if lsof_timed_out {
        return Err("lsof timed out while checking established TCP connections.".to_owned());
    }
    if !lsof_status.success() {
        let reason = String::from_utf8_lossy(&lsof_stderr).trim().to_owned();
        if lsof_status.code() == Some(1) && lsof_stdout.is_empty() && reason.is_empty() {
            return Ok(Report::default());
        }
        return Err(format!(
            "lsof could not enumerate TCP connections: {}",
            if reason.is_empty() {
                "command failed without diagnostic output"
            } else {
                reason.as_str()
            }
        ));
    }
    let pids = String::from_utf8_lossy(&lsof_stdout)
        .lines()
        .filter_map(|line| line.strip_prefix('p'))
        .filter_map(|value| value.parse::<i32>().ok())
        .filter(|pid| *pid > 1)
        .collect::<BTreeSet<_>>();
    let mut report = Report {
        active_tcp_processes: pids.len(),
        truncated: lsof_truncated || pids.len() > MAX_CONNECTION_PROCESSES,
        ..Report::default()
    };

    for pid in pids.into_iter().take(MAX_CONNECTION_PROCESSES) {
        if started.elapsed() >= MAX_SCAN_TIME || report.signatures_checked >= MAX_SIGNATURE_CHECKS {
            report.truncated = true;
            break;
        }
        let Some(path) = crate::process_visibility::process_path(pid) else {
            report.skipped_processes = report.skipped_processes.saturating_add(1);
            continue;
        };
        if is_system_executable(&path) {
            continue;
        }
        report.signatures_checked += 1;
        let signature = run_bounded(
            "/usr/bin/codesign",
            &["-v", &path],
            COMMAND_TIMEOUT,
            256 * 1024,
        );
        match signature {
            Ok((status, _stdout, stderr, timed_out, truncated)) => {
                report.truncated |= truncated;
                if status.success() && !timed_out {
                    continue;
                }
                let detail = if timed_out {
                    "Code-signature verification timed out; review the active process.".to_owned()
                } else {
                    let reason = String::from_utf8_lossy(&stderr).trim().to_owned();
                    if reason.is_empty() {
                        "The process executable is unsigned or its signature could not be verified."
                            .to_owned()
                    } else {
                        format!("The process executable is unsigned or unverifiable: {reason}")
                    }
                };
                report.findings.push(Finding { pid, path, detail });
            }
            Err(error) => {
                report.skipped_processes = report.skipped_processes.saturating_add(1);
                if report.findings.len() < MAX_FINDINGS {
                    report.findings.push(Finding {
                        pid,
                        path,
                        detail: format!("Code-signature verification was unavailable: {error}"),
                    });
                }
            }
        }
        if report.findings.len() >= MAX_FINDINGS {
            report.truncated = true;
            break;
        }
    }
    Ok(report)
}

#[cfg(target_os = "macos")]
fn is_system_executable(path: &str) -> bool {
    ["/System/", "/usr/", "/sbin/", "/bin/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
}

#[cfg(target_os = "macos")]
fn run_bounded(
    executable: &str,
    arguments: &[&str],
    timeout: Duration,
    maximum_output: usize,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>, bool, bool), String> {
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
    Ok((
        status,
        stdout,
        stderr,
        timed_out,
        stdout_truncated || stderr_truncated,
    ))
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
