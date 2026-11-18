use crate::{community_signatures, platform};
use app_core::cancellation::CancellationToken;
use app_core::clamav_scan::ClamAvScanSummary;
use app_core::malware_actions::{MalwareDetectionSource, MalwareSeverity, MalwareThreat};
use sha2::{Digest, Sha256};
#[cfg(target_os = "linux")]
use std::collections::HashSet;
#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Read;
#[cfg(target_os = "linux")]
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const MAX_SCAN_TIME: Duration = Duration::from_secs(10 * 60);
const MAX_QUARANTINE_CANDIDATES: usize = 50;
const MAX_QUARANTINE_FILE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_QUARANTINE_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FINGERPRINT_TIME: Duration = Duration::from_secs(10 * 60);
const MAX_CAPTURE_FINGERPRINT_TIME: Duration = Duration::from_secs(2 * 60);
#[cfg(target_os = "linux")]
const MAX_FILE_LIST_PATHS: usize = 20_000;
#[cfg(target_os = "linux")]
const MAX_FILE_LIST_PATH_BYTES: usize = 16 * 1024;
#[cfg(target_os = "linux")]
const MAX_FILE_LIST_BYTES: usize = 8 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAX_FILE_LIST_FILE_BYTES: u64 = 50 * 1024 * 1024;
#[cfg(target_os = "linux")]
const MAX_FILE_LIST_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct QuarantineCandidate {
    pub path: String,
    pub reported_path: String,
    pub virus: String,
    expected_size: u64,
    expected_digest: [u8; 32],
}

pub struct ScanReport {
    pub target: String,
    pub exit_code: Option<i32>,
    pub summary: ClamAvScanSummary,
    pub output: String,
    pub timed_out: bool,
    pub truncated: bool,
    pub signatures_outdated: bool,
    pub quarantine_candidates: Vec<QuarantineCandidate>,
    pub quarantine_unavailable_count: usize,
}

pub struct ReadOnlyBatchReport {
    pub targets: Vec<String>,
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
    for database in scan_database_directories() {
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
    let (quarantine_candidates, quarantine_unavailable_count) =
        capture_quarantine_candidates(&[target.clone()], &summary.threats);
    Ok(ScanReport {
        target: target.display().to_string(),
        exit_code: status.code(),
        summary,
        output,
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
        signatures_outdated,
        quarantine_candidates,
        quarantine_unavailable_count,
    })
}

pub fn scan_targets_read_only(paths: &[std::path::PathBuf]) -> Result<ReadOnlyBatchReport, String> {
    scan_targets_read_only_cancellable(paths, &CancellationToken::default())
}

pub fn scan_targets_read_only_cancellable(
    paths: &[std::path::PathBuf],
    cancellation: &CancellationToken,
) -> Result<ReadOnlyBatchReport, String> {
    if cancellation.is_cancelled() {
        return Err("Scan cancelled.".to_owned());
    }
    let mut targets = paths
        .iter()
        .map(|path| {
            path.canonicalize().map_err(|error| {
                format!("Could not resolve scan target {}: {error}", path.display())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    targets.sort();
    targets.dedup();
    if targets.is_empty() {
        return Err("No existing ClamAV scan targets are available.".to_owned());
    }
    if targets.len() > 16 {
        return Err("Composite ClamAV scan exceeds its 16-target limit.".to_owned());
    }
    if targets
        .iter()
        .any(|target| !target.is_file() && !target.is_dir())
    {
        return Err("Every ClamAV scan target must be an existing file or directory.".to_owned());
    }
    let executable = platform::clamav_executable().ok_or("ClamAV clamscan is unavailable.")?;
    let mut command = Command::new(executable);
    command
        .arg("--infected")
        .arg("--follow-dir-symlinks=0")
        .arg("--follow-file-symlinks=0");
    for database in scan_database_directories() {
        command.arg("--database").arg(database);
    }
    if targets.iter().any(|target| target.is_dir()) {
        command.arg("--recursive");
    }
    command.args(&targets);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start composite ClamAV scan: {error}"))?;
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
        if cancellation.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err("Scan cancelled.".to_owned());
        }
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
    Ok(ReadOnlyBatchReport {
        targets: targets
            .into_iter()
            .map(|target| target.display().to_string())
            .collect(),
        exit_code: status.code(),
        summary,
        output,
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
        signatures_outdated,
    })
}

#[cfg(target_os = "linux")]
pub fn scan_discovered_files_read_only_cancellable(
    paths: &[std::path::PathBuf],
    allowed_roots: &[std::path::PathBuf],
    cancellation: &CancellationToken,
) -> Result<(ReadOnlyBatchReport, usize), String> {
    let started = Instant::now();
    if cancellation.is_cancelled() {
        return Err("Scan cancelled.".to_owned());
    }
    let mut roots = allowed_roots
        .iter()
        .filter_map(|root| {
            let metadata = fs::symlink_metadata(root).ok()?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return None;
            }
            root.canonicalize().ok()
        })
        .collect::<Vec<_>>();
    roots.sort();
    roots.dedup();
    if roots.is_empty() {
        return Err("No safe ClamAV scan roots are available for discovered files.".to_owned());
    }

    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    let mut list_bytes = 0usize;
    let mut total_bytes = 0u64;
    let mut skipped_paths = paths.len().saturating_sub(MAX_FILE_LIST_PATHS);
    for (index, path) in paths.iter().take(MAX_FILE_LIST_PATHS).enumerate() {
        if cancellation.is_cancelled() {
            return Err("Scan cancelled.".to_owned());
        }
        if started.elapsed() >= MAX_SCAN_TIME {
            skipped_paths = skipped_paths
                .saturating_add(paths.len().min(MAX_FILE_LIST_PATHS).saturating_sub(index));
            break;
        }
        let Ok(before) = fs::symlink_metadata(path) else {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        };
        if before.file_type().is_symlink()
            || !before.is_file()
            || before.len() > MAX_FILE_LIST_FILE_BYTES
        {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        };
        if !roots.iter().any(|root| canonical.starts_with(root)) || !seen.insert(canonical.clone())
        {
            if !roots.iter().any(|root| canonical.starts_with(root)) {
                skipped_paths = skipped_paths.saturating_add(1);
            }
            continue;
        }
        let Ok(metadata) = fs::symlink_metadata(&canonical) else {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        };
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > MAX_FILE_LIST_FILE_BYTES
            || total_bytes.saturating_add(metadata.len()) > MAX_FILE_LIST_TOTAL_BYTES
        {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        }
        let Some(text) = canonical.to_str() else {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        };
        let line_bytes = text.len().saturating_add(1);
        if text.len() > MAX_FILE_LIST_PATH_BYTES
            || text.contains('\n')
            || text.contains('\r')
            || list_bytes.saturating_add(line_bytes) > MAX_FILE_LIST_BYTES
        {
            skipped_paths = skipped_paths.saturating_add(1);
            continue;
        }
        list_bytes = list_bytes.saturating_add(line_bytes);
        total_bytes = total_bytes.saturating_add(metadata.len());
        targets.push(canonical);
    }

    if targets.is_empty() {
        return Ok((
            ReadOnlyBatchReport {
                targets: Vec::new(),
                exit_code: Some(0),
                summary: ClamAvScanSummary::default(),
                output: String::new(),
                timed_out: false,
                truncated: false,
                signatures_outdated: false,
            },
            skipped_paths,
        ));
    }
    if cancellation.is_cancelled() {
        return Err("Scan cancelled.".to_owned());
    }
    if started.elapsed() >= MAX_SCAN_TIME {
        return Err("Discovered-file ClamAV scan exceeded its time limit.".to_owned());
    }

    let mut file_list = tempfile::Builder::new()
        .prefix("osxutility-clamav-file-list-")
        .tempfile()
        .map_err(|error| format!("Could not create a private ClamAV file list: {error}"))?;
    for target in &targets {
        let text = target
            .to_str()
            .ok_or_else(|| "A discovered ClamAV path is not valid UTF-8.".to_owned())?;
        writeln!(file_list.as_file_mut(), "{text}")
            .map_err(|error| format!("Could not write the private ClamAV file list: {error}"))?;
    }
    file_list
        .as_file_mut()
        .sync_all()
        .map_err(|error| format!("Could not flush the private ClamAV file list: {error}"))?;
    if cancellation.is_cancelled() {
        return Err("Scan cancelled.".to_owned());
    }
    if started.elapsed() >= MAX_SCAN_TIME {
        return Ok((
            ReadOnlyBatchReport {
                targets: targets
                    .into_iter()
                    .map(|target| target.display().to_string())
                    .collect(),
                exit_code: None,
                summary: ClamAvScanSummary::default(),
                output: String::new(),
                timed_out: true,
                truncated: false,
                signatures_outdated: false,
            },
            skipped_paths,
        ));
    }

    let executable = platform::clamav_executable().ok_or("ClamAV clamscan is unavailable.")?;
    let mut file_list_argument = OsString::from("--file-list=");
    file_list_argument.push(file_list.path().as_os_str());
    let mut command = Command::new(executable);
    command
        .arg("--infected")
        .arg("--follow-dir-symlinks=0")
        .arg("--follow-file-symlinks=0")
        .arg(format!("--max-filesize={MAX_FILE_LIST_FILE_BYTES}"))
        .arg(format!("--max-scansize={MAX_FILE_LIST_FILE_BYTES}"))
        .arg(file_list_argument);
    for database in scan_database_directories() {
        command.arg("--database").arg(database);
    }
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start discovered-file ClamAV scan: {error}"))?;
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
    let (status, timed_out) = loop {
        if cancellation.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err("Scan cancelled.".to_owned());
        }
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
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!(
                    "Could not wait for discovered-file ClamAV: {error}"
                ));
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
    Ok((
        ReadOnlyBatchReport {
            targets: targets
                .into_iter()
                .map(|target| target.display().to_string())
                .collect(),
            exit_code: status.code(),
            summary,
            output,
            timed_out,
            truncated: stdout_truncated || stderr_truncated,
            signatures_outdated,
        },
        skipped_paths,
    ))
}

pub fn quarantine_to_trash(candidate: &QuarantineCandidate) -> Result<String, String> {
    let path = Path::new(&candidate.path);
    let canonical_path = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve the detected file again: {error}"))?;
    if canonical_path != path {
        return Err("The detected file path changed after scanning.".to_owned());
    }
    let (size, digest) = fingerprint_regular_file(path, MAX_QUARANTINE_FILE_BYTES)?;
    if size != candidate.expected_size || digest != candidate.expected_digest {
        return Err(
            "The detected file changed after scanning. Scan it again before quarantine.".into(),
        );
    }
    verify_detection(candidate)?;
    let (size, digest) = fingerprint_regular_file(path, MAX_QUARANTINE_FILE_BYTES)?;
    if size != candidate.expected_size || digest != candidate.expected_digest {
        return Err("The detected file changed during verification. Scan it again.".into());
    }
    if path.canonicalize().ok().as_deref() != Some(path) {
        return Err("The detected file path changed before it could be moved.".to_owned());
    }
    trash::delete(path)
        .map_err(|error| format!("Could not move the detection to Trash: {error}"))?;
    Ok(format!("Moved {} to Trash.", path.display()))
}

fn verify_detection(candidate: &QuarantineCandidate) -> Result<(), String> {
    let executable = platform::clamav_executable()
        .ok_or_else(|| "ClamAV clamscan is no longer available.".to_owned())?;
    let mut command = Command::new(executable);
    command
        .arg("--infected")
        .arg("--follow-dir-symlinks=0")
        .arg("--follow-file-symlinks=0");
    for database in scan_database_directories() {
        command.arg("--database").arg(database);
    }
    let mut child = command
        .arg(&candidate.path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not recheck detection with ClamAV: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("ClamAV verification stdout was unavailable.")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("ClamAV verification stderr was unavailable.")?;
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
                break (
                    child.wait().map_err(|error| {
                        format!("Could not finish ClamAV verification: {error}")
                    })?,
                    true,
                );
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not wait for ClamAV verification: {error}"));
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| "ClamAV verification output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV verification output: {error}"))?;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| "ClamAV verification error reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read ClamAV verification errors: {error}"))?;
    if timed_out || stdout_truncated || stderr_truncated {
        return Err("ClamAV could not complete a bounded verification scan.".to_owned());
    }
    let output = format!(
        "{}{}{}",
        String::from_utf8_lossy(&stdout),
        if stderr.is_empty() { "" } else { "\n" },
        String::from_utf8_lossy(&stderr)
    );
    let summary = ClamAvScanSummary::parse(&output);
    if status.code() != Some(1)
        || !summary
            .threats
            .iter()
            .any(|threat| threat.path == candidate.reported_path && threat.virus == candidate.virus)
    {
        return Err("ClamAV no longer reports this exact detection; it was not moved.".to_owned());
    }
    Ok(())
}

fn scan_database_directories() -> Vec<std::path::PathBuf> {
    let mut databases = platform::clamav_database_directories();
    if let Some(community) = community_signatures::active_database_directory() {
        if !databases.contains(&community) {
            databases.insert(0, community);
        }
    }
    databases
}

pub fn capture_quarantine_candidates(
    scan_roots: &[std::path::PathBuf],
    threats: &[app_core::clamav_scan::ClamAvThreat],
) -> (Vec<QuarantineCandidate>, usize) {
    let started = Instant::now();
    let mut candidates = Vec::new();
    let mut captured_bytes = 0_u64;
    for threat in threats.iter().take(MAX_QUARANTINE_CANDIDATES) {
        if started.elapsed() >= MAX_CAPTURE_FINGERPRINT_TIME {
            break;
        }
        let raw_path = Path::new(&threat.path);
        let Ok(raw_metadata) = fs::symlink_metadata(raw_path) else {
            continue;
        };
        if raw_metadata.file_type().is_symlink() || !raw_metadata.is_file() {
            continue;
        }
        let Ok(path) = raw_path.canonicalize() else {
            continue;
        };
        let within_scan_root = scan_roots.iter().any(|scan_root| {
            if scan_root.is_dir() {
                path.starts_with(scan_root)
            } else {
                path == *scan_root
            }
        });
        if !within_scan_root
            || raw_metadata.len() > MAX_QUARANTINE_FILE_BYTES
            || captured_bytes.saturating_add(raw_metadata.len()) > MAX_QUARANTINE_TOTAL_BYTES
        {
            continue;
        }
        let Ok((size, digest)) = fingerprint_regular_file(&path, MAX_QUARANTINE_FILE_BYTES) else {
            continue;
        };
        captured_bytes = captured_bytes.saturating_add(size);
        candidates.push(QuarantineCandidate {
            path: path.display().to_string(),
            reported_path: threat.path.clone(),
            virus: threat.virus.clone(),
            expected_size: size,
            expected_digest: digest,
        });
    }
    let unavailable = threats.len().saturating_sub(candidates.len());
    (candidates, unavailable)
}

impl QuarantineCandidate {
    pub fn to_malware_threat(&self, index: usize) -> MalwareThreat {
        let detection_name = bounded_scan_text(&self.virus, 256);
        MalwareThreat {
            id: format!("clamav-posix-{index:04}"),
            path: self.path.clone(),
            file_name: Path::new(&self.path)
                .file_name()
                .map(|name| bounded_scan_text(&name.to_string_lossy(), 255))
                .unwrap_or_else(|| self.path.clone()),
            size: self.expected_size,
            detection_name: detection_name.clone(),
            severity: MalwareSeverity::High,
            source: MalwareDetectionSource::Signature,
            details: format!("ClamAV signature: {detection_name}"),
            selected: false,
            scan_sha256: Some(sha256_hex(&self.expected_digest)),
        }
    }
}

fn sha256_hex(digest: &[u8; 32]) -> String {
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut output, "{byte:02x}").expect("writing to a string cannot fail");
    }
    output
}

fn bounded_scan_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(limit)
        .collect()
}

fn fingerprint_regular_file(path: &Path, maximum_size: u64) -> Result<(u64, [u8; 32]), String> {
    let started = Instant::now();
    let before = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect detection: {error}"))?;
    if before.file_type().is_symlink() || !before.is_file() {
        return Err("Only a regular, non-symlink file can be quarantined.".to_owned());
    }
    if before.len() > maximum_size {
        return Err("Detection exceeds the quarantine fingerprint size limit.".to_owned());
    }
    let mut file =
        File::open(path).map_err(|error| format!("Could not open detection: {error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("Could not inspect opened detection: {error}"))?;
    if !opened.is_file() || opened.len() != before.len() {
        return Err("Detection changed while it was being inspected.".to_owned());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut size = 0_u64;
    loop {
        if started.elapsed() > MAX_FINGERPRINT_TIME {
            return Err("Quarantine fingerprint exceeded the time limit.".to_owned());
        }
        let count = file
            .read(&mut buffer)
            .map_err(|error| format!("Could not fingerprint detection: {error}"))?;
        if count == 0 {
            break;
        }
        size = size.saturating_add(count as u64);
        if size > maximum_size {
            return Err("Detection exceeds the quarantine fingerprint size limit.".to_owned());
        }
        digest.update(&buffer[..count]);
    }
    let after = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not recheck detection: {error}"))?;
    let opened_after = file
        .metadata()
        .map_err(|error| format!("Could not recheck opened detection: {error}"))?;
    if after.file_type().is_symlink()
        || !after.is_file()
        || size != before.len()
        || after.len() != before.len()
        || opened_after.len() != before.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err("Detection changed while it was being inspected.".to_owned());
    }
    Ok((size, digest.finalize().into()))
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
