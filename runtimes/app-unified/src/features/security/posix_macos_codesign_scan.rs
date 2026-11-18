use crate::posix_kudu_yara::{
    discover_files, read_scan_file, KuduYaraFinding, KuduYaraFindingSource, PosixKuduScanRoot,
    MAX_SCAN_DURATION, MAX_SCAN_TOTAL_BYTES,
};
use app_core::cancellation::CancellationToken;
use app_core::malware_actions::MalwareSeverity;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CODESIGN: &str = "/usr/bin/codesign";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_COMMAND_OUTPUT: usize = 64 * 1024;

#[derive(Clone, Debug, Default)]
pub struct PosixCodeSignatureScanOutcome {
    pub findings: Vec<KuduYaraFinding>,
    pub files_scanned: usize,
    pub incomplete: bool,
}

pub fn scan(
    roots: &[PosixKuduScanRoot],
    user_data_directory: &Path,
    exclusions: &[String],
    cancellation: &CancellationToken,
    scan_started: Instant,
    maximum_findings: usize,
    mut report_progress: impl FnMut(&str, usize, usize),
) -> Result<PosixCodeSignatureScanOutcome, String> {
    let discovery = discover_files(roots, user_data_directory, exclusions, cancellation)?;
    let targets = discovery
        .paths
        .into_iter()
        .filter(|path| is_signature_target(path))
        .collect::<Vec<_>>();
    let mut outcome = PosixCodeSignatureScanOutcome {
        incomplete: discovery.incomplete,
        ..PosixCodeSignatureScanOutcome::default()
    };
    let mut total_bytes = 0_u64;

    for (index, path) in targets.iter().enumerate() {
        if cancellation.is_cancelled() {
            return Err("macOS code-signature scan cancelled.".to_owned());
        }
        if scan_started.elapsed() >= MAX_SCAN_DURATION {
            outcome.incomplete = true;
            break;
        }
        if outcome.findings.len() >= maximum_findings {
            outcome.incomplete = true;
            break;
        }
        outcome.files_scanned = outcome.files_scanned.saturating_add(1);
        report_progress(&path.display().to_string(), index + 1, targets.len());

        let before = match read_scan_file(path) {
            Ok(bytes) if total_bytes.saturating_add(bytes.len() as u64) <= MAX_SCAN_TOTAL_BYTES => {
                bytes
            }
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(before.len() as u64);
        let before_hash = Sha256::digest(&before);
        drop(before);

        let verification = match verify_signature(path, cancellation, scan_started) {
            Ok(result) => result,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            Err(_) => {
                outcome.incomplete = true;
                continue;
            }
        };
        outcome.incomplete |= verification.incomplete;
        if verification.status != CodeSignatureStatus::Tampered {
            continue;
        }

        let after = match read_scan_file(path) {
            Ok(bytes) if total_bytes.saturating_add(bytes.len() as u64) <= MAX_SCAN_TOTAL_BYTES => {
                bytes
            }
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(after.len() as u64);
        let after_hash = Sha256::digest(&after);
        if before_hash.as_slice() != after_hash.as_slice() {
            outcome.incomplete = true;
            continue;
        }

        outcome.findings.push(KuduYaraFinding {
            path: path.display().to_string(),
            file_size: after.len() as u64,
            scan_sha256: hex_digest(&after_hash),
            detection_name: "OSX.TamperedBinary".to_owned(),
            source: KuduYaraFindingSource::Signature,
            severity: MalwareSeverity::Critical,
            details: "Code Signing detection: OSX.TamperedBinary".to_owned(),
            selected: true,
        });
        if scan_started.elapsed() >= MAX_SCAN_DURATION {
            outcome.incomplete = true;
            break;
        }
    }
    Ok(outcome)
}

fn is_signature_target(path: &Path) -> bool {
    path.extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|extension| matches!(extension.as_str(), "dylib" | "so" | "bundle" | "app"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CodeSignatureStatus {
    Valid,
    Unsigned,
    Tampered,
    Indeterminate,
}

struct Verification {
    status: CodeSignatureStatus,
    incomplete: bool,
}

fn verify_signature(
    path: &Path,
    cancellation: &CancellationToken,
    scan_started: Instant,
) -> Result<Verification, String> {
    let mut child = Command::new(CODESIGN)
        .args(["--verify", "--deep", "--strict"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start macOS code-signature verification: {error}"))?;
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("macOS code-signature diagnostics were unavailable.".to_owned());
    };
    let stderr_reader = thread::spawn(move || read_capped(stderr, MAX_COMMAND_OUTPUT));
    let command_started = Instant::now();
    let (status, timed_out) =
        match wait_for_exit(&mut child, cancellation, command_started, scan_started) {
            Ok(result) => result,
            Err(error) => {
                let _ = stderr_reader.join();
                return Err(error);
            }
        };
    let (stderr, truncated) = stderr_reader
        .join()
        .map_err(|_| "macOS code-signature diagnostics reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read macOS code-signature diagnostics: {error}"))?;
    let diagnostic = String::from_utf8_lossy(&stderr).to_ascii_lowercase();
    if status.success() && !timed_out {
        return Ok(Verification {
            status: CodeSignatureStatus::Valid,
            incomplete: truncated,
        });
    }
    if diagnostic.contains("not signed") {
        return Ok(Verification {
            status: CodeSignatureStatus::Unsigned,
            incomplete: timed_out || truncated,
        });
    }
    if diagnostic.contains("invalid signature")
        || diagnostic.contains("a sealed resource")
        || diagnostic.contains("modified")
    {
        return Ok(Verification {
            status: CodeSignatureStatus::Tampered,
            incomplete: timed_out || truncated,
        });
    }
    Ok(Verification {
        status: CodeSignatureStatus::Indeterminate,
        incomplete: true,
    })
}

fn wait_for_exit(
    child: &mut Child,
    cancellation: &CancellationToken,
    command_started: Instant,
    scan_started: Instant,
) -> Result<(ExitStatus, bool), String> {
    loop {
        if cancellation.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("macOS code-signature scan cancelled.".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok((status, false)),
            Ok(None)
                if command_started.elapsed() < COMMAND_TIMEOUT
                    && scan_started.elapsed() < MAX_SCAN_DURATION =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                return child.wait().map(|status| (status, true)).map_err(|error| {
                    format!("Could not stop code-signature verification: {error}")
                });
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "Could not wait for code-signature verification: {error}"
                ));
            }
        }
    }
}

fn read_capped(mut reader: impl Read, maximum: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(maximum.min(16 * 1024));
    let mut truncated = false;
    let mut buffer = [0_u8; 16 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
        truncated |= count > remaining;
    }
    Ok((output, truncated))
}

fn hex_digest(digest: &[u8]) -> String {
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("formatting into a String cannot fail");
    }
    output
}
