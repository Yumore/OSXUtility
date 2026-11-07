#[cfg(windows)]
use crate::windows_performance_counters::WindowsPerformanceCounters;
use app_core::kudu_performance_monitor::{
    unix_millis, KuduPerformanceDiskHealth, KuduPerformanceMonitorProvider, KuduPerformanceProcess,
    KuduPerformanceQuickStats, KuduPerformanceSystemInfo, KuduPerformanceTemperatures,
};
use app_core::windows_version::{WindowsVersionProvider, WindowsVersionStatus};
use app_core::{
    high_resource_process::ProcessSnapshot, process_management::ProcessManagementProvider,
};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Instant, SystemTime};

#[derive(Clone, Copy, Debug)]
struct CpuCounters {
    idle: u64,
    total: u64,
}

#[derive(Default)]
pub struct WindowsKuduPerformanceMonitor {
    previous_cpu: Mutex<Option<CpuCounters>>,
    previous_processes: Mutex<Option<(Instant, HashMap<u32, ProcessSnapshot>)>>,
    #[cfg(windows)]
    performance_counters: Mutex<Option<WindowsPerformanceCounters>>,
}

impl KuduPerformanceMonitorProvider for WindowsKuduPerformanceMonitor {
    fn system_info(&self) -> Result<KuduPerformanceSystemInfo, String> {
        #[cfg(windows)]
        {
            let mut system = windows::Win32::System::SystemInformation::SYSTEM_INFO::default();
            unsafe { windows::Win32::System::SystemInformation::GetNativeSystemInfo(&mut system) };
            let logical_threads = system.dwNumberOfProcessors;
            let physical_cores =
                physical_core_count_or_logical(physical_core_count(), logical_threads);
            let memory = memory_status()?;
            let os_version = match crate::WindowsVersion.collect() {
                WindowsVersionStatus::Available(version) => format!(
                    "{} {} (build {})",
                    version.version_label,
                    version
                        .display_version
                        .or(version.release_id)
                        .unwrap_or_default(),
                    version.build_number
                ),
                WindowsVersionStatus::Unavailable { reason } => {
                    return Err(format!("无法读取 Windows 版本：{reason}"));
                }
            };
            Ok(KuduPerformanceSystemInfo {
                cpu_model: read_cpu_model().unwrap_or_else(|_| "未知处理器".to_owned()),
                physical_cores,
                logical_threads,
                total_memory_bytes: memory.total,
                os_version,
                hostname: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "未知主机".to_owned()),
            })
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 性能监控目前仅支持 Windows。".to_owned())
        }
    }

    fn quick_stats(&self) -> Result<KuduPerformanceQuickStats, String> {
        #[cfg(windows)]
        {
            let counters = cpu_counters()?;
            let cpu_percent = {
                let mut previous = self
                    .previous_cpu
                    .lock()
                    .map_err(|_| "CPU 采样状态锁不可用。")?;
                let value = previous
                    .as_ref()
                    .and_then(|old| calculate_cpu_percent(*old, counters))
                    .unwrap_or(0.0);
                *previous = Some(counters);
                value
            };
            let memory = memory_status()?;
            let used = memory.total.saturating_sub(memory.available);
            let telemetry = self
                .performance_counters
                .lock()
                .map_err(|_| "Windows 性能计数器状态锁不可用。")
                .map(|mut counters| {
                    if counters.is_none() {
                        *counters = WindowsPerformanceCounters::new().ok();
                    }
                    counters.as_mut().map(WindowsPerformanceCounters::sample)
                })?
                .unwrap_or_default();
            Ok(KuduPerformanceQuickStats {
                sampled_at_unix_ms: unix_millis(SystemTime::now()),
                cpu_percent,
                per_core_cpu_percent: telemetry.per_core_cpu_percent,
                memory_used_bytes: used,
                memory_total_bytes: memory.total,
                memory_percent: if memory.total == 0 {
                    0.0
                } else {
                    used as f64 / memory.total as f64 * 100.0
                },
                disk_read_bytes_per_sec: telemetry.disk_read_bytes_per_sec,
                disk_write_bytes_per_sec: telemetry.disk_write_bytes_per_sec,
                network_rx_bytes_per_sec: telemetry.network_rx_bytes_per_sec,
                network_tx_bytes_per_sec: telemetry.network_tx_bytes_per_sec,
            })
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 性能监控目前仅支持 Windows。".to_owned())
        }
    }

    fn processes(&self) -> Result<Vec<KuduPerformanceProcess>, String> {
        #[cfg(windows)]
        {
            let provider = crate::WindowsProcessProvider;
            let current = ProcessManagementProvider::snapshot(&provider)
                .map_err(|error| format!("读取进程列表失败：{error}"))?;
            let logical_threads = ProcessManagementProvider::logical_processor_count(&provider)
                .map_err(|error| format!("读取逻辑处理器数量失败：{error}"))?
                .max(1);
            let now = Instant::now();
            let mut previous = self
                .previous_processes
                .lock()
                .map_err(|_| "进程采样状态锁不可用。")?;
            let elapsed_seconds = previous
                .as_ref()
                .map(|(sampled_at, _)| now.duration_since(*sampled_at).as_secs_f64())
                .unwrap_or_default();
            let previous_by_id = previous
                .as_ref()
                .filter(|_| elapsed_seconds <= 30.0)
                .map(|(_, processes)| processes)
                .cloned()
                .unwrap_or_default();
            let mut rows = current
                .iter()
                .map(|process| {
                    let cpu_percent = previous_by_id
                        .get(&process.process_id)
                        .filter(|old| {
                            old.start_time_ticks.is_some()
                                && old.start_time_ticks == process.start_time_ticks
                        })
                        .and_then(|old| Some((old.cpu_time_ticks?, process.cpu_time_ticks?)))
                        .map(|(old, new)| {
                            process_cpu_percent(old, new, elapsed_seconds, logical_threads)
                        })
                        .unwrap_or(0.0);
                    KuduPerformanceProcess {
                        process_id: process.process_id,
                        name: process.name.clone(),
                        parent_process_id: process.parent_process_id,
                        cpu_percent,
                        private_bytes: process.private_bytes.unwrap_or_default(),
                        process_snapshot: process.clone(),
                        user: process_user_name(process.process_id).unwrap_or_default(),
                    }
                })
                .collect::<Vec<_>>();
            *previous = Some((
                now,
                current
                    .into_iter()
                    .map(|item| (item.process_id, item))
                    .collect(),
            ));
            rows.sort_by(|left, right| {
                right
                    .cpu_percent
                    .total_cmp(&left.cpu_percent)
                    .then(right.private_bytes.cmp(&left.private_bytes))
                    .then(left.process_id.cmp(&right.process_id))
            });
            Ok(rows)
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 性能监控目前仅支持 Windows。".to_owned())
        }
    }

    fn temperatures(&self) -> Result<KuduPerformanceTemperatures, String> {
        #[cfg(windows)]
        {
            crate::windows_kudu_performance_sensors::collect_temperatures()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 温度传感器目前仅支持 Windows。".to_owned())
        }
    }

    fn disk_health(&self) -> Result<Vec<KuduPerformanceDiskHealth>, String> {
        #[cfg(windows)]
        {
            crate::windows_kudu_performance_sensors::collect_disk_health()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 磁盘健康信息目前仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn process_user_name(process_id: u32) -> Option<String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{
        GetTokenInformation, LookupAccountSidW, TokenUser, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()? };
    let _process = NativeProcessHandle(process);
    let mut token = HANDLE::default();
    if !unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) }.as_bool()
        || token.is_invalid()
    {
        return None;
    }
    let _token = NativeProcessHandle(token);
    let mut required_bytes = 0u32;
    unsafe {
        GetTokenInformation(token, TokenUser, None, 0, &mut required_bytes);
    }
    if !(std::mem::size_of::<TOKEN_USER>() as u32..=64 * 1024).contains(&required_bytes) {
        return None;
    }
    let mut buffer = vec![0u64; (required_bytes as usize).div_ceil(std::mem::size_of::<u64>())];
    if !unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            required_bytes,
            &mut required_bytes,
        )
    }
    .as_bool()
    {
        return None;
    }
    let token_user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut account_length = 0u32;
    let mut domain_length = 0u32;
    let mut account_type = SID_NAME_USE::default();
    unsafe {
        LookupAccountSidW(
            windows::core::PCWSTR::null(),
            token_user.User.Sid,
            windows::core::PWSTR::null(),
            &mut account_length,
            windows::core::PWSTR::null(),
            &mut domain_length,
            &mut account_type,
        );
    }
    if account_length == 0 || account_length > 32_768 || domain_length > 32_768 {
        return None;
    }
    let mut account = vec![0u16; account_length as usize];
    let mut domain = vec![0u16; domain_length as usize];
    if !unsafe {
        LookupAccountSidW(
            windows::core::PCWSTR::null(),
            token_user.User.Sid,
            windows::core::PWSTR::from_raw(account.as_mut_ptr()),
            &mut account_length,
            windows::core::PWSTR::from_raw(domain.as_mut_ptr()),
            &mut domain_length,
            &mut account_type,
        )
    }
    .as_bool()
    {
        return None;
    }
    let account_end = account
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(account_length as usize);
    let domain_end = domain
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(domain_length as usize);
    let account = String::from_utf16_lossy(&account[..account_end]);
    let domain = String::from_utf16_lossy(&domain[..domain_end]);
    Some(if domain.is_empty() {
        account
    } else {
        format!("{domain}\\{account}")
    })
}

#[cfg(windows)]
struct NativeProcessHandle(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for NativeProcessHandle {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

fn process_cpu_percent(
    previous_ticks: u64,
    current_ticks: u64,
    elapsed_seconds: f64,
    logical_threads: u32,
) -> f64 {
    if elapsed_seconds <= 0.0 || current_ticks < previous_ticks {
        return 0.0;
    }
    ((current_ticks - previous_ticks) as f64
        / 10_000_000.0
        / elapsed_seconds
        / f64::from(logical_threads.max(1))
        * 100.0)
        .clamp(0.0, 100.0)
}

#[derive(Clone, Copy, Debug)]
struct MemoryStatus {
    total: u64,
    available: u64,
}

#[cfg(windows)]
fn memory_status() -> Result<MemoryStatus, String> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if !unsafe { GlobalMemoryStatusEx(&mut status) }.as_bool() {
        return Err(format!(
            "读取内存状态失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(MemoryStatus {
        total: status.ullTotalPhys,
        available: status.ullAvailPhys,
    })
}

#[cfg(windows)]
fn cpu_counters() -> Result<CpuCounters, String> {
    use windows::Win32::System::Threading::GetSystemTimes;
    let mut idle = windows::Win32::Foundation::FILETIME::default();
    let mut kernel = windows::Win32::Foundation::FILETIME::default();
    let mut user = windows::Win32::Foundation::FILETIME::default();
    if !unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.as_bool() {
        return Err(format!(
            "读取 CPU 时间失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let ticks = |value: windows::Win32::Foundation::FILETIME| {
        (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
    };
    Ok(CpuCounters {
        idle: ticks(idle),
        total: ticks(kernel).saturating_add(ticks(user)),
    })
}

fn calculate_cpu_percent(previous: CpuCounters, current: CpuCounters) -> Option<f64> {
    let total = current.total.checked_sub(previous.total)?;
    let idle = current.idle.checked_sub(previous.idle)?;
    if total == 0 {
        return None;
    }
    Some((1.0 - idle.min(total) as f64 / total as f64).clamp(0.0, 1.0) * 100.0)
}

fn physical_core_count_or_logical(reported: Option<u32>, logical_threads: u32) -> u32 {
    reported.unwrap_or(logical_threads).max(1)
}

#[cfg(windows)]
fn physical_core_count() -> Option<u32> {
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION,
    };
    let mut byte_count = 0u32;
    unsafe { GetLogicalProcessorInformation(None, &mut byte_count) };
    if byte_count == 0 {
        return None;
    }
    let words = (byte_count as usize).div_ceil(std::mem::size_of::<u64>());
    let mut buffer = vec![0u64; words];
    let mut written = byte_count;
    let success = unsafe {
        GetLogicalProcessorInformation(
            Some(
                buffer
                    .as_mut_ptr()
                    .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>(),
            ),
            &mut written,
        )
    };
    if !success.as_bool()
        || written as usize % std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>() != 0
    {
        return None;
    }
    let count = written as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
    let records = unsafe {
        std::slice::from_raw_parts(
            buffer
                .as_ptr()
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>(),
            count,
        )
    };
    let cores = records
        .iter()
        .filter(|record| record.Relationship == RelationProcessorCore)
        .count();
    u32::try_from(cores).ok().filter(|count| *count > 0)
}

#[cfg(windows)]
fn read_cpu_model() -> Result<String, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"
        .encode_utf16()
        .chain([0])
        .collect();
    let value: Vec<u16> = "ProcessorNameString".encode_utf16().chain([0]).collect();
    let mut byte_count = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key.as_ptr()),
            PCWSTR::from_raw(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 || !(2..=16 * 1024).contains(&byte_count) || byte_count % 2 != 0 {
        return Err(format!("读取处理器型号失败，错误码 {}。", status.0));
    }
    let mut data = vec![0u16; byte_count as usize / 2];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(key.as_ptr()),
            PCWSTR::from_raw(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(format!("读取处理器型号失败，错误码 {}。", status.0));
    }
    let end = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    let model = String::from_utf16_lossy(&data[..end]).trim().to_owned();
    if model.is_empty() {
        Err("处理器型号为空。".to_owned())
    } else {
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        calculate_cpu_percent, physical_core_count_or_logical, process_cpu_percent, CpuCounters,
    };

    #[test]
    fn physical_core_count_falls_back_to_logical_threads_and_never_returns_zero() {
        assert_eq!(physical_core_count_or_logical(Some(4), 8), 4);
        assert_eq!(physical_core_count_or_logical(None, 8), 8);
        assert_eq!(physical_core_count_or_logical(None, 0), 1);
    }

    #[test]
    fn process_cpu_usage_is_normalized_and_handles_invalid_deltas() {
        assert_eq!(process_cpu_percent(0, 10_000_000, 1.0, 2), 50.0);
        assert_eq!(process_cpu_percent(10, 9, 1.0, 1), 0.0);
        assert_eq!(process_cpu_percent(0, 10_000_000, 0.0, 1), 0.0);
    }

    #[test]
    fn cpu_sampling_handles_idle_busy_zero_and_reset_counters() {
        let old = CpuCounters {
            idle: 100,
            total: 200,
        };
        assert_eq!(
            calculate_cpu_percent(
                old,
                CpuCounters {
                    idle: 150,
                    total: 300
                }
            ),
            Some(50.0)
        );
        assert_eq!(
            calculate_cpu_percent(
                old,
                CpuCounters {
                    idle: 120,
                    total: 300
                }
            ),
            Some(80.0)
        );
        assert_eq!(
            calculate_cpu_percent(
                old,
                CpuCounters {
                    idle: 260,
                    total: 300
                }
            ),
            Some(0.0)
        );
        assert_eq!(
            calculate_cpu_percent(
                old,
                CpuCounters {
                    idle: 90,
                    total: 150
                }
            ),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn resolves_current_process_owner_for_application_grouping() {
        let owner = super::process_user_name(std::process::id())
            .expect("current process token should expose its account name");
        assert!(!owner.trim().is_empty());
        assert!(!owner.contains('\0'));
    }
}
