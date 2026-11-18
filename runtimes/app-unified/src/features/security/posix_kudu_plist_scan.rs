use crate::posix_kudu_yara::{
    read_scan_file, KuduYaraFinding, KuduYaraFindingSource, MAX_SCAN_DURATION,
};
use app_core::cancellation::CancellationToken;
use app_core::malware_actions::MalwareSeverity;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PLUTIL: &str = "/usr/bin/plutil";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PLIST_BYTES: u64 = 1024 * 1024;
const MAX_PLIST_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PLIST_JSON_BYTES: usize = 1024 * 1024;
const MAX_PLIST_FILES: usize = 2_000;

#[derive(Clone, Debug, Default)]
pub(super) struct PosixKuduPlistScanOutcome {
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
) -> Result<PosixKuduPlistScanOutcome, String> {
    let candidates = paths
        .iter()
        .filter(|path| is_launch_agent_plist(path))
        .collect::<Vec<_>>();
    let mut outcome = PosixKuduPlistScanOutcome {
        total_files: candidates.len().min(MAX_PLIST_FILES),
        incomplete: discovery_incomplete || candidates.len() > MAX_PLIST_FILES,
        ..PosixKuduPlistScanOutcome::default()
    };
    let mut total_bytes = 0_u64;

    for (index, path) in candidates.iter().take(MAX_PLIST_FILES).enumerate() {
        if cancellation.is_cancelled() {
            return Err("macOS LaunchAgent plist scan cancelled.".to_owned());
        }
        if scan_started.elapsed() >= MAX_SCAN_DURATION || outcome.findings.len() >= maximum_findings
        {
            outcome.incomplete = true;
            break;
        }
        outcome.files_scanned = outcome.files_scanned.saturating_add(1);
        report_progress(&path.display().to_string(), index + 1, outcome.total_files);

        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        if metadata.len() > MAX_PLIST_BYTES {
            outcome.incomplete = true;
            continue;
        }
        let bytes = match read_scan_file(path) {
            Ok(bytes)
                if bytes.len() as u64 <= MAX_PLIST_BYTES
                    && total_bytes.saturating_add(bytes.len() as u64) <= MAX_PLIST_TOTAL_BYTES =>
            {
                bytes
            }
            _ => {
                outcome.incomplete = true;
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);

        let json = match convert_plist_to_json(bytes.clone(), cancellation, scan_started) {
            Ok(json) => json,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            Err(_) => {
                outcome.incomplete = true;
                continue;
            }
        };
        let Some(issues) = plist_issues(&json) else {
            outcome.incomplete = true;
            continue;
        };
        if issues.len() < 2 {
            continue;
        }

        let digest = Sha256::digest(&bytes);
        outcome.findings.push(KuduYaraFinding {
            path: path.to_string_lossy().into_owned(),
            file_size: bytes.len() as u64,
            scan_sha256: hex_digest(&digest),
            detection_name: "Heuristic.Suspicious.LaunchAgent".to_owned(),
            source: KuduYaraFindingSource::Heuristic,
            severity: MalwareSeverity::High,
            details: format!("Suspicious persistence: {}", issues.join("; "))
                .chars()
                .take(512)
                .collect(),
            selected: false,
        });
    }

    if outcome.files_scanned < outcome.total_files {
        outcome.incomplete = true;
    }
    Ok(outcome)
}

fn is_launch_agent_plist(path: &Path) -> bool {
    let is_plist = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("plist"));
    let lower = path.to_string_lossy().to_ascii_lowercase();
    is_plist && (lower.contains("/launchagents/") || lower.contains("/launchdaemons/"))
}

fn convert_plist_to_json(
    bytes: Vec<u8>,
    cancellation: &CancellationToken,
    scan_started: Instant,
) -> Result<Vec<u8>, String> {
    let mut child = Command::new(PLUTIL)
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start plutil: {error}"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| "plutil input pipe was unavailable.".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "plutil output pipe was unavailable.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "plutil diagnostic pipe was unavailable.".to_owned())?;
    let writer = thread::spawn(move || {
        let mut stdin = stdin;
        stdin.write_all(&bytes)
    });
    let output_reader = thread::spawn(move || read_capped(stdout, MAX_PLIST_JSON_BYTES));
    let error_reader = thread::spawn(move || read_capped(stderr, 16 * 1024));
    let command_started = Instant::now();
    let status = loop {
        if cancellation.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            let _ = output_reader.join();
            let _ = error_reader.join();
            return Err("macOS LaunchAgent plist scan cancelled.".to_owned());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None)
                if command_started.elapsed() < COMMAND_TIMEOUT
                    && scan_started.elapsed() < MAX_SCAN_DURATION =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                let _ = output_reader.join();
                let _ = error_reader.join();
                return Err("plutil exceeded the plist scan time limit.".to_owned());
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                let _ = output_reader.join();
                let _ = error_reader.join();
                return Err(format!("Could not wait for plutil: {error}"));
            }
        }
    };

    writer
        .join()
        .map_err(|_| "plutil input writer stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not send plist data to plutil: {error}"))?;
    let (output, output_truncated) = output_reader
        .join()
        .map_err(|_| "plutil output reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read plutil output: {error}"))?;
    let (_, error_truncated) = error_reader
        .join()
        .map_err(|_| "plutil diagnostic reader stopped unexpectedly.".to_owned())?
        .map_err(|error| format!("Could not read plutil diagnostics: {error}"))?;
    if !status.success() || output_truncated || error_truncated {
        return Err("plutil could not parse the bounded plist input.".to_owned());
    }
    Ok(output)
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

fn plist_issues(json: &[u8]) -> Option<Vec<String>> {
    let plist: Value = serde_json::from_slice(json).ok()?;
    let object = plist.as_object()?;
    let arguments = object
        .get("ProgramArguments")
        .map(Value::as_array)
        .flatten()
        .map(|values| values.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    let program = object
        .get("Program")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .or_else(|| arguments.first().copied())
        .unwrap_or_default();
    let args = arguments.join(" ");
    let mut issues = Vec::new();

    let lower_program = program.to_ascii_lowercase();
    if ["/tmp/", "/private/tmp/", "/var/tmp/"]
        .iter()
        .any(|location| lower_program.starts_with(location))
    {
        issues.push(format!("program in temp directory: {program}"));
        issues.push("temp directory execution is a strong malware indicator".to_owned());
    }
    if !program.contains("/.local/bin/") && has_hidden_directory(program) {
        issues.push(format!("program in hidden directory: {program}"));
    }
    if contains_command_word(&args, &["curl", "wget"])
        && (args.contains("http://") || args.contains("https://"))
    {
        issues.push("downloads payload from URL at launch".to_owned());
    }

    let first_argument = arguments.first().copied().unwrap_or_default();
    let first_argument_name = Path::new(first_argument)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let program_name = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    if [
        "osascript",
        "python",
        "python3",
        "bash",
        "sh",
        "ruby",
        "perl",
    ]
    .contains(&first_argument_name)
        || [
            "osascript",
            "python",
            "python3",
            "bash",
            "sh",
            "ruby",
            "perl",
        ]
        .contains(&program_name)
    {
        let encoded_or_obfuscated = args.contains("base64")
            || args.contains("eval(")
            || args.contains("exec(")
            || args.contains("decode")
            || contains_openssl_enc(&args);
        if encoded_or_obfuscated {
            issues.push("executes encoded or obfuscated script".to_owned());
        }
    }

    let run_at_load = object.get("RunAtLoad").is_some_and(is_plist_truthy);
    let keep_alive = object.get("KeepAlive").is_some_and(is_plist_truthy);
    let standard_prefixes = ["/applications/", "/library/", "/usr/", "/system/", "/opt/"];
    if run_at_load
        && keep_alive
        && !program.is_empty()
        && !standard_prefixes
            .iter()
            .any(|prefix| lower_program.starts_with(prefix))
    {
        issues
            .push("aggressive persistence (RunAtLoad+KeepAlive) for non-system binary".to_owned());
    }
    if !program.is_empty() && !program.contains('*') && !Path::new(program).exists() {
        issues.push(format!("referenced program does not exist: {program}"));
    }
    Some(issues)
}

fn has_hidden_directory(program: &str) -> bool {
    let components = program.split('/').collect::<Vec<_>>();
    components
        .iter()
        .take(components.len().saturating_sub(1))
        .any(|component| component.starts_with('.') && component.len() > 1)
}

fn contains_command_word(value: &str, candidates: &[&str]) -> bool {
    value
        .split(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .any(|word| candidates.contains(&word))
}

fn contains_openssl_enc(value: &str) -> bool {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair[0] == "openssl" && pair[1] == "enc")
}

fn is_plist_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|number| number != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn hex_digest(digest: &[u8]) -> String {
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("formatting into a String cannot fail");
    }
    output
}
