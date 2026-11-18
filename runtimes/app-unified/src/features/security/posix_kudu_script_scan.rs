use crate::posix_kudu_yara::{
    read_scan_file, KuduYaraFinding, KuduYaraFindingSource, MAX_SCAN_DURATION,
};
use app_core::cancellation::CancellationToken;
use app_core::kudu_script_analysis::{analyze_script_content, script_extension};
use app_core::malware_actions::MalwareSeverity;
use sha2::Digest;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

const MAX_SCRIPT_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SCRIPT_TOTAL_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub(super) struct PosixKuduScriptScanOutcome {
    pub(super) findings: Vec<KuduYaraFinding>,
    pub(super) files_scanned: usize,
    pub(super) total_files: usize,
    pub(super) incomplete: bool,
}

pub(super) fn scan(
    paths: &[PathBuf],
    discovery_incomplete: bool,
    cancellation: &CancellationToken,
    scan_started: Instant,
    maximum_findings: usize,
    mut report_progress: impl FnMut(&str, usize, usize),
) -> Result<PosixKuduScriptScanOutcome, String> {
    let script_paths = paths
        .iter()
        .filter(|path| script_extension(path).is_some())
        .collect::<Vec<_>>();
    let mut outcome = PosixKuduScriptScanOutcome {
        total_files: script_paths.len(),
        incomplete: discovery_incomplete,
        ..PosixKuduScriptScanOutcome::default()
    };
    let mut total_bytes = 0_u64;

    for (index, path) in script_paths.iter().enumerate() {
        if cancellation.is_cancelled() {
            return Err("POSIX Kudu script scan cancelled.".to_owned());
        }
        if scan_started.elapsed() >= MAX_SCAN_DURATION || outcome.findings.len() >= maximum_findings
        {
            outcome.incomplete = true;
            break;
        }
        outcome.files_scanned = outcome.files_scanned.saturating_add(1);
        report_progress(&path.display().to_string(), index + 1, script_paths.len());

        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        if metadata.len() > MAX_SCRIPT_FILE_BYTES {
            outcome.incomplete = true;
            continue;
        }
        let bytes = match read_scan_file(path) {
            Ok(bytes)
                if bytes.len() as u64 <= MAX_SCRIPT_FILE_BYTES
                    && total_bytes.saturating_add(bytes.len() as u64) <= MAX_SCRIPT_TOTAL_BYTES =>
            {
                bytes
            }
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        let Some(extension) = script_extension(path) else {
            continue;
        };
        let content = String::from_utf8_lossy(&bytes);
        let Some(indicators) = analyze_script_content(&content, extension) else {
            continue;
        };
        let digest = sha2::Sha256::digest(&bytes);
        let details = format!("Malicious script patterns: {}", indicators.join("; "))
            .chars()
            .take(512)
            .collect::<String>();
        outcome.findings.push(KuduYaraFinding {
            path: path.to_string_lossy().into_owned(),
            file_size: bytes.len() as u64,
            scan_sha256: hex_digest(&digest),
            detection_name: "Heuristic.Suspicious.Script".to_owned(),
            source: KuduYaraFindingSource::Heuristic,
            severity: MalwareSeverity::High,
            details,
            selected: true,
        });
    }

    if outcome.files_scanned < script_paths.len() {
        outcome.incomplete = true;
    }
    Ok(outcome)
}

fn hex_digest(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("formatting into a String cannot fail");
    }
    output
}
