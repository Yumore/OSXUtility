use crate::{CommandSpec, ProcessResult};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
#[cfg(windows)]
use std::time::SystemTime;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessRunner;

impl ProcessRunner {
    pub fn run(
        &self,
        spec: &CommandSpec,
        cancellation: &CancellationToken,
    ) -> Result<ProcessResult, AppError> {
        self.run_with_output_limits(spec, cancellation, usize::MAX, usize::MAX)
    }

    /// Execute a command while continuing to drain both pipes after their
    /// retained output reaches the configured limit. This keeps long scans
    /// from growing process memory without risking a child-process pipe block.
    pub fn run_with_output_limits(
        &self,
        spec: &CommandSpec,
        cancellation: &CancellationToken,
        max_stdout_bytes: usize,
        max_stderr_bytes: usize,
    ) -> Result<ProcessResult, AppError> {
        self.run_with_output_limits_and_persistence(
            spec,
            cancellation,
            max_stdout_bytes,
            max_stderr_bytes,
            true,
            || {},
        )
    }

    /// Keep process output available to the caller, but persist only timing and exit metadata.
    /// Use this for commands whose output can contain device or user data.
    pub fn run_with_output_limits_redacted(
        &self,
        spec: &CommandSpec,
        cancellation: &CancellationToken,
        max_stdout_bytes: usize,
        max_stderr_bytes: usize,
    ) -> Result<ProcessResult, AppError> {
        self.run_with_output_limits_and_persistence(
            spec,
            cancellation,
            max_stdout_bytes,
            max_stderr_bytes,
            false,
            || {},
        )
    }

    /// Keep process output available to the caller and invoke `on_spawn` only after the child
    /// process has been created successfully. This is useful when callers must distinguish a
    /// failed launch from a launched command whose outcome could not be confirmed.
    pub fn run_with_output_limits_redacted_on_spawn<F>(
        &self,
        spec: &CommandSpec,
        cancellation: &CancellationToken,
        max_stdout_bytes: usize,
        max_stderr_bytes: usize,
        on_spawn: F,
    ) -> Result<ProcessResult, AppError>
    where
        F: FnOnce(),
    {
        self.run_with_output_limits_and_persistence(
            spec,
            cancellation,
            max_stdout_bytes,
            max_stderr_bytes,
            false,
            on_spawn,
        )
    }

    fn run_with_output_limits_and_persistence<F>(
        &self,
        spec: &CommandSpec,
        cancellation: &CancellationToken,
        max_stdout_bytes: usize,
        max_stderr_bytes: usize,
        _persist_output: bool,
        on_spawn: F,
    ) -> Result<ProcessResult, AppError>
    where
        F: FnOnce(),
    {
        spec.validate()
            .map_err(|message| AppError::new(message).at_stage("验证外部程序"))?;
        self.verify_executable(spec)?;

        #[cfg(windows)]
        let started_at = SystemTime::now();
        let started = Instant::now();
        let mut command = Command::new(&spec.executable);
        command
            .args(&spec.arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        if let Some(directory) = &spec.working_directory {
            command.current_dir(directory);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                let message = format!("启动外部程序失败：{error}");
                #[cfg(windows)]
                let _ = app_platform_windows::append_system_process_log(
                    app_platform_windows::SystemProcessLogCapture {
                        executable: &spec.executable,
                        started_at,
                        exit_code: None,
                        elapsed: started.elapsed(),
                        timed_out: false,
                        cancelled: false,
                        stdout: "",
                        stderr: &message,
                        stdout_truncated: false,
                        stderr_truncated: false,
                    },
                );
                return Err(AppError::new(message).at_stage("启动进程"));
            }
        };
        on_spawn();
        let stdout = child.stdout.take().expect("piped stdout must be available");
        let stderr = child.stderr.take().expect("piped stderr must be available");
        let stdout_reader = thread::spawn(move || read_limited(stdout, max_stdout_bytes));
        let stderr_reader = thread::spawn(move || read_limited(stderr, max_stderr_bytes));
        let mut timed_out = false;
        let mut cancelled = false;
        let status = loop {
            if cancellation.is_cancelled() {
                cancelled = true;
                let _ = child.kill();
                break child.wait().map_err(|error| {
                    AppError::new(format!("等待已取消进程失败：{error}")).at_stage("取消进程")
                })?;
            }
            if started.elapsed() >= spec.timeout {
                timed_out = true;
                let _ = child.kill();
                break child.wait().map_err(|error| {
                    AppError::new(format!("等待超时进程失败：{error}")).at_stage("超时收尾")
                })?;
            }
            if let Some(status) = child
                .try_wait()
                .map_err(|error| AppError::new(format!("读取进程状态失败：{error}")))?
            {
                break status;
            }
            thread::sleep(Duration::from_millis(40));
        };
        let stdout = join_output(stdout_reader, "读取标准输出")?;
        let stderr = join_output(stderr_reader, "读取标准错误")?;
        let stdout_truncated = stdout.truncated;
        let stderr_truncated = stderr.truncated;
        let stdout = String::from_utf8_lossy(&stdout.bytes).into_owned();
        let stderr = String::from_utf8_lossy(&stderr.bytes).into_owned();
        let elapsed = started.elapsed();
        #[cfg(windows)]
        let log_write_error = app_platform_windows::append_system_process_log(
            app_platform_windows::SystemProcessLogCapture {
                executable: &spec.executable,
                started_at,
                exit_code: status.code(),
                elapsed,
                timed_out,
                cancelled,
                stdout: if _persist_output { &stdout } else { "" },
                stderr: if _persist_output { &stderr } else { "" },
                stdout_truncated,
                stderr_truncated,
            },
        )
        .err();
        #[cfg(not(windows))]
        let log_write_error = None;
        Ok(ProcessResult {
            exit_code: status.code(),
            stdout,
            stderr,
            stdout_truncated,
            stderr_truncated,
            elapsed,
            timed_out,
            cancelled,
            log_write_error,
        })
    }

    fn verify_executable(&self, spec: &CommandSpec) -> Result<(), AppError> {
        if let Some(expected) = &spec.expected_sha256 {
            let actual = sha256_file(&spec.executable)?;
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(
                    AppError::new("外部程序 SHA-256 与固定值不匹配。").at_stage("校验外部程序")
                );
            }
        }
        Ok(())
    }
}

fn sha256_file(path: &std::path::Path) -> Result<String, AppError> {
    let mut file = File::open(path).map_err(|error| {
        AppError::new(format!("读取外部程序失败：{error}")).at_stage("校验外部程序")
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| AppError::new(format!("读取外部程序失败：{error}")))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

#[derive(Debug)]
struct LimitedOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

fn read_limited(mut reader: impl Read, max_bytes: usize) -> std::io::Result<LimitedOutput> {
    let mut output = Vec::new();
    let mut truncated = false;
    let mut buffer = [0u8; 8192];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = max_bytes.saturating_sub(output.len());
        let retained = read.min(remaining);
        output.extend_from_slice(&buffer[..retained]);
        truncated |= retained < read;
    }
    Ok(LimitedOutput {
        bytes: output,
        truncated,
    })
}

fn join_output(
    reader: thread::JoinHandle<std::io::Result<LimitedOutput>>,
    stage: &str,
) -> Result<LimitedOutput, AppError> {
    reader
        .join()
        .map_err(|_| AppError::new("输出读取线程异常退出。"))?
        .map_err(|error| AppError::new(format!("读取进程输出失败：{error}")).at_stage(stage))
}

#[cfg(test)]
mod tests {
    use super::ProcessRunner;
    use crate::CommandSpec;
    use app_core::cancellation::CancellationToken;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn captures_output_from_explicit_executable() {
        let shell = std::env::var_os("COMSPEC").expect("Windows command interpreter path");
        let spec = CommandSpec {
            executable: PathBuf::from(shell),
            arguments: vec![
                OsString::from("/d"),
                OsString::from("/c"),
                OsString::from("echo runner-test"),
            ],
            working_directory: None,
            timeout: Duration::from_secs(5),
            expected_sha256: None,
        };
        let result = ProcessRunner
            .run(&spec, &CancellationToken::default())
            .expect("process starts");
        assert!(result.succeeded());
        assert!(result.stdout.contains("runner-test"));
    }

    #[test]
    fn bounded_output_keeps_draining_and_marks_truncation() {
        let shell = std::env::var_os("COMSPEC").expect("Windows command interpreter path");
        let spec = CommandSpec {
            executable: PathBuf::from(shell),
            arguments: vec![
                OsString::from("/d"),
                OsString::from("/c"),
                OsString::from("echo 123456789"),
            ],
            working_directory: None,
            timeout: Duration::from_secs(5),
            expected_sha256: None,
        };
        let result = ProcessRunner
            .run_with_output_limits(&spec, &CancellationToken::default(), 4, 4)
            .expect("bounded process starts");
        assert!(result.succeeded());
        assert_eq!(result.stdout.trim_end(), "1234");
        assert!(result.stdout_truncated);
        assert!(!result.stderr_truncated);
    }
}
