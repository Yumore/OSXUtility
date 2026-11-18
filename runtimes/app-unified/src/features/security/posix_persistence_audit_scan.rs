use app_core::cancellation::CancellationToken;
use app_integration::{CommandSpec, ProcessRunner};
use regex::Regex;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const MAX_COMMAND_OUTPUT: usize = 1024 * 1024;
const MAX_SYSTEMD_FILES: usize = 512;
const MAX_SYSTEMD_FILE_BYTES: usize = 64 * 1024;
const MAX_SYSTEMD_TOTAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_FINDINGS: usize = 500;
const MAX_ENTRY_CHARS: usize = 1024;

pub(crate) type Finding = (String, String, &'static str);

#[derive(Clone, Debug, Default)]
pub(crate) struct Report {
    pub(crate) items_reviewed: usize,
    pub(crate) findings: Vec<Finding>,
    pub(crate) warnings: Vec<&'static str>,
    pub(crate) truncated: bool,
}

pub(crate) fn scan(cancellation: &CancellationToken) -> Result<Report, String> {
    if cancellation.is_cancelled() {
        return Err("扫描已取消".to_owned());
    }
    let mut report = Report::default();
    if cfg!(target_os = "linux") {
        scan_crontab(&mut report, true, cancellation);
        if !cancellation.is_cancelled() {
            scan_linux_systemd_user_services(&mut report, cancellation);
        }
    } else if cfg!(target_os = "macos") {
        scan_crontab(&mut report, false, cancellation);
        if !cancellation.is_cancelled() {
            scan_macos_launchctl(&mut report, cancellation);
        }
    } else {
        return Err("This persistence audit is available on Linux and macOS only.".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("扫描已取消".to_owned());
    }
    Ok(report)
}

fn scan_crontab(report: &mut Report, linux: bool, cancellation: &CancellationToken) {
    let Some(executable) = find_executable(&["/usr/bin/crontab", "/bin/crontab"]) else {
        report
            .warnings
            .push("posix_persistence_crontab_unavailable");
        return;
    };
    let result = run_fixed_command(executable, &["-l"], Duration::from_secs(5), cancellation);
    let output = match result {
        Ok(output) => output,
        Err(_) => {
            report
                .warnings
                .push("posix_persistence_crontab_unavailable");
            return;
        }
    };
    if output.timed_out {
        report.warnings.push("posix_persistence_command_timed_out");
    }
    if output.stdout_truncated {
        report.truncated = true;
        report.warnings.push("posix_persistence_output_limited");
    }
    if output.stderr_truncated {
        report.truncated = true;
        report.warnings.push("posix_persistence_output_limited");
    }
    let no_crontab = output.exit_code == Some(1)
        && format!("{} {}", output.stdout, output.stderr)
            .to_ascii_lowercase()
            .contains("no crontab for ");
    if output.exit_code != Some(0) && !no_crontab {
        report
            .warnings
            .push("posix_persistence_crontab_unavailable");
    }
    for line in output.stdout.lines() {
        if cancellation.is_cancelled() {
            return;
        }
        let entry = line.trim();
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        report.items_reviewed = report.items_reviewed.saturating_add(1);
        analyze_crontab_entry(report, entry, linux);
    }
}

fn analyze_crontab_entry(report: &mut Report, entry: &str, linux: bool) {
    let downloads = matches_pattern(r"(?i)(curl|wget)", entry);
    let pipes_to_interpreter = if linux {
        matches_pattern(r"(?i)\|\s*(bash|sh|python)", entry)
    } else {
        matches_pattern(r"(?i)\|\s*(bash|sh|python|osascript)", entry)
    };
    if downloads && pipes_to_interpreter {
        add_finding(
            report,
            "crontab",
            entry,
            "posix_persistence_reason_download_pipe",
        );
    }
    if matches_pattern(r"(?i)/tmp/", entry) && !entry.contains("/tmp/cron") {
        add_finding(
            report,
            "crontab",
            entry,
            "posix_persistence_reason_temp_execution",
        );
    }
    let base64_decode_pattern = if linux {
        r"(?i)base64\s+(-d|--decode)"
    } else {
        r"(?i)base64\s+(-d|--decode|-D)"
    };
    if matches_pattern(base64_decode_pattern, entry)
        && matches_pattern(r"(?i)\|\s*(bash|sh)", entry)
    {
        add_finding(
            report,
            "crontab",
            entry,
            "posix_persistence_reason_base64_pipe",
        );
    }
    if !linux
        && matches_pattern(r"(?i)osascript", entry)
        && matches_pattern(r"(?i)(curl|wget|do shell script)", entry)
    {
        add_finding(
            report,
            "crontab",
            entry,
            "posix_persistence_reason_osascript_network",
        );
    }
}

fn scan_linux_systemd_user_services(report: &mut Report, cancellation: &CancellationToken) {
    let Some(home) = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    else {
        report.warnings.push("posix_persistence_home_unavailable");
        return;
    };
    let directory = home.join(".config/systemd/user");
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            report
                .warnings
                .push("posix_persistence_systemd_unavailable");
            return;
        }
    };
    let mut total_bytes = 0usize;
    for (index, entry) in entries.enumerate() {
        if cancellation.is_cancelled() {
            return;
        }
        if index >= MAX_SYSTEMD_FILES {
            report.truncated = true;
            report.warnings.push("posix_persistence_files_limited");
            break;
        }
        let Ok(entry) = entry else {
            report
                .warnings
                .push("posix_persistence_systemd_file_unreadable");
            continue;
        };
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => {
                report
                    .warnings
                    .push("posix_persistence_systemd_file_unreadable");
                continue;
            }
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("service") {
            continue;
        }
        let content = match read_bounded_regular_file(&path, MAX_SYSTEMD_FILE_BYTES) {
            Ok(content) => content,
            Err(_) => {
                report
                    .warnings
                    .push("posix_persistence_systemd_file_unreadable");
                continue;
            }
        };
        total_bytes = total_bytes.saturating_add(content.len());
        if total_bytes > MAX_SYSTEMD_TOTAL_BYTES {
            report.truncated = true;
            report.warnings.push("posix_persistence_files_limited");
            break;
        }
        let text = String::from_utf8_lossy(&content);
        report.items_reviewed = report.items_reviewed.saturating_add(1);
        analyze_systemd_service(report, &path, &text);
    }
}

fn analyze_systemd_service(report: &mut Report, path: &Path, content: &str) {
    let exec_start = content.lines().find_map(|line| {
        let line = line.trim();
        let (key, value) = line.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("ExecStart")
            .then(|| value.trim())
    });
    let Some(exec_start) = exec_start else {
        return;
    };
    let source = format!(
        "systemd: {}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("service")
    );
    if matches_pattern(r"(?i)/tmp/", exec_start) {
        add_finding(
            report,
            &source,
            exec_start,
            "posix_persistence_reason_temp_execution",
        );
    }
    if matches_pattern(r"(?i)(curl|wget).*\|\s*(bash|sh)", exec_start) {
        add_finding(
            report,
            &source,
            exec_start,
            "posix_persistence_reason_download_pipe",
        );
    }
    if matches_pattern(r"(?i)Restart\s*=\s*always", content)
        && matches_pattern(r"/\.[^/]+/", exec_start)
    {
        add_finding(
            report,
            &source,
            exec_start,
            "posix_persistence_reason_hidden_restart",
        );
    }
}

fn scan_macos_launchctl(report: &mut Report, cancellation: &CancellationToken) {
    let Some(executable) = find_executable(&["/bin/launchctl", "/usr/bin/launchctl"]) else {
        report
            .warnings
            .push("posix_persistence_launchctl_unavailable");
        return;
    };
    let output =
        match run_fixed_command(executable, &["list"], Duration::from_secs(10), cancellation) {
            Ok(output) => output,
            Err(_) => {
                report
                    .warnings
                    .push("posix_persistence_launchctl_unavailable");
                return;
            }
        };
    if output.timed_out {
        report.warnings.push("posix_persistence_command_timed_out");
    }
    if output.stdout_truncated {
        report.truncated = true;
        report.warnings.push("posix_persistence_output_limited");
    }
    if output.stderr_truncated {
        report.truncated = true;
        report.warnings.push("posix_persistence_output_limited");
    }
    if output.exit_code != Some(0) {
        report
            .warnings
            .push("posix_persistence_launchctl_unavailable");
    }
    for line in output.stdout.lines() {
        if cancellation.is_cancelled() {
            return;
        }
        let columns = line.split_whitespace().collect::<Vec<_>>();
        if columns.len() < 3 || columns[2] == "Label" {
            continue;
        }
        let label = columns[2];
        report.items_reviewed = report.items_reviewed.saturating_add(1);
        if suspicious_launchctl_label(label) {
            add_finding(
                report,
                &format!("launchctl: {label}"),
                label,
                "posix_persistence_reason_suspicious_launch_label",
            );
        }
    }
}

fn suspicious_launchctl_label(label: &str) -> bool {
    static LABEL: OnceLock<Regex> = OnceLock::new();
    let lower = label.to_ascii_lowercase();
    let trusted = [
        "com.apple.",
        "com.google.",
        "com.microsoft.",
        "org.mozilla.",
        "com.spotify.",
        "com.docker.",
    ];
    !trusted.iter().any(|prefix| lower.starts_with(prefix))
        && LABEL
            .get_or_init(|| {
                Regex::new(r"(?i).*\.(tmp|temp|cache)\.")
                    .expect("fixed launch label regex is valid")
            })
            .is_match(label)
}

fn add_finding(report: &mut Report, source: &str, entry: &str, reason_key: &'static str) {
    if report.findings.len() >= MAX_FINDINGS {
        report.truncated = true;
        return;
    }
    report.findings.push((
        source.chars().take(160).collect(),
        sanitize_entry(entry),
        reason_key,
    ));
}

fn sanitize_entry(entry: &str) -> String {
    entry
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_ENTRY_CHARS)
        .collect()
}

fn matches_pattern(pattern: &'static str, value: &str) -> bool {
    static PATTERNS: OnceLock<std::sync::Mutex<std::collections::HashMap<&'static str, Regex>>> =
        OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| std::sync::Mutex::new(Default::default()));
    let Ok(mut patterns) = patterns.lock() else {
        return false;
    };
    let expression = patterns
        .entry(pattern)
        .or_insert_with(|| Regex::new(pattern).expect("fixed persistence regex is valid"));
    expression.is_match(value)
}

fn find_executable(paths: &[&str]) -> Option<PathBuf> {
    paths
        .iter()
        .map(PathBuf::from)
        .find(|path| path.is_absolute() && path.is_file())
}

fn run_fixed_command(
    executable: PathBuf,
    arguments: &[&str],
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<app_integration::ProcessResult, app_core::error::AppError> {
    let spec = CommandSpec {
        executable,
        arguments: arguments.iter().map(OsString::from).collect(),
        working_directory: None,
        timeout,
        expected_sha256: None,
    };
    ProcessRunner.run_with_output_limits_redacted(
        &spec,
        cancellation,
        MAX_COMMAND_OUTPUT,
        64 * 1024,
    )
}

fn read_bounded_regular_file(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "not a bounded regular file",
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(limit.saturating_add(1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds read limit",
        ));
    }
    Ok(bytes)
}
