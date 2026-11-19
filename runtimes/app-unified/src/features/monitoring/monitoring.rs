use std::time::{SystemTime, UNIX_EPOCH};
use sysinfo::{Disks, MINIMUM_CPU_UPDATE_INTERVAL, Networks, Pid, ProcessesToUpdate, System};

#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString};

pub const RECENT_CPU_HISTORY_LIMIT: usize = 60;
const SMART_PROCESS_MIN_MEMORY_BYTES: u64 = 400 * 1_024 * 1_024;
const SMART_PROCESS_MIN_UPTIME_SECONDS: u64 = 60 * 60;
const SMART_PROCESS_MAX_CPU_PERCENT: f32 = 2.0;

#[path = "battery.rs"]
pub(crate) mod battery;
#[path = "cpu_breakdown.rs"]
mod cpu_breakdown;
#[path = "memory_details.rs"]
pub(crate) mod memory_details;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThermalCondition {
    Nominal,
    Fair,
    Serious,
    Critical,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProcessSort {
    Memory,
    Cpu,
}

impl ProcessSort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Memory => "Memory",
            Self::Cpu => "CPU",
        }
    }
}

impl ThermalCondition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nominal => "Normal",
            Self::Fair => "Fair",
            Self::Serious => "Serious",
            Self::Critical => "Critical",
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "macos_accelerator.rs"]
mod macos_accelerator;

pub struct Snapshot {
    pub cpu_percent: f32,
    pub cpu_user_percent: Option<f32>,
    pub cpu_system_percent: Option<f32>,
    pub thermal_condition: Option<ThermalCondition>,
    pub processor_name: Option<String>,
    pub logical_core_count: usize,
    pub per_core_cpu_percent: Vec<f32>,
    pub load_average: Option<[f64; 3]>,
    pub used_memory: u64,
    pub total_memory: u64,
    pub used_swap: u64,
    pub battery: Option<battery::BatteryStatus>,
    pub memory_active_bytes: Option<u64>,
    pub memory_wired_bytes: Option<u64>,
    pub memory_compressed_bytes: Option<u64>,
    #[cfg(target_os = "windows")]
    pub memory_nonpaged_pool_bytes: Option<u64>,
    pub memory_free_bytes: Option<u64>,
    pub memory_pressure: Option<memory_details::MemoryPressure>,
    pub swap_in_bytes_per_second: Option<f64>,
    pub swap_out_bytes_per_second: Option<f64>,
    pub process_count: usize,
    pub processes: Vec<ProcessRow>,
    pub processes_by_memory: Vec<ProcessRow>,
    pub smart_kill_candidates: Vec<ProcessRow>,
    pub system_information: SystemInformation,
    pub disks: Vec<DiskRow>,
    pub networks: Vec<NetworkRow>,
    #[cfg(target_os = "macos")]
    pub gpu_usage_percent: Option<f64>,
    #[cfg(target_os = "macos")]
    pub temperature_celsius: Option<f64>,
    #[cfg(target_os = "macos")]
    pub fan_speed_rpm: Option<f64>,
}

#[derive(Clone, Default)]
pub struct SystemInformation {
    pub model_identifier: Option<String>,
    pub operating_system_version: Option<String>,
    pub uptime_seconds: Option<u64>,
}

pub struct DiskRow {
    pub mount: String,
    pub total: u64,
    pub available: u64,
}

pub struct NetworkRow {
    pub name: String,
    pub received: u64,
    pub transmitted: u64,
    pub receive_rate: Option<f64>,
    pub transmit_rate: Option<f64>,
}

#[derive(Clone)]
pub struct ProcessRow {
    pub pid: String,
    pub name: String,
    pub start_time: u64,
    pub owned_by_current_user: bool,
    pub cpu_percent: f32,
    pub memory: u64,
}

pub fn sample() -> Result<Snapshot, String> {
    let mut system = System::new_all().map_err(|error| error.to_string())?;
    std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_cpu_usage();
    system.refresh_memory();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let current_user = system
        .process(Pid::from_u32(std::process::id()))
        .and_then(|process| process.user_id());
    let mut all_processes = system
        .processes()
        .iter()
        .map(|(pid, process)| ProcessRow {
            pid: pid.to_string(),
            name: process.name().to_string_lossy().into_owned(),
            start_time: process.start_time(),
            owned_by_current_user: current_user.is_some() && process.user_id() == current_user,
            cpu_percent: process.cpu_usage(),
            memory: process.memory(),
        })
        .collect::<Vec<_>>();
    let process_count = all_processes.len();
    let now_seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let current_process_id = std::process::id();
    let mut smart_kill_candidates = all_processes
        .iter()
        .filter(|process| {
            process.owned_by_current_user
                && process
                    .pid
                    .parse::<u32>()
                    .is_ok_and(|pid| pid > 1 && pid != current_process_id)
                && process.start_time > 0
                && now_seconds.saturating_sub(process.start_time)
                    >= SMART_PROCESS_MIN_UPTIME_SECONDS
                && process.memory >= SMART_PROCESS_MIN_MEMORY_BYTES
                && process.cpu_percent.is_finite()
                && (0.0..SMART_PROCESS_MAX_CPU_PERCENT).contains(&process.cpu_percent)
        })
        .cloned()
        .collect::<Vec<_>>();
    smart_kill_candidates.sort_by(|left, right| right.memory.cmp(&left.memory));
    smart_kill_candidates.truncate(5);
    all_processes.sort_by(|left, right| {
        right
            .cpu_percent
            .total_cmp(&left.cpu_percent)
            .then(right.memory.cmp(&left.memory))
    });
    let processes = all_processes.iter().take(30).cloned().collect();
    all_processes.sort_by(|left, right| {
        right
            .memory
            .cmp(&left.memory)
            .then(right.cpu_percent.total_cmp(&left.cpu_percent))
    });
    let processes_by_memory = all_processes.iter().take(30).cloned().collect();
    let mut disks = Disks::new_with_refreshed_list()
        .map(|disks| {
            disks
                .iter()
                .filter(|disk| disk.total_space() > 0)
                .map(|disk| DiskRow {
                    mount: disk.mount_point().display().to_string(),
                    total: disk.total_space(),
                    available: disk.available_space(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    disks.sort_by(|left, right| left.mount.cmp(&right.mount));
    disks.truncate(8);
    let mut networks = Networks::new_with_refreshed_list()
        .map(|networks| {
            networks
                .iter()
                .map(|(name, network)| NetworkRow {
                    name: name.to_string_lossy().into_owned(),
                    received: network.total_received(),
                    transmitted: network.total_transmitted(),
                    receive_rate: None,
                    transmit_rate: None,
                })
                .filter(|row| {
                    include_network_interface(&row.name)
                        && (row.received > 0 || row.transmitted > 0)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    networks.sort_by(|left, right| {
        right
            .received
            .saturating_add(right.transmitted)
            .cmp(&left.received.saturating_add(left.transmitted))
            .then(left.name.cmp(&right.name))
    });
    networks.truncate(8);
    #[cfg(target_os = "macos")]
    let accelerator = macos_accelerator::sample();
    let cpu_details = cpu_details(&system);
    let cpu_breakdown = cpu_breakdown::sample();
    let memory_details = memory_details::sample(system.total_memory(), system.used_memory());
    Ok(Snapshot {
        cpu_percent: system.global_cpu_usage(),
        cpu_user_percent: cpu_breakdown.user_percent,
        cpu_system_percent: cpu_breakdown.system_percent,
        thermal_condition: cpu_breakdown.thermal_condition,
        processor_name: cpu_details.processor_name,
        logical_core_count: cpu_details.per_core_cpu_percent.len(),
        per_core_cpu_percent: cpu_details.per_core_cpu_percent,
        load_average: cpu_details.load_average,
        used_memory: system.used_memory(),
        total_memory: system.total_memory(),
        used_swap: system.used_swap(),
        battery: battery::sample(),
        memory_active_bytes: memory_details.active_bytes,
        memory_wired_bytes: memory_details.wired_bytes,
        memory_compressed_bytes: memory_details.compressed_bytes,
        #[cfg(target_os = "windows")]
        memory_nonpaged_pool_bytes: memory_details.nonpaged_pool_bytes,
        memory_free_bytes: memory_details.free_bytes,
        memory_pressure: memory_details.pressure,
        swap_in_bytes_per_second: memory_details.swap_in_bytes_per_second,
        swap_out_bytes_per_second: memory_details.swap_out_bytes_per_second,
        process_count,
        processes,
        processes_by_memory,
        smart_kill_candidates,
        system_information: collect_system_information(),
        disks,
        networks,
        #[cfg(target_os = "macos")]
        gpu_usage_percent: accelerator.gpu_usage_percent,
        #[cfg(target_os = "macos")]
        temperature_celsius: accelerator.temperature_celsius,
        #[cfg(target_os = "macos")]
        fan_speed_rpm: accelerator.fan_speed_rpm,
    })
}

pub fn sample_menu_bar(sample_accelerator: bool) -> Result<Snapshot, String> {
    let mut system = System::new().map_err(|error| error.to_string())?;
    system.refresh_cpu_usage();
    std::thread::sleep(MINIMUM_CPU_UPDATE_INTERVAL);
    system.refresh_cpu_usage();
    system.refresh_memory();

    let mut disks = Disks::new_with_refreshed_list()
        .map(|disks| {
            disks
                .iter()
                .filter(|disk| disk.total_space() > 0)
                .map(|disk| DiskRow {
                    mount: disk.mount_point().display().to_string(),
                    total: disk.total_space(),
                    available: disk.available_space(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    disks.sort_by(|left, right| left.mount.cmp(&right.mount));
    disks.truncate(8);

    let mut networks = Networks::new_with_refreshed_list()
        .map(|networks| {
            networks
                .iter()
                .map(|(name, network)| NetworkRow {
                    name: name.to_string_lossy().into_owned(),
                    received: network.total_received(),
                    transmitted: network.total_transmitted(),
                    receive_rate: None,
                    transmit_rate: None,
                })
                .filter(|row| {
                    include_network_interface(&row.name)
                        && (row.received > 0 || row.transmitted > 0)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    networks.sort_by(|left, right| {
        right
            .received
            .saturating_add(right.transmitted)
            .cmp(&left.received.saturating_add(left.transmitted))
            .then(left.name.cmp(&right.name))
    });
    networks.truncate(8);
    #[cfg(target_os = "macos")]
    let accelerator = if sample_accelerator {
        macos_accelerator::sample()
    } else {
        macos_accelerator::AcceleratorMetrics::default()
    };
    #[cfg(not(target_os = "macos"))]
    let _ = sample_accelerator;
    let cpu_details = cpu_details(&system);
    let cpu_breakdown = cpu_breakdown::sample();
    let memory_details = memory_details::sample(system.total_memory(), system.used_memory());

    Ok(Snapshot {
        cpu_percent: system.global_cpu_usage(),
        cpu_user_percent: cpu_breakdown.user_percent,
        cpu_system_percent: cpu_breakdown.system_percent,
        thermal_condition: cpu_breakdown.thermal_condition,
        processor_name: cpu_details.processor_name,
        logical_core_count: cpu_details.per_core_cpu_percent.len(),
        per_core_cpu_percent: cpu_details.per_core_cpu_percent,
        load_average: cpu_details.load_average,
        used_memory: system.used_memory(),
        total_memory: system.total_memory(),
        used_swap: system.used_swap(),
        battery: battery::sample(),
        memory_active_bytes: memory_details.active_bytes,
        memory_wired_bytes: memory_details.wired_bytes,
        memory_compressed_bytes: memory_details.compressed_bytes,
        #[cfg(target_os = "windows")]
        memory_nonpaged_pool_bytes: memory_details.nonpaged_pool_bytes,
        memory_free_bytes: memory_details.free_bytes,
        memory_pressure: memory_details.pressure,
        swap_in_bytes_per_second: memory_details.swap_in_bytes_per_second,
        swap_out_bytes_per_second: memory_details.swap_out_bytes_per_second,
        process_count: 0,
        processes: Vec::new(),
        processes_by_memory: Vec::new(),
        smart_kill_candidates: Vec::new(),
        system_information: SystemInformation::default(),
        disks,
        networks,
        #[cfg(target_os = "macos")]
        gpu_usage_percent: accelerator.gpu_usage_percent,
        #[cfg(target_os = "macos")]
        temperature_celsius: accelerator.temperature_celsius,
        #[cfg(target_os = "macos")]
        fan_speed_rpm: accelerator.fan_speed_rpm,
    })
}

#[cfg(target_os = "macos")]
pub fn sample_menu_bar_processes() -> Result<(usize, Vec<ProcessRow>), String> {
    let mut system = System::new().map_err(|error| error.to_string())?;
    system.refresh_processes(ProcessesToUpdate::All, true);
    let current_user = system
        .process(Pid::from_u32(std::process::id()))
        .and_then(|process| process.user_id());
    let mut processes = system
        .processes()
        .iter()
        .map(|(pid, process)| ProcessRow {
            pid: pid.to_string(),
            name: process.name().to_string_lossy().into_owned(),
            start_time: process.start_time(),
            owned_by_current_user: current_user.is_some() && process.user_id() == current_user,
            cpu_percent: process.cpu_usage(),
            memory: process.memory(),
        })
        .collect::<Vec<_>>();
    let process_count = processes.len();
    processes.sort_by(|left, right| {
        right
            .memory
            .cmp(&left.memory)
            .then(left.name.cmp(&right.name))
            .then(left.pid.cmp(&right.pid))
    });
    processes.truncate(5);
    Ok((process_count, processes))
}

fn collect_system_information() -> SystemInformation {
    SystemInformation {
        model_identifier: model_identifier(),
        operating_system_version: System::long_os_version()
            .ok()
            .filter(|version| !version.trim().is_empty())
            .or_else(|| System::name().ok().filter(|name| !name.trim().is_empty())),
        uptime_seconds: System::uptime().ok(),
    }
}

fn include_network_interface(name: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        !["lo", "awdl", "llw", "utun", "bridge", "gif", "stf", "p2p"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        true
    }
}

#[cfg(target_os = "macos")]
fn model_identifier() -> Option<String> {
    let name = CString::new("hw.model").ok()?;
    let mut size = 0_usize;
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 || size == 0 || size > 512 {
        return None;
    }

    let mut buffer = vec![0_u8; size];
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if result != 0 || size == 0 || size > buffer.len() {
        return None;
    }
    buffer[size - 1] = 0;

    let value = unsafe { CStr::from_ptr(buffer.as_ptr().cast()) }
        .to_string_lossy()
        .trim()
        .to_owned();
    (!value.is_empty()).then_some(value)
}

#[cfg(not(target_os = "macos"))]
fn model_identifier() -> Option<String> {
    None
}

struct CpuDetails {
    processor_name: Option<String>,
    per_core_cpu_percent: Vec<f32>,
    load_average: Option<[f64; 3]>,
}

fn cpu_details(system: &System) -> CpuDetails {
    let cpus = system.cpus();
    let processor_name = cpus
        .iter()
        .map(|cpu| cpu.brand().trim())
        .find(|brand| !brand.is_empty())
        .map(str::to_owned);
    let per_core_cpu_percent = cpus
        .iter()
        .map(|cpu| {
            let usage = cpu.usage();
            if usage.is_finite() {
                usage.clamp(0.0, 100.0)
            } else {
                0.0
            }
        })
        .collect();
    let load_average = System::load_average().ok().and_then(|average| {
        let values = [average.one, average.five, average.fifteen];
        values
            .iter()
            .all(|value| value.is_finite())
            .then_some(values)
    });
    CpuDetails {
        processor_name,
        per_core_cpu_percent,
        load_average,
    }
}

pub fn terminate(row: &ProcessRow) -> Result<String, String> {
    let pid_number = row.pid.parse::<u32>().map_err(|_| "Invalid process ID.")?;
    if pid_number <= 1 || pid_number == std::process::id() {
        return Err("System and OSXUtility processes cannot be stopped here.".into());
    }
    let pid = Pid::from_u32(pid_number);
    let system = System::new_all().map_err(|error| error.to_string())?;
    let own = system
        .process(Pid::from_u32(std::process::id()))
        .ok_or("Could not check the current user.")?;
    let target = system
        .process(pid)
        .ok_or("Process has already exited; refresh the list.")?;
    if target.start_time() != row.start_time || target.name().to_string_lossy() != row.name {
        return Err("Process identity changed; refresh the list before retrying.".into());
    }
    if own.user_id().is_none() || own.user_id() != target.user_id() {
        return Err("Only processes owned by the current user can be stopped here.".into());
    }
    #[cfg(unix)]
    {
        match target.kill_with(sysinfo::Signal::Term) {
            Some(true) => Ok(format!(
                "Sent termination signal to {} (PID {}).",
                row.name, row.pid
            )),
            Some(false) => Err("The process rejected the termination signal.".into()),
            None => Err("Termination signal is unavailable on this platform.".into()),
        }
    }
    #[cfg(windows)]
    {
        if target.kill() {
            Ok(format!("Stopped {} (PID {}).", row.name, row.pid))
        } else {
            Err("Could not stop the process.".into())
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err("Process termination is unavailable on this platform.".into())
    }
}

pub fn purge_memory() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/osascript")
            .args([
                "-e",
                "do shell script \"/usr/sbin/purge\" with administrator privileges",
            ])
            .output()
            .map_err(|error| format!("Could not request macOS memory purge: {error}"))?;
        if output.status.success() {
            return Ok(());
        }
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(if detail.is_empty() {
            "macOS memory purge was cancelled or failed.".to_owned()
        } else {
            format!("macOS memory purge failed: {detail}")
        });
    }
    #[cfg(not(target_os = "macos"))]
    Err("Memory cache purge is only supported on macOS.".to_owned())
}

pub fn apply_network_rates(current: &mut Snapshot, previous: &Snapshot, elapsed_seconds: f64) {
    if !elapsed_seconds.is_finite() || !(1.0..=15.0).contains(&elapsed_seconds) {
        return;
    }
    for row in &mut current.networks {
        let Some(before) = previous.networks.iter().find(|old| old.name == row.name) else {
            continue;
        };
        row.receive_rate = row
            .received
            .checked_sub(before.received)
            .map(|bytes| bytes as f64 / elapsed_seconds);
        row.transmit_rate = row
            .transmitted
            .checked_sub(before.transmitted)
            .map(|bytes| bytes as f64 / elapsed_seconds);
    }
}

#[cfg(test)]
mod tests {
    use super::{NetworkRow, Snapshot, apply_network_rates};

    fn snapshot(received: u64, transmitted: u64) -> Snapshot {
        Snapshot {
            cpu_percent: 0.0,
            cpu_user_percent: None,
            cpu_system_percent: None,
            thermal_condition: None,
            processor_name: None,
            logical_core_count: 0,
            per_core_cpu_percent: Vec::new(),
            load_average: None,
            used_memory: 0,
            total_memory: 0,
            used_swap: 0,
            battery: None,
            memory_active_bytes: None,
            memory_wired_bytes: None,
            memory_compressed_bytes: None,
            #[cfg(target_os = "windows")]
            memory_nonpaged_pool_bytes: None,
            memory_free_bytes: None,
            memory_pressure: None,
            swap_in_bytes_per_second: None,
            swap_out_bytes_per_second: None,
            process_count: 0,
            processes: Vec::new(),
            processes_by_memory: Vec::new(),
            smart_kill_candidates: Vec::new(),
            system_information: super::SystemInformation::default(),
            disks: Vec::new(),
            networks: vec![NetworkRow {
                name: "eth0".to_owned(),
                received,
                transmitted,
                receive_rate: None,
                transmit_rate: None,
            }],
            #[cfg(target_os = "macos")]
            gpu_usage_percent: None,
            #[cfg(target_os = "macos")]
            temperature_celsius: None,
            #[cfg(target_os = "macos")]
            fan_speed_rpm: None,
        }
    }

    #[test]
    fn calculates_network_rates_and_skips_reset_counters() {
        let previous = snapshot(1000, 3000);
        let mut current = snapshot(3000, 1000);
        apply_network_rates(&mut current, &previous, 2.0);
        assert_eq!(current.networks[0].receive_rate, Some(1000.0));
        assert_eq!(current.networks[0].transmit_rate, None);
        let mut too_soon = snapshot(4000, 4000);
        apply_network_rates(&mut too_soon, &current, 0.5);
        assert_eq!(too_soon.networks[0].receive_rate, None);
        apply_network_rates(&mut too_soon, &current, 60.0);
        assert_eq!(too_soon.networks[0].receive_rate, None);
    }

    #[cfg(unix)]
    #[test]
    fn terminates_only_the_matching_child_process() {
        use super::{ProcessRow, terminate};
        use std::process::Command;
        use sysinfo::{Pid, System};
        let mut child = Command::new("sleep").arg("20").spawn().unwrap();
        let system = System::new_all().unwrap();
        let process = system.process(Pid::from_u32(child.id())).unwrap();
        let row = ProcessRow {
            pid: child.id().to_string(),
            name: process.name().to_string_lossy().into_owned(),
            start_time: process.start_time(),
            owned_by_current_user: true,
            cpu_percent: 0.0,
            memory: 0,
        };
        let mut wrong = row.clone();
        wrong.start_time = wrong.start_time.saturating_sub(1);
        assert!(terminate(&wrong).is_err());
        assert!(terminate(&row).is_ok());
        for _ in 0..20 {
            if child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = child.kill();
        panic!("child did not exit after SIGTERM");
    }
}
