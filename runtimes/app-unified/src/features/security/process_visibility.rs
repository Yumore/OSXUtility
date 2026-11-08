#[cfg(target_os = "macos")]
use std::collections::{BTreeSet, HashMap};
#[cfg(target_os = "macos")]
use std::process::Command;
#[cfg(target_os = "macos")]
use std::time::Duration;

#[cfg(target_os = "macos")]
const SNAPSHOT_COUNT: u8 = 3;
#[cfg(target_os = "macos")]
const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(150);
#[cfg(target_os = "macos")]
const MAX_PROCESS_COUNT: usize = 250_000;
#[cfg(target_os = "macos")]
const MAX_FINDINGS: usize = 200;

#[derive(Clone, Debug)]
pub struct Finding {
    pub pid: i32,
    pub source: &'static str,
    pub path: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub findings: Vec<Finding>,
    pub libproc_process_count: usize,
    pub ps_process_count: usize,
    pub truncated: bool,
}

pub fn scan() -> Result<Report, String> {
    #[cfg(not(target_os = "macos"))]
    {
        return Err("Process visibility cross-checks are available on macOS only.".to_owned());
    }

    #[cfg(target_os = "macos")]
    {
        scan_macos()
    }
}

#[cfg(target_os = "macos")]
fn scan_macos() -> Result<Report, String> {
    let mut libproc_only = HashMap::<i32, u8>::new();
    let mut ps_only = HashMap::<i32, u8>::new();
    let mut report = Report::default();

    for snapshot in 0..SNAPSHOT_COUNT {
        let libproc = process_ids_from_libproc()?;
        let ps = process_ids_from_ps()?;
        report.libproc_process_count = libproc.len();
        report.ps_process_count = ps.len();
        for pid in libproc.difference(&ps) {
            let count = libproc_only.entry(*pid).or_default();
            *count = count.saturating_add(1);
        }
        for pid in ps.difference(&libproc) {
            let count = ps_only.entry(*pid).or_default();
            *count = count.saturating_add(1);
        }
        if snapshot + 1 < SNAPSHOT_COUNT {
            std::thread::sleep(SNAPSHOT_INTERVAL);
        }
    }

    let mut persistent = libproc_only
        .into_iter()
        .filter_map(|(pid, count)| (count == SNAPSHOT_COUNT).then_some((pid, "proc_listallpids")))
        .chain(
            ps_only
                .into_iter()
                .filter_map(|(pid, count)| (count == SNAPSHOT_COUNT).then_some((pid, "/bin/ps"))),
        )
        .collect::<Vec<_>>();
    persistent.sort_by_key(|(pid, source)| (*pid, *source));
    report.truncated = persistent.len() > MAX_FINDINGS;
    report.findings = persistent
        .into_iter()
        .take(MAX_FINDINGS)
        .map(|(pid, source)| Finding {
            pid,
            source,
            path: process_path(pid),
        })
        .collect();
    Ok(report)
}

#[cfg(target_os = "macos")]
fn process_ids_from_libproc() -> Result<BTreeSet<i32>, String> {
    let initial_count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
    if initial_count <= 0 {
        return Err("macOS proc_listallpids returned no process list.".to_owned());
    }
    let mut capacity = (initial_count as usize + 32).max(64);
    for _ in 0..3 {
        if capacity > MAX_PROCESS_COUNT {
            return Err("Process list exceeds the 250,000 PID safety limit.".to_owned());
        }
        let mut pids = vec![0i32; capacity];
        let buffer_bytes = pids.len() * std::mem::size_of::<i32>();
        let count = unsafe {
            proc_listallpids(
                pids.as_mut_ptr().cast(),
                i32::try_from(buffer_bytes)
                    .map_err(|_| "Process list buffer size is unsupported.".to_owned())?,
            )
        };
        if count < 0 {
            return Err("macOS proc_listallpids failed.".to_owned());
        }
        if (count as usize) < capacity {
            return Ok(pids
                .into_iter()
                .take(count as usize)
                .filter(|pid| *pid > 1)
                .collect());
        }
        capacity = count as usize + 32;
    }
    Err("macOS proc_listallpids process list kept changing.".to_owned())
}

#[cfg(target_os = "macos")]
fn process_ids_from_ps() -> Result<BTreeSet<i32>, String> {
    let output = Command::new("/bin/ps")
        .args(["-A", "-o", "pid="])
        .output()
        .map_err(|error| format!("Could not start /bin/ps: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "/bin/ps could not enumerate processes: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    if output.stdout.len() > MAX_PROCESS_COUNT * 16 {
        return Err("/bin/ps output exceeds the process-list safety limit.".to_owned());
    }
    let pids = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<i32>().ok())
        .filter(|pid| *pid > 1)
        .collect::<BTreeSet<_>>();
    if pids.len() > MAX_PROCESS_COUNT {
        return Err("/bin/ps process list exceeds the 250,000 PID safety limit.".to_owned());
    }
    Ok(pids)
}

#[cfg(target_os = "macos")]
pub(crate) fn process_path(pid: i32) -> Option<String> {
    let mut buffer = vec![0u8; 4096];
    let length = unsafe { proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
    if length <= 0 || length as usize >= buffer.len() {
        return None;
    }
    buffer.truncate(length as usize);
    Some(String::from_utf8_lossy(&buffer).into_owned())
}

#[cfg(target_os = "macos")]
#[link(name = "proc")]
unsafe extern "C" {
    fn proc_listallpids(buffer: *mut std::ffi::c_void, buffersize: i32) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut std::ffi::c_void, buffersize: u32) -> i32;
}
