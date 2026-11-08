use app_core::kudu_winre_status::{
    parse_winre_info, KuduWinReInfo, KuduWinReStatusError, KuduWinReStatusProvider,
};
#[cfg(windows)]
use std::io::Read;
#[cfg(windows)]
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;
#[cfg(windows)]
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduWinReStatus;

impl KuduWinReStatusProvider for WindowsKuduWinReStatus {
    fn get_status(&self) -> Result<KuduWinReInfo, KuduWinReStatusError> {
        #[cfg(windows)]
        {
            get_windows_winre_status()
        }
        #[cfg(not(windows))]
        {
            Err(KuduWinReStatusError::UnsupportedPlatform)
        }
    }
}

#[cfg(windows)]
fn get_windows_winre_status() -> Result<KuduWinReInfo, KuduWinReStatusError> {
    if !crate::win11_debloat_start_menu::is_elevated() {
        return Err(KuduWinReStatusError::PermissionDenied);
    }
    let executable = match reagentc_path() {
        Ok(executable) => executable,
        Err(KuduWinReStatusError::Failed(message)) => {
            return Ok(parse_winre_info("", Some(&message)));
        }
        Err(error) => return Ok(parse_winre_info("", Some(&format!("{error:?}")))),
    };
    let (status, stdout, stderr, timed_out) = match run_reagentc(&executable) {
        Ok(result) => result,
        Err(KuduWinReStatusError::Failed(message)) => {
            return Ok(parse_winre_info("", Some(&message)));
        }
        Err(error) => return Ok(parse_winre_info("", Some(&format!("{error:?}")))),
    };
    let failure_detail = if timed_out {
        Some("reagentc /info timed out after 30 seconds".to_owned())
    } else if !status.success() {
        Some(if stderr.trim().is_empty() {
            format!("reagentc /info failed with exit code {:?}", status.code())
        } else {
            stderr
        })
    } else {
        None
    };
    Ok(parse_winre_info(&stdout, failure_detail.as_deref()))
}

#[cfg(windows)]
fn reagentc_path() -> Result<std::path::PathBuf, KuduWinReStatusError> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(KuduWinReStatusError::Failed(format!(
            "读取 Windows System32 路径失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let directory = OsString::from_wide(&buffer[..length]);
    let executable = PathBuf::from(directory).join("reagentc.exe");
    if !executable.is_file() {
        return Err(KuduWinReStatusError::Failed(format!(
            "找不到系统恢复工具：{}",
            executable.display()
        )));
    }
    Ok(executable)
}

#[cfg(windows)]
fn run_reagentc(
    executable: &std::path::Path,
) -> Result<(std::process::ExitStatus, String, String, bool), KuduWinReStatusError> {
    let mut child = Command::new(executable)
        .arg("/info")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| {
            KuduWinReStatusError::Failed(format!("无法启动 reagentc /info：{error}"))
        })?;
    let stdout = child.stdout.take().expect("piped stdout must be available");
    let stderr = child.stderr.take().expect("piped stderr must be available");
    let stdout_reader = thread::spawn(move || read_output(stdout));
    let stderr_reader = thread::spawn(move || read_output(stderr));
    let started = Instant::now();
    let (status, timed_out) = loop {
        if started.elapsed() >= COMMAND_TIMEOUT {
            let _ = child.kill();
            let status = child.wait().map_err(|error| {
                KuduWinReStatusError::Failed(format!("终止超时的 reagentc 进程失败：{error}"))
            })?;
            break (status, true);
        }
        match child.try_wait() {
            Ok(Some(status)) => break (status, false),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(KuduWinReStatusError::Failed(format!(
                    "读取 reagentc 进程状态失败：{error}"
                )));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| KuduWinReStatusError::Failed("读取 reagentc 输出线程异常退出。".to_owned()))?
        .map_err(|error| {
            KuduWinReStatusError::Failed(format!("读取 reagentc 输出失败：{error}"))
        })?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| {
            KuduWinReStatusError::Failed("读取 reagentc 错误输出线程异常退出。".to_owned())
        })?
        .map_err(|error| {
            KuduWinReStatusError::Failed(format!("读取 reagentc 错误输出失败：{error}"))
        })?;
    Ok((
        status,
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
        timed_out,
    ))
}

#[cfg(windows)]
fn read_output(mut reader: impl Read) -> std::io::Result<Vec<u8>> {
    let mut output = Vec::new();
    reader.read_to_end(&mut output)?;
    Ok(output)
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;
