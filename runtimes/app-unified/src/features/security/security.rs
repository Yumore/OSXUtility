use crate::platform;
use app_core::clamav_scan::ClamAvScanSummary;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_SCAN_TIME: Duration = Duration::from_secs(10 * 60);

pub struct ScanReport {
    pub target: String,
    pub exit_code: Option<i32>,
    pub summary: ClamAvScanSummary,
    pub output: String,
    pub timed_out: bool,
    pub truncated: bool,
    pub signatures_outdated: bool,
}

pub fn scan_target(path: &str) -> Result<ScanReport, String> {
    let target = Path::new(path)
        .canonicalize()
        .map_err(|error| format!("Could not resolve scan target: {error}"))?;
    if !target.is_file() && !target.is_dir() {
        return Err("Choose an existing file or directory to scan.".to_owned());
    }
    let executable = platform::clamav_executable().ok_or("ClamAV clamscan is unavailable.")?;
    let mut command = Command::new(executable);
    command
        .arg("--infected")
        .arg("--follow-dir-symlinks=0")
        .arg("--follow-file-symlinks=0");
    if let Some(database) = platform::clamav_database_directory() {
        command.arg("--database").arg(database);
    }
    if target.is_dir() {
        command.arg("--recursive");
    }
    let mut child = command
        .arg(&target)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start ClamAV: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("ClamAV stdout was unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("ClamAV stderr was unavailable.")?;
    let stdout_reader = std::thread::spawn(move || read_capped(stdout));
    let stderr_reader = std::thread::spawn(move || read_capped(stderr));
    let started = Instant::now();
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status, false),
            Ok(None) if started.elapsed() < MAX_SCAN_TIME => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Ok(None) => {
                let _ = child.kill();
                break (child.wait().map_err(|error| error.to_string())?, true);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for ClamAV: {error}"));
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "ClamAV output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV output: {error}"))?;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| "ClamAV error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV errors: {error}"))?;
    let output = format!(
        "{}{}{}",
        String::from_utf8_lossy(&stdout),
        if stderr.is_empty() { "" } else { "\n" },
        String::from_utf8_lossy(&stderr)
    );
    let summary = ClamAvScanSummary::parse(&output);
    let signatures_outdated = output.contains("The virus database is older than");
    Ok(ScanReport {
        target: target.display().to_string(),
        exit_code: status.code(),
        summary,
        output,
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
        signatures_outdated,
    })
}

pub(crate) fn read_capped(mut reader: impl Read) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::new();
    let mut truncated = false;
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let retained = count.min(MAX_OUTPUT_BYTES.saturating_sub(output.len()));
        output.extend_from_slice(&buffer[..retained]);
        truncated |= retained < count;
    }
    Ok((output, truncated))
}

#[cfg(test)]
mod tests {
    use super::{read_capped, MAX_OUTPUT_BYTES};

    #[test]
    fn output_reader_drains_after_limit() {
        let data = vec![b'x'; MAX_OUTPUT_BYTES + 17];
        let (output, truncated) = read_capped(data.as_slice()).unwrap();
        assert_eq!(output.len(), MAX_OUTPUT_BYTES);
        assert!(truncated);
    }
}
