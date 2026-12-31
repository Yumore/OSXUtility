use std::sync::{Mutex, OnceLock};

use super::ThermalCondition;

#[derive(Default)]
pub(super) struct CpuBreakdown {
    pub(super) user_percent: Option<f32>,
    pub(super) system_percent: Option<f32>,
    pub(super) thermal_condition: Option<ThermalCondition>,
}

#[derive(Clone, Copy)]
struct CpuTicks {
    user: u64,
    system: u64,
    idle: u64,
}

static PREVIOUS_TICKS: OnceLock<Mutex<Option<CpuTicks>>> = OnceLock::new();

pub(super) fn sample() -> CpuBreakdown {
    let (user_percent, system_percent) = sample_percentages();
    #[cfg(target_os = "macos")]
    let thermal_condition = Some(read_thermal_condition());
    #[cfg(not(target_os = "macos"))]
    let thermal_condition = None;

    CpuBreakdown {
        user_percent,
        system_percent,
        thermal_condition,
    }
}

fn sample_percentages() -> (Option<f32>, Option<f32>) {
    let Some(current) = read_ticks() else {
        return (None, None);
    };
    let previous_ticks = PREVIOUS_TICKS.get_or_init(|| Mutex::new(None));
    let mut previous = previous_ticks
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(previous) = previous.replace(current) else {
        return (None, None);
    };
    let Some(user_delta) = current.user.checked_sub(previous.user) else {
        return (None, None);
    };
    let Some(system_delta) = current.system.checked_sub(previous.system) else {
        return (None, None);
    };
    let Some(idle_delta) = current.idle.checked_sub(previous.idle) else {
        return (None, None);
    };
    let total_delta = user_delta
        .saturating_add(system_delta)
        .saturating_add(idle_delta);
    if total_delta == 0 {
        return (None, None);
    }
    let total_delta = total_delta as f64;
    (
        Some((user_delta as f64 / total_delta * 100.0) as f32),
        Some((system_delta as f64 / total_delta * 100.0) as f32),
    )
}

#[cfg(target_os = "macos")]
fn read_ticks() -> Option<CpuTicks> {
    use std::mem::MaybeUninit;

    use mach2::{
        mach_init::mach_host_self, mach_port::mach_port_deallocate, traps::mach_task_self,
    };

    struct HostPort(libc::mach_port_t);

    impl Drop for HostPort {
        fn drop(&mut self) {
            unsafe {
                let _ = mach_port_deallocate(mach_task_self(), self.0);
            }
        }
    }

    let host = unsafe { mach_host_self() };
    let _host_port = HostPort(host);
    let mut info = MaybeUninit::<libc::host_cpu_load_info_data_t>::zeroed();
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    let result = unsafe {
        libc::host_statistics(
            host,
            libc::HOST_CPU_LOAD_INFO,
            info.as_mut_ptr().cast(),
            &mut count,
        )
    };
    if result != libc::KERN_SUCCESS || count != libc::HOST_CPU_LOAD_INFO_COUNT {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let ticks = info.cpu_ticks;
    let user = u64::from(ticks[libc::CPU_STATE_USER as usize]);
    let nice = u64::from(ticks[libc::CPU_STATE_NICE as usize]);
    let system = u64::from(ticks[libc::CPU_STATE_SYSTEM as usize]);
    let idle = u64::from(ticks[libc::CPU_STATE_IDLE as usize]);
    Some(CpuTicks {
        user: user.saturating_add(nice),
        system,
        idle,
    })
}

#[cfg(target_os = "linux")]
fn read_ticks() -> Option<CpuTicks> {
    let proc_stat = std::fs::read_to_string("/proc/stat").ok()?;
    let aggregate = proc_stat
        .lines()
        .find_map(|line| line.strip_prefix("cpu "))?;
    let values = aggregate
        .split_ascii_whitespace()
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    if values.len() < 4 {
        return None;
    }
    let field = |index: usize| values.get(index).copied().unwrap_or_default();
    let user = field(0).saturating_add(field(1));
    let system = field(2).saturating_add(field(5)).saturating_add(field(6));
    let idle = field(3).saturating_add(field(4)).saturating_add(field(7));
    Some(CpuTicks { user, system, idle })
}

#[cfg(target_os = "windows")]
fn read_ticks() -> Option<CpuTicks> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    fn filetime_ticks(value: FILETIME) -> u64 {
        (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
    }

    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if !unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.as_bool() {
        return None;
    }
    let idle = filetime_ticks(idle);
    let kernel = filetime_ticks(kernel);
    Some(CpuTicks {
        user: filetime_ticks(user),
        system: kernel.saturating_sub(idle),
        idle,
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn read_ticks() -> Option<CpuTicks> {
    None
}

#[cfg(target_os = "macos")]
fn read_thermal_condition() -> ThermalCondition {
    use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

    match NSProcessInfo::processInfo().thermalState().0 {
        value if value == NSProcessInfoThermalState::Nominal.0 => ThermalCondition::Nominal,
        value if value == NSProcessInfoThermalState::Fair.0 => ThermalCondition::Fair,
        value if value == NSProcessInfoThermalState::Serious.0 => ThermalCondition::Serious,
        value if value == NSProcessInfoThermalState::Critical.0 => ThermalCondition::Critical,
        _ => ThermalCondition::Nominal,
    }
}
