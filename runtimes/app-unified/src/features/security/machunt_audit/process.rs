use std::ffi::OsStr;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

pub(super) struct BoundedCommandOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub success: bool,
}

pub(super) struct DrainedCommandOutput {
    pub stdout: Vec<u8>,
    pub success: bool,
    pub timed_out: bool,
    pub truncated: bool,
}

pub(super) fn run_bounded_output(
    executable: &str,
    arguments: &[&str],
    timeout: Duration,
    max_stream_bytes: u64,
) -> Result<BoundedCommandOutput, &'static str> {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| "the system command is unavailable")?;
    let Some(stdout) = child.stdout.take() else {
        super::terminate_group(&mut child);
        let _ = child.wait();
        return Err("the system command output could not be captured");
    };
    let Some(stderr) = child.stderr.take() else {
        super::terminate_group(&mut child);
        let _ = child.wait();
        return Err("the system command output could not be captured");
    };
    let stdout_reader = thread::Builder::new()
        .name("machunt-stdout".to_owned())
        .spawn(move || read_capped(stdout, max_stream_bytes))
        .map_err(|_| {
            super::terminate_group(&mut child);
            let _ = child.wait();
            "the system command output reader could not start"
        })?;
    let stderr_reader = match thread::Builder::new()
        .name("machunt-stderr".to_owned())
        .spawn(move || read_capped(stderr, max_stream_bytes))
    {
        Ok(reader) => reader,
        Err(_) => {
            super::terminate_group(&mut child);
            let _ = child.wait();
            let _ = stdout_reader.join();
            return Err("the system command output reader could not start");
        }
    };

    let wait_result = super::wait_bounded(&mut child, timeout);
    let stdout = stdout_reader
        .join()
        .map_err(|_| "the system command output reader stopped unexpectedly")??;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "the system command error reader stopped unexpectedly")??;
    let (status, timed_out) = wait_result.map_err(|_| "the system command could not be stopped")?;
    if timed_out {
        return Err("the system command exceeded its time limit");
    }
    if stdout.len() as u64 > max_stream_bytes || stderr.len() as u64 > max_stream_bytes {
        return Err("the system command output exceeded its size limit");
    }
    Ok(BoundedCommandOutput {
        stdout,
        stderr,
        success: status.success(),
    })
}

pub(super) fn run_bounded_stdout_draining(
    executable: &str,
    arguments: &[&OsStr],
    timeout: Duration,
    max_stdout_bytes: usize,
) -> Result<DrainedCommandOutput, &'static str> {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|_| "the system command is unavailable")?;
    let Some(stdout) = child.stdout.take() else {
        super::terminate_group(&mut child);
        let _ = child.wait();
        return Err("the system command output could not be captured");
    };
    let stdout_reader = thread::Builder::new()
        .name("machunt-bounded-stdout".to_owned())
        .spawn(move || read_capped_while_draining(stdout, max_stdout_bytes))
        .map_err(|_| {
            super::terminate_group(&mut child);
            let _ = child.wait();
            "the system command output reader could not start"
        })?;

    let wait_result = super::wait_bounded(&mut child, timeout);
    let (stdout, truncated) = stdout_reader
        .join()
        .map_err(|_| "the system command output reader stopped unexpectedly")??;
    let (status, timed_out) = wait_result.map_err(|_| "the system command could not be stopped")?;
    Ok(DrainedCommandOutput {
        stdout,
        success: status.success(),
        timed_out,
        truncated,
    })
}

fn read_capped<R: Read>(reader: R, max_stream_bytes: u64) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    reader
        .take(max_stream_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map(|_| bytes)
        .map_err(|_| "the system command output could not be read")
}

fn read_capped_while_draining<R: Read>(
    mut reader: R,
    max_bytes: usize,
) -> Result<(Vec<u8>, bool), &'static str> {
    let mut retained = Vec::with_capacity(max_bytes.min(64 * 1024));
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|_| "the system command output could not be read")?;
        if read == 0 {
            break;
        }
        let remaining = max_bytes.saturating_sub(retained.len());
        let keep = read.min(remaining);
        retained.extend_from_slice(&buffer[..keep]);
        truncated |= keep < read;
    }
    Ok((retained, truncated))
}
