use app_core::kudu_disk_repair::{
    requires_reboot, summarize, DiskRepairProgress, DiskRepairResult, DiskRepairTool,
    KuduDiskRepairProvider,
};
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);

#[derive(Default)]
pub struct WindowsKuduDiskRepair {
    running: Mutex<bool>,
}

impl KuduDiskRepairProvider for WindowsKuduDiskRepair {
    fn run(
        &self,
        tool: DiskRepairTool,
        progress: &dyn Fn(DiskRepairProgress),
    ) -> Result<DiskRepairResult, String> {
        let mut running = self
            .running
            .lock()
            .map_err(|_| "磁盘修复状态锁已损坏。".to_owned())?;
        if *running {
            return Err("另一项磁盘修复任务正在运行。".to_owned());
        }
        *running = true;
        drop(running);
        let _guard = RunningGuard(&self.running);

        if !is_admin() {
            return Ok(DiskRepairResult {
                tool,
                success: false,
                exit_code: None,
                summary: format!("Administrator privileges required to run {}", tool.label()),
                log: String::new(),
                requires_reboot: false,
                needs_admin: true,
            });
        }

        let (executable, arguments) = repair_command(tool)?;
        progress(DiskRepairProgress {
            tool,
            percent: 0,
            message: format!("Starting {}…", tool.label()),
        });
        let (status, log) = run_command(executable, &arguments, tool, progress)?;
        let code = status.code();
        let (success, summary) = summarize(tool, code, &log);
        progress(DiskRepairProgress {
            tool,
            percent: 100,
            message: summary.clone(),
        });
        Ok(DiskRepairResult {
            tool,
            success,
            exit_code: code,
            summary,
            requires_reboot: requires_reboot(tool, &log),
            needs_admin: false,
            log,
        })
    }
}

struct RunningGuard<'a>(&'a Mutex<bool>);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.0.lock() {
            *running = false;
        }
    }
}

fn repair_command(tool: DiskRepairTool) -> Result<(PathBuf, Vec<&'static str>), String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| "无法读取 Windows SystemRoot。".to_owned())?;
    let (name, arguments): (&str, Vec<&str>) = match tool {
        DiskRepairTool::Sfc => ("sfc.exe", vec!["/scannow"]),
        DiskRepairTool::Dism => (
            "DISM.exe",
            vec!["/Online", "/Cleanup-Image", "/RestoreHealth"],
        ),
        DiskRepairTool::Chkdsk => ("chkdsk.exe", vec!["C:", "/scan"]),
    };
    let executable = root.join("System32").join(name);
    if !executable.is_file() {
        return Err(format!("找不到系统工具：{}", executable.display()));
    }
    Ok((executable, arguments))
}

fn run_command(
    executable: PathBuf,
    arguments: &[&str],
    tool: DiskRepairTool,
    progress: &dyn Fn(DiskRepairProgress),
) -> Result<(ExitStatus, String), String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| "无法读取 Windows SystemRoot。".to_owned())?;
    let cmd = root.join("System32").join("cmd.exe");
    let command_line = format!(
        "chcp 65001 >nul && \"{}\" {}",
        executable.display(),
        arguments.join(" ")
    );
    let mut child = Command::new(cmd)
        .args(["/d", "/s", "/c", &command_line])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("无法启动 {}：{error}", tool.label()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取系统修复工具标准输出。".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取系统修复工具错误输出。".to_owned())?;
    let (sender, receiver) = std::sync::mpsc::channel::<String>();
    let stdout_reader = thread::spawn({
        let sender = sender.clone();
        move || read_lines(stdout, sender)
    });
    let stderr_reader = thread::spawn(move || read_lines(stderr, sender));
    let started = Instant::now();
    let mut log = String::new();
    let mut last_percent = 0_i16;
    let status = loop {
        while let Ok(line) = receiver.try_recv() {
            append_log(&mut log, &line);
            if let Some(percent) = app_core::kudu_disk_repair::progress_percent(tool, &line) {
                if percent > last_percent {
                    last_percent = percent;
                    progress(DiskRepairProgress {
                        tool,
                        percent,
                        message: format!("{}: {percent}% complete", tool.label()),
                    });
                }
            }
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                terminate_process_tree(&mut child);
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("读取 {} 进程状态失败：{error}", tool.label()));
            }
        }
        if started.elapsed() >= COMMAND_TIMEOUT {
            terminate_process_tree(&mut child);
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            return Err(format!("{} 执行超过 2 小时，已终止。", tool.label()));
        }
        thread::sleep(Duration::from_millis(100));
    };
    let _ = stdout_reader.join();
    let _ = stderr_reader.join();
    while let Ok(line) = receiver.try_recv() {
        append_log(&mut log, &line);
    }
    Ok((status, log))
}

fn terminate_process_tree(child: &mut std::process::Child) {
    if let Some(root) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        let taskkill = root.join("System32").join("taskkill.exe");
        let pid = child.id().to_string();
        let _ = crate::run_hidden_output(
            Command::new(&taskkill).args(["/T", "/F", "/PID", &pid]),
            &taskkill,
        );
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn read_lines<R: std::io::Read + Send + 'static>(
    reader: R,
    sender: std::sync::mpsc::Sender<String>,
) {
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) => break,
            Ok(_) => {
                let line = decode_console_line(&bytes);
                if sender.send(line).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

fn decode_console_line(bytes: &[u8]) -> String {
    let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    let bytes = bytes.strip_suffix(b"\r").unwrap_or(bytes);
    if bytes.chunks_exact(2).filter(|pair| pair[1] == 0).count() > bytes.len() / 6 {
        let mut wide = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        while wide
            .last()
            .is_some_and(|unit| matches!(unit, 0x000a | 0x000d))
        {
            wide.pop();
        }
        String::from_utf16_lossy(&wide)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn append_log(log: &mut String, line: &str) {
    if log.len() >= MAX_OUTPUT_BYTES {
        return;
    }
    let remaining = MAX_OUTPUT_BYTES - log.len();
    if !log.is_empty() {
        log.push('\n');
    }
    if line.len() <= remaining {
        log.push_str(line);
    } else {
        let mut end = remaining;
        while !line.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        log.push_str(&line[..end]);
        log.push_str("\n[output truncated at 2 MiB]");
    }
}

fn is_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

#[cfg(test)]
mod tests {
    use super::{append_log, decode_console_line, repair_command, MAX_OUTPUT_BYTES};
    use app_core::kudu_disk_repair::DiskRepairTool;

    #[test]
    fn decodes_utf8_and_sfc_utf16le_console_lines() {
        assert_eq!(
            decode_console_line("Progress 42%".as_bytes()),
            "Progress 42%"
        );
        assert_eq!(
            decode_console_line(&[b'S', 0, b'F', 0, b'C', 0, b'\n', 0]),
            "SFC"
        );
    }

    #[test]
    fn retained_log_is_bounded() {
        let mut log = String::new();
        append_log(&mut log, &"x".repeat(MAX_OUTPUT_BYTES + 1));
        assert!(log.len() < MAX_OUTPUT_BYTES + 64);
        assert!(log.contains("output truncated"));
    }

    #[test]
    fn system_tool_arguments_are_fixed_by_tool() {
        assert_eq!(repair_command(DiskRepairTool::Sfc).unwrap().1, ["/scannow"]);
        assert_eq!(
            repair_command(DiskRepairTool::Dism).unwrap().1,
            ["/Online", "/Cleanup-Image", "/RestoreHealth"]
        );
        assert_eq!(
            repair_command(DiskRepairTool::Chkdsk).unwrap().1,
            ["C:", "/scan"]
        );
    }
}
