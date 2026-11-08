use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const MAX_RETAINED_OUTPUT_BYTES: usize = 32 * 1024;

static PROCESS_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub struct SystemProcessLogCapture<'a> {
    pub executable: &'a Path,
    pub started_at: SystemTime,
    pub exit_code: Option<i32>,
    pub elapsed: Duration,
    pub timed_out: bool,
    pub cancelled: bool,
    pub stdout: &'a str,
    pub stderr: &'a str,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
}

pub fn run_hidden_output(command: &mut Command, executable: &Path) -> std::io::Result<Output> {
    let started_at = SystemTime::now();
    let started = Instant::now();
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    match command.output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let _ = append_system_process_log(SystemProcessLogCapture {
                executable,
                started_at,
                exit_code: output.status.code(),
                elapsed: started.elapsed(),
                timed_out: false,
                cancelled: false,
                stdout: &stdout,
                stderr: &stderr,
                stdout_truncated: false,
                stderr_truncated: false,
            });
            Ok(output)
        }
        Err(error) => {
            let error_message = error.to_string();
            let _ = append_system_process_log(SystemProcessLogCapture {
                executable,
                started_at,
                exit_code: None,
                elapsed: started.elapsed(),
                timed_out: false,
                cancelled: false,
                stdout: "",
                stderr: &error_message,
                stdout_truncated: false,
                stderr_truncated: false,
            });
            Err(error)
        }
    }
}

pub fn append_system_process_log(capture: SystemProcessLogCapture<'_>) -> Result<(), String> {
    let started_at_millis = capture
        .started_at
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let timestamp = super::audit_report::format_timestamp(started_at_millis);
    let date_folder = timestamp.get(..10).unwrap_or("1970-01-01").replace('-', "");
    let executable = capture
        .executable
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_owned());
    let (stdout, stdout_was_capped) = cap_output(capture.stdout);
    let (stderr, stderr_was_capped) = cap_output(capture.stderr);
    let record = serde_json::json!({
        "schemaVersion": 1,
        "timestamp": timestamp,
        "executable": executable,
        "exitCode": capture.exit_code,
        "elapsedMs": capture.elapsed.as_millis(),
        "timedOut": capture.timed_out,
        "cancelled": capture.cancelled,
        "stdout": stdout,
        "stderr": stderr,
        "stdoutTruncated": capture.stdout_truncated || stdout_was_capped,
        "stderrTruncated": capture.stderr_truncated || stderr_was_capped,
    });
    let mut bytes =
        serde_json::to_vec(&record).map_err(|error| format!("序列化系统进程日志失败：{error}"))?;
    bytes.push(b'\n');

    let _lock = PROCESS_LOG_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .map_err(|_| "系统进程日志锁已损坏。".to_owned())?;
    let report_directory = super::audit_report::locate_tool_root()
        .map_err(|error| error.to_string())?
        .join("reports")
        .join(date_folder);
    fs::create_dir_all(&report_directory)
        .map_err(|error| format!("创建系统进程日志目录失败：{error}"))?;
    let path = report_directory.join("system-processes.jsonl");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|error| format!("打开系统进程日志失败：{error}"))?;
    file.write_all(&bytes)
        .map_err(|error| format!("写入系统进程日志失败：{error}"))
}

fn cap_output(value: &str) -> (String, bool) {
    if value.len() <= MAX_RETAINED_OUTPUT_BYTES {
        return (value.to_owned(), false);
    }
    let mut end = MAX_RETAINED_OUTPUT_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (format!("{}\n[日志截断]", &value[..end]), true)
}
