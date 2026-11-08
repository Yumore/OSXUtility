use app_core::kudu_threat_monitor::ThreatSnapshot;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TelemetrySnapshot {
    cpu: f64,
    memory_percent: f64,
    memory_used_bytes: u64,
    memory_total_bytes: u64,
    disk_read_bps: f64,
    disk_write_bps: f64,
    network_rx_bps: f64,
    network_tx_bps: f64,
    uptime: u64,
    disks: Vec<TelemetryDisk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disk_health: Option<Vec<TelemetryDiskHealth>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_processes: Option<Vec<TelemetryProcess>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    threat_snapshot: Option<ThreatSnapshot>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TelemetryDisk {
    fs: String,
    size: u64,
    used: u64,
    available: u64,
    mount: String,
}

fn map_disk_space(drive_caption: String, total: u64, total_free: u64) -> Option<TelemetryDisk> {
    if total == 0 {
        return None;
    }
    Some(TelemetryDisk {
        fs: drive_caption.clone(),
        size: total,
        used: total.saturating_sub(total_free),
        available: total_free,
        mount: drive_caption,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TelemetryDiskHealth {
    device: String,
    health_status: String,
    temperature: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TelemetryProcess {
    name: String,
    cpu_percent: f64,
    mem_percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TelemetryPreferences {
    pub(crate) interval_seconds: u64,
    pub(crate) share_disk_health: bool,
    pub(crate) share_process_list: bool,
    pub(crate) share_threat_monitor: bool,
    pub(crate) disabled_capabilities: Vec<&'static str>,
}

impl TelemetryPreferences {
    pub(crate) fn from_resolved_settings(settings: &Value) -> Self {
        let cloud = settings.get("cloud").and_then(Value::as_object);
        let bool_setting = |key: &str, default: bool| {
            cloud
                .and_then(|cloud| cloud.get(key))
                .and_then(Value::as_bool)
                .unwrap_or(default)
        };
        let share_disk_health = bool_setting("shareDiskHealth", true);
        let share_process_list = bool_setting("shareProcessList", true);
        let share_threat_monitor = bool_setting("shareThreatMonitor", true);

        let mut disabled_capabilities = Vec::new();
        for (key, capability, default) in [
            ("allowRemotePower", "remote-power", false),
            ("allowRemoteCleanup", "remote-cleanup", false),
            ("allowRemoteInstalls", "remote-installs", false),
            ("allowRemoteConfig", "remote-config", false),
            ("shareThreatMonitor", "threat-monitor", true),
            ("shareDiskHealth", "disk-health", true),
            ("shareProcessList", "process-list", true),
        ] {
            if !bool_setting(key, default) {
                disabled_capabilities.push(capability);
            }
        }

        let interval_seconds = cloud
            .and_then(|cloud| cloud.get("telemetryIntervalSec"))
            .and_then(Value::as_u64)
            .filter(|seconds| (10..=3600).contains(seconds))
            .unwrap_or(60);

        Self {
            interval_seconds,
            share_disk_health,
            share_process_list,
            share_threat_monitor,
            disabled_capabilities,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TelemetryBasicSample {
    pub(crate) cpu_percent: f64,
    pub(crate) memory_used_bytes: u64,
    pub(crate) memory_total_bytes: u64,
    pub(crate) disk_reads_per_second: f64,
    pub(crate) disk_writes_per_second: f64,
    pub(crate) network_rx_bytes_per_second: f64,
    pub(crate) network_tx_bytes_per_second: f64,
    pub(crate) uptime_seconds: u64,
    pub(crate) disks: Vec<TelemetryDisk>,
}

#[derive(Default)]
pub(crate) struct TelemetrySchedule {
    has_sent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TelemetrySuccessSummary {
    pub(crate) cpu_percent: f64,
    pub(crate) memory_percent: f64,
}

impl TelemetrySchedule {
    pub(crate) fn delay_before_send(
        &mut self,
        interval_seconds: u64,
    ) -> Option<std::time::Duration> {
        if self.has_sent {
            Some(std::time::Duration::from_secs(interval_seconds))
        } else {
            self.has_sent = true;
            None
        }
    }
}

pub(crate) trait KuduTelemetryProvider: Send {
    fn collect_basic(&mut self) -> Result<TelemetryBasicSample, String>;

    fn collect_disk_health(&mut self) -> Result<Vec<TelemetryDiskHealth>, String>;

    fn collect_top_processes(
        &mut self,
        memory_total_bytes: u64,
    ) -> Result<Vec<TelemetryProcess>, String>;
}

pub(crate) fn assemble_and_send_telemetry<Provider, Send, Clear>(
    provider: &mut Provider,
    preferences: &TelemetryPreferences,
    tick: u64,
    threat_snapshot: Option<ThreatSnapshot>,
    mut send: Send,
    mut clear_sent_threats: Clear,
) -> Result<TelemetrySuccessSummary, String>
where
    Provider: KuduTelemetryProvider,
    Send: FnMut(Value) -> Result<bool, String>,
    Clear: FnMut(&ThreatSnapshot),
{
    let basic = provider.collect_basic()?;
    if basic.memory_total_bytes == 0 || !basic.cpu_percent.is_finite() {
        return Err("Kudu Cloud 遥测基础采样不完整。".to_owned());
    }

    let memory_percent = (basic.memory_used_bytes as f64 / basic.memory_total_bytes as f64 * 100.0)
        .clamp(0.0, 100.0);
    let cpu_percent = basic.cpu_percent.clamp(0.0, 100.0);
    let disk_health = if preferences.share_disk_health && tick % 30 == 0 {
        provider.collect_disk_health().ok()
    } else {
        None
    };
    let top_processes = if preferences.share_process_list && tick % 10 == 0 {
        provider
            .collect_top_processes(basic.memory_total_bytes)
            .ok()
    } else {
        None
    };
    let threat_snapshot = preferences
        .share_threat_monitor
        .then_some(threat_snapshot)
        .flatten()
        .filter(has_threats);
    let sent_threat_snapshot = threat_snapshot.clone();
    let snapshot = TelemetrySnapshot {
        cpu: cpu_percent,
        memory_percent,
        memory_used_bytes: basic.memory_used_bytes,
        memory_total_bytes: basic.memory_total_bytes,
        // Preserve the legacy JSON field names: systeminformation disksIO() reports IOPS here.
        disk_read_bps: basic.disk_reads_per_second,
        disk_write_bps: basic.disk_writes_per_second,
        network_rx_bps: basic.network_rx_bytes_per_second,
        network_tx_bps: basic.network_tx_bytes_per_second,
        uptime: basic.uptime_seconds,
        disks: basic.disks,
        disk_health,
        top_processes,
        threat_snapshot,
    };
    let mut payload = serde_json::json!({
        "timestamp": unix_milliseconds(),
        "snapshot": snapshot,
    });
    if !preferences.disabled_capabilities.is_empty() {
        payload["disabledCapabilities"] = serde_json::json!(preferences.disabled_capabilities);
    }
    let threat_was_sent = send(payload)?;
    if threat_was_sent {
        if let Some(threat_snapshot) = sent_threat_snapshot.as_ref() {
            clear_sent_threats(threat_snapshot);
        }
    }
    Ok(TelemetrySuccessSummary {
        cpu_percent,
        memory_percent,
    })
}

pub(crate) fn apply_latest_capability_preferences(
    payload: &mut Value,
    preferences: &TelemetryPreferences,
) -> bool {
    let threat_was_included = {
        let Some(snapshot) = payload.get_mut("snapshot").and_then(Value::as_object_mut) else {
            return false;
        };
        if !preferences.share_disk_health {
            snapshot.remove("diskHealth");
        }
        if !preferences.share_process_list {
            snapshot.remove("topProcesses");
        }
        if !preferences.share_threat_monitor {
            snapshot.remove("threatSnapshot");
        }
        snapshot.contains_key("threatSnapshot")
    };
    let Some(payload_object) = payload.as_object_mut() else {
        return false;
    };
    if preferences.disabled_capabilities.is_empty() {
        payload_object.remove("disabledCapabilities");
    } else {
        payload_object.insert(
            "disabledCapabilities".to_owned(),
            serde_json::json!(preferences.disabled_capabilities),
        );
    }
    threat_was_included
}

fn has_threats(snapshot: &ThreatSnapshot) -> bool {
    !snapshot.flagged_connections.is_empty() || !snapshot.flagged_dns.is_empty()
}

fn unix_milliseconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

#[cfg(windows)]
pub(crate) struct WindowsKuduTelemetryProvider {
    counters: Option<super::windows_performance_counters::WindowsPerformanceCounters>,
}

#[cfg(windows)]
impl WindowsKuduTelemetryProvider {
    pub(crate) fn new() -> Self {
        Self {
            counters: super::windows_performance_counters::WindowsPerformanceCounters::new().ok(),
        }
    }
}

#[cfg(windows)]
impl KuduTelemetryProvider for WindowsKuduTelemetryProvider {
    fn collect_basic(&mut self) -> Result<TelemetryBasicSample, String> {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

        let mut memory = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if !unsafe { GlobalMemoryStatusEx(&mut memory) }.as_bool() {
            return Err(format!(
                "读取系统内存失败：{}",
                windows::core::Error::from_win32()
            ));
        }

        let performance = if let Some(counters) = self.counters.as_mut() {
            let _ = counters.sample();
            std::thread::sleep(std::time::Duration::from_secs(1));
            counters.sample()
        } else {
            super::windows_performance_counters::WindowsPerformanceSample::default()
        };
        let cpu_percent = if performance.per_core_cpu_percent.is_empty() {
            collect_cpu_percent()?
        } else {
            performance.per_core_cpu_percent.iter().sum::<f64>()
                / performance.per_core_cpu_percent.len() as f64
        };
        let uptime_seconds =
            unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
        Ok(TelemetryBasicSample {
            cpu_percent,
            memory_used_bytes: memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys),
            memory_total_bytes: memory.ullTotalPhys,
            // systeminformation 5.33.15 returns null from disksIO() on Windows;
            // Cloud telemetry's legacy `?? 0` therefore reports zero here.
            disk_reads_per_second: 0.0,
            disk_writes_per_second: 0.0,
            network_rx_bytes_per_second: to_f64(performance.network_rx_bytes_per_sec),
            network_tx_bytes_per_second: to_f64(performance.network_tx_bytes_per_sec),
            uptime_seconds,
            disks: collect_disks()?,
        })
    }

    fn collect_disk_health(&mut self) -> Result<Vec<TelemetryDiskHealth>, String> {
        collect_disk_health()
    }

    fn collect_top_processes(
        &mut self,
        memory_total_bytes: u64,
    ) -> Result<Vec<TelemetryProcess>, String> {
        use app_core::high_resource_process::HighResourceProcessProvider;
        use std::collections::HashMap;

        let first_sampled_at = std::time::Instant::now();
        let first = super::WindowsProcessProvider
            .snapshot()
            .map_err(|error| error.to_string())?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        let elapsed_ticks =
            (first_sampled_at.elapsed().as_nanos() / 100).min(u64::MAX as u128) as u64;
        let second = super::WindowsProcessProvider
            .snapshot()
            .map_err(|error| error.to_string())?;
        let first_by_pid = first
            .into_iter()
            .map(|process| (process.process_id, process))
            .collect::<HashMap<_, _>>();
        let logical_processors = logical_processor_count().max(1) as f64;
        let mut processes = second
            .into_iter()
            .map(|process| {
                let previous = first_by_pid.get(&process.process_id);
                let same_process = process.start_time_ticks.is_some()
                    && previous.is_some_and(|previous| {
                        previous.start_time_ticks == process.start_time_ticks
                    });
                let cpu_ticks = previous
                    .and_then(|previous| process.cpu_time_ticks.zip(previous.cpu_time_ticks))
                    .map(|(current, previous)| current.saturating_sub(previous));
                let cpu_percent = if same_process {
                    match cpu_ticks {
                        Some(cpu) if elapsed_ticks > 0 => {
                            cpu as f64 / elapsed_ticks as f64 * 100.0 / logical_processors
                        }
                        _ => 0.0,
                    }
                } else {
                    0.0
                };
                let working_set_bytes = process.working_set_bytes.unwrap_or_default();
                let mem_percent = working_set_bytes as f64 / memory_total_bytes as f64 * 100.0;
                let cpu_percent = cpu_percent.clamp(0.0, 100.0);
                (
                    cpu_percent + working_set_bytes as f64,
                    TelemetryProcess {
                        name: process.name,
                        cpu_percent: round_two(cpu_percent),
                        mem_percent: round_two(mem_percent.clamp(0.0, 100.0)),
                    },
                )
            })
            .collect::<Vec<_>>();
        processes.sort_by(|left, right| {
            right
                .0
                .total_cmp(&left.0)
                .then_with(|| left.1.name.to_lowercase().cmp(&right.1.name.to_lowercase()))
        });
        Ok(processes
            .into_iter()
            .take(20)
            .map(|(_, process)| process)
            .collect())
    }
}

#[cfg(windows)]
fn collect_cpu_percent() -> Result<f64, String> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetSystemTimes;

    fn ticks(value: FILETIME) -> u64 {
        (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
    }
    fn sample() -> Result<(u64, u64), String> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if !unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.as_bool()
        {
            return Err(format!(
                "读取 CPU 时间失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        Ok((ticks(idle), ticks(kernel).saturating_add(ticks(user))))
    }
    let before = sample()?;
    std::thread::sleep(std::time::Duration::from_millis(500));
    let after = sample()?;
    let total = after.1.saturating_sub(before.1);
    let idle = after.0.saturating_sub(before.0);
    if total == 0 {
        return Err("CPU 时间差为零，无法计算遥测占用率。".to_owned());
    }
    Ok((1.0 - idle.min(total) as f64 / total as f64).clamp(0.0, 1.0) * 100.0)
}

#[cfg(windows)]
fn logical_processor_count() -> u32 {
    let mut information = windows::Win32::System::SystemInformation::SYSTEM_INFO::default();
    unsafe { windows::Win32::System::SystemInformation::GetSystemInfo(&mut information) };
    information.dwNumberOfProcessors.max(1)
}

#[cfg(windows)]
fn collect_disks() -> Result<Vec<TelemetryDisk>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};

    let drives = unsafe { GetLogicalDrives() };
    if drives == 0 {
        return Err(format!(
            "枚举遥测卷失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let mut disks = Vec::new();
    for index in 0..26 {
        if drives & (1 << index) == 0 {
            continue;
        }
        let root = format!("{}:\\", char::from(b'A' + index as u8));
        let wide_root = root.encode_utf16().chain([0]).collect::<Vec<_>>();
        let root_ptr = PCWSTR::from_raw(wide_root.as_ptr());
        let mut total = 0u64;
        let mut total_free = 0u64;
        if !unsafe { GetDiskFreeSpaceExW(root_ptr, None, Some(&mut total), Some(&mut total_free)) }
            .as_bool()
        {
            continue;
        }
        let drive_caption = root.trim_end_matches('\\').to_owned();
        if let Some(disk) = map_disk_space(drive_caption, total, total_free) {
            disks.push(disk);
        }
    }
    Ok(disks)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DiskLayoutRecord {
    name: Option<String>,
    serial_number: Option<String>,
    size_bytes: Option<u64>,
    status: Option<String>,
}

#[cfg(test)]
fn map_disk_layout_records(records: Vec<DiskLayoutRecord>) -> Vec<TelemetryDiskHealth> {
    map_disk_layout_records_with_smart(records, &std::collections::HashMap::new())
}

fn map_disk_layout_records_with_smart(
    records: Vec<DiskLayoutRecord>,
    smart_health: &std::collections::HashMap<String, super::kudu_smartctl::SmartctlDiskHealth>,
) -> Vec<TelemetryDiskHealth> {
    let mut smart_match_used = std::collections::HashSet::new();
    records
        .into_iter()
        .filter(|record| record.size_bytes.is_some_and(|size| size > 0))
        .map(|record| {
            let serial = record
                .serial_number
                .as_deref()
                .and_then(super::kudu_smartctl::normalize_serial_number);
            let smart = serial
                .filter(|serial| smart_match_used.insert(serial.clone()))
                .and_then(|serial| smart_health.get(&serial));
            TelemetryDiskHealth {
                device: record
                    .name
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| "Unknown".to_owned()),
                health_status: smart
                    .and_then(|health| health.health_status.clone())
                    .unwrap_or_else(|| legacy_smart_status(record.status.as_deref())),
                temperature: smart.and_then(|health| health.temperature_c),
            }
        })
        .collect()
}

fn legacy_smart_status(status: Option<&str>) -> String {
    match status.unwrap_or_default().to_ascii_lowercase().as_str() {
        "ok" => "Ok",
        "degraded" => "Degraded",
        "pred fail" => "Predicted Failure",
        _ => "Unknown",
    }
    .to_owned()
}

#[cfg(windows)]
fn collect_disk_health() -> Result<Vec<TelemetryDiskHealth>, String> {
    let records = query_disk_layout_wmi()?;
    let serial_numbers = records
        .iter()
        .map(|record| record.serial_number.clone())
        .collect::<Vec<_>>();
    let smart_health = super::kudu_smartctl::collect_smartctl_health(&serial_numbers);
    Ok(map_disk_layout_records_with_smart(records, &smart_health))
}

#[cfg(windows)]
fn query_disk_layout_wmi() -> Result<Vec<DiskLayoutRecord>, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        WBEM_INFINITE,
    };

    const LOCATOR_CLSID: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化磁盘布局 WMI 失败：{error}"))?;
    let _apartment = TelemetryComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&LOCATOR_CLSID, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建磁盘布局 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator.ConnectServer(
            &BSTR::from("root\\cimv2"),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )
    }
    .map_err(|error| format!("连接磁盘布局 WMI 命名空间失败：{error}"))?;
    unsafe {
        CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOLE_AUTHENTICATION_CAPABILITIES(0),
        )
    }
    .map_err(|error| format!("设置磁盘布局 WMI 代理安全级别失败：{error}"))?;
    let enumerator: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(
                "SELECT Caption, PNPDeviceId, SerialNumber, Size, Status FROM Win32_DiskDrive",
            ),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(|error| format!("查询 Win32_DiskDrive 失败：{error}"))?;
    let mut records = Vec::new();
    loop {
        let mut objects = [None];
        let mut returned = 0;
        unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) }
            .ok()
            .map_err(|error| format!("读取 Win32_DiskDrive 结果失败：{error}"))?;
        if returned == 0 {
            break;
        }
        if let Some(object) = objects[0].take() {
            let serial_number = read_disk_wmi_string(&object, "SerialNumber")?;
            let pnp_device_id = read_disk_wmi_string(&object, "PNPDeviceId")?;
            records.push(DiskLayoutRecord {
                name: read_disk_wmi_string(&object, "Caption")?,
                serial_number: recover_disk_serial_number(
                    serial_number.as_deref(),
                    pnp_device_id.as_deref(),
                ),
                size_bytes: read_disk_wmi_u64(&object, "Size")?,
                status: read_disk_wmi_string(&object, "Status")?,
            });
        }
    }
    Ok(records)
}

fn recover_disk_serial_number(
    serial_number: Option<&str>,
    pnp_device_id: Option<&str>,
) -> Option<String> {
    let serial_number = serial_number.unwrap_or_default().trim();
    if !serial_number.chars().any(char::is_control) {
        return super::kudu_smartctl::normalize_serial_number(serial_number);
    }
    let instance_id = pnp_device_id?.split('\\').nth(2)?;
    let mut parts = instance_id.split('&');
    let serial = parts.next()?;
    if parts.next()? == "0" && parts.next().is_none() {
        super::kudu_smartctl::normalize_serial_number(serial)
    } else {
        None
    }
}

#[cfg(windows)]
fn read_disk_wmi_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};

    let property: Vec<u16> = property.encode_utf16().chain([0]).collect();
    let mut value = DiskVariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .map_err(|error| format!("读取磁盘布局 WMI 属性失败：{error}"))?;
    }
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        if matches!(variant.vt, VT_NULL | VT_EMPTY) {
            return Ok(None);
        }
        if variant.vt != VT_BSTR {
            return Err(format!("磁盘布局 WMI 属性 {property:?} 不是字符串。"));
        }
        Ok(Some(variant.Anonymous.bstrVal.to_string()))
    }
}

#[cfg(windows)]
fn read_disk_wmi_u64(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<u64>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_I8, VT_NULL, VT_UI8};

    let property: Vec<u16> = property.encode_utf16().chain([0]).collect();
    let mut value = DiskVariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .map_err(|error| format!("读取磁盘布局 WMI 属性失败：{error}"))?;
    }
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        match variant.vt {
            VT_NULL | VT_EMPTY => Ok(None),
            VT_UI8 => Ok(Some(variant.Anonymous.ullVal)),
            VT_I8 => Ok(u64::try_from(variant.Anonymous.llVal).ok()),
            VT_BSTR => Ok(variant.Anonymous.bstrVal.to_string().parse().ok()),
            _ => Err(format!("磁盘布局 WMI 属性 {property:?} 不是 64 位整数。")),
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
struct DiskVariantGuard(windows::Win32::System::Com::VARIANT);

#[cfg(windows)]
impl Drop for DiskVariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

#[cfg(windows)]
struct TelemetryComApartment;

#[cfg(windows)]
impl Drop for TelemetryComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn to_f64(value: Option<f64>) -> f64 {
    value
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or_default()
}

#[cfg(windows)]
fn round_two(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::{
        apply_latest_capability_preferences, assemble_and_send_telemetry, map_disk_layout_records,
        map_disk_space, recover_disk_serial_number, DiskLayoutRecord, KuduTelemetryProvider,
        TelemetryBasicSample, TelemetryDisk, TelemetryDiskHealth, TelemetryPreferences,
        TelemetryProcess, TelemetrySchedule,
    };
    use app_core::kudu_config::resolve_settings;
    use app_core::kudu_threat_monitor::{FlaggedConnection, ThreatMatchType, ThreatSnapshot};
    use serde_json::{json, Value};

    #[derive(Default)]
    struct FakeProvider {
        basic_calls: usize,
        disk_health_calls: usize,
        process_calls: usize,
    }

    impl KuduTelemetryProvider for FakeProvider {
        fn collect_basic(&mut self) -> Result<TelemetryBasicSample, String> {
            self.basic_calls += 1;
            Ok(TelemetryBasicSample {
                cpu_percent: 12.5,
                memory_used_bytes: 25,
                memory_total_bytes: 100,
                disk_reads_per_second: 11.5,
                disk_writes_per_second: 12.5,
                network_rx_bytes_per_second: 13.5,
                network_tx_bytes_per_second: 14.5,
                uptime_seconds: 15,
                disks: vec![TelemetryDisk {
                    fs: "C:".to_owned(),
                    size: 100,
                    used: 25,
                    available: 75,
                    mount: "C:".to_owned(),
                }],
            })
        }

        fn collect_disk_health(&mut self) -> Result<Vec<TelemetryDiskHealth>, String> {
            self.disk_health_calls += 1;
            Ok(vec![TelemetryDiskHealth {
                device: "\\\\.\\PHYSICALDRIVE0".to_owned(),
                health_status: "Healthy".to_owned(),
                temperature: None,
            }])
        }

        fn collect_top_processes(
            &mut self,
            _memory_total_bytes: u64,
        ) -> Result<Vec<TelemetryProcess>, String> {
            self.process_calls += 1;
            Ok(vec![TelemetryProcess {
                name: "example.exe".to_owned(),
                cpu_percent: 1.25,
                mem_percent: 2.5,
            }])
        }
    }

    fn preferences() -> TelemetryPreferences {
        TelemetryPreferences {
            interval_seconds: 60,
            share_disk_health: true,
            share_process_list: true,
            share_threat_monitor: true,
            disabled_capabilities: Vec::new(),
        }
    }

    #[test]
    fn settings_defaults_and_interval_validation_match_cloud_contract() {
        let resolved_defaults = resolve_settings(None).unwrap();
        let default_preferences = TelemetryPreferences::from_resolved_settings(&resolved_defaults);
        assert_eq!(default_preferences.interval_seconds, 60);
        assert!(default_preferences.share_disk_health);
        assert!(default_preferences.share_process_list);
        assert!(default_preferences.share_threat_monitor);
        assert_eq!(
            default_preferences.disabled_capabilities,
            vec![
                "remote-power",
                "remote-cleanup",
                "remote-installs",
                "remote-config"
            ]
        );

        let preferences = TelemetryPreferences::from_resolved_settings(&json!({
            "cloud": {
                "telemetryIntervalSec": 120,
                "shareDiskHealth": false,
                "shareProcessList": false,
                "shareThreatMonitor": true,
                "allowRemotePower": true
            }
        }));
        assert_eq!(preferences.interval_seconds, 120);
        assert!(!preferences.share_disk_health);
        assert!(!preferences.share_process_list);
        assert!(preferences.share_threat_monitor);
        assert_eq!(
            preferences.disabled_capabilities,
            vec![
                "remote-cleanup",
                "remote-installs",
                "remote-config",
                "disk-health",
                "process-list"
            ]
        );

        let invalid_interval = TelemetryPreferences::from_resolved_settings(&json!({
            "cloud": { "telemetryIntervalSec": 9 }
        }));
        assert_eq!(invalid_interval.interval_seconds, 60);
    }

    #[test]
    fn telemetry_sends_immediately_then_waits_the_current_interval() {
        let mut schedule = TelemetrySchedule::default();
        assert_eq!(schedule.delay_before_send(60), None);
        assert_eq!(
            schedule.delay_before_send(120),
            Some(std::time::Duration::from_secs(120))
        );
        assert_eq!(
            schedule.delay_before_send(30),
            Some(std::time::Duration::from_secs(30))
        );
    }

    #[test]
    fn disk_space_uses_volume_free_bytes_and_skips_zero_capacity() {
        let disk = map_disk_space("C:".to_owned(), 1_000, 250).unwrap();
        assert_eq!(disk.fs, "C:");
        assert_eq!(disk.mount, "C:");
        assert_eq!(disk.size, 1_000);
        assert_eq!(disk.used, 750);
        assert_eq!(disk.available, 250);
        assert!(map_disk_space("D:".to_owned(), 0, 0).is_none());
    }

    #[test]
    fn disk_layout_payload_matches_upstream_caption_status_and_missing_values() {
        let disks = map_disk_layout_records(vec![
            DiskLayoutRecord {
                name: Some("Samsung SSD".to_owned()),
                serial_number: None,
                size_bytes: Some(1_000),
                status: Some("OK".to_owned()),
            },
            DiskLayoutRecord {
                name: Some("Legacy disk".to_owned()),
                serial_number: None,
                size_bytes: Some(2_000),
                status: Some("Pred Fail".to_owned()),
            },
            DiskLayoutRecord {
                name: Some("Statusless disk".to_owned()),
                serial_number: None,
                size_bytes: Some(3_000),
                status: None,
            },
            DiskLayoutRecord {
                name: Some("Degraded disk".to_owned()),
                serial_number: None,
                size_bytes: Some(4_000),
                status: Some("Degraded".to_owned()),
            },
            DiskLayoutRecord {
                name: Some("Missing size".to_owned()),
                serial_number: None,
                size_bytes: None,
                status: Some("OK".to_owned()),
            },
            DiskLayoutRecord {
                name: Some("Zero size".to_owned()),
                serial_number: None,
                size_bytes: Some(0),
                status: Some("OK".to_owned()),
            },
        ]);

        assert_eq!(disks.len(), 4);
        assert_eq!(disks[0].device, "Samsung SSD");
        assert_eq!(disks[0].health_status, "Ok");
        assert_eq!(disks[0].temperature, None);
        assert_eq!(disks[1].health_status, "Predicted Failure");
        assert_eq!(disks[2].health_status, "Unknown");
        assert_eq!(disks[3].health_status, "Degraded");
    }

    #[test]
    fn smartctl_status_and_temperature_override_only_matching_wmi_serials() {
        use super::{map_disk_layout_records_with_smart, DiskLayoutRecord};
        use crate::kudu_smartctl::SmartctlDiskHealth;
        use std::collections::HashMap;

        let smart_health = HashMap::from([(
            "serial-a".to_owned(),
            SmartctlDiskHealth {
                health_status: Some("Predicted Failure".to_owned()),
                temperature_c: Some(51.0),
            },
        )]);
        let disks = map_disk_layout_records_with_smart(
            vec![
                DiskLayoutRecord {
                    name: Some("Matched disk".to_owned()),
                    serial_number: Some(" serial-a ".to_owned()),
                    size_bytes: Some(1_000),
                    status: Some("OK".to_owned()),
                },
                DiskLayoutRecord {
                    name: Some("Unmatched disk".to_owned()),
                    serial_number: Some("SERIAL-B".to_owned()),
                    size_bytes: Some(2_000),
                    status: Some("Degraded".to_owned()),
                },
            ],
            &smart_health,
        );

        assert_eq!(disks[0].health_status, "Predicted Failure");
        assert_eq!(disks[0].temperature, Some(51.0));
        assert_eq!(disks[1].health_status, "Degraded");
        assert_eq!(disks[1].temperature, None);
    }

    #[test]
    fn invalid_wmi_serial_falls_back_to_a_proven_pnp_serial_only() {
        assert_eq!(
            recover_disk_serial_number(
                Some("serial\u{0001}noise"),
                Some("SCSI\\DISK\\RecoveredSerial&0"),
            ),
            Some("RecoveredSerial".to_owned())
        );
        assert_eq!(
            recover_disk_serial_number(
                Some("serial\u{0001}noise"),
                Some("SCSI\\DISK\\Opaque&000000&0"),
            ),
            None
        );
        assert_eq!(
            recover_disk_serial_number(Some(" serial-a "), None),
            Some("serial-a".to_owned())
        );
    }

    #[test]
    fn latest_privacy_preferences_remove_optional_data_before_post() {
        let mut payload = json!({
            "timestamp": 1,
            "snapshot": {
                "cpu": 12.0,
                "diskHealth": [],
                "topProcesses": [],
                "threatSnapshot": {"flaggedDns": ["example.test"]}
            }
        });
        let mut preferences = preferences();
        preferences.share_disk_health = false;
        preferences.share_process_list = false;
        preferences.share_threat_monitor = false;
        preferences.disabled_capabilities = vec!["disk-health", "process-list", "threat-monitor"];
        assert!(!apply_latest_capability_preferences(
            &mut payload,
            &preferences
        ));
        assert_eq!(payload["snapshot"]["cpu"], 12.0);
        assert!(payload["snapshot"].get("diskHealth").is_none());
        assert!(payload["snapshot"].get("topProcesses").is_none());
        assert!(payload["snapshot"].get("threatSnapshot").is_none());
        assert_eq!(
            payload["disabledCapabilities"],
            json!(["disk-health", "process-list", "threat-monitor"])
        );
    }

    fn threat_snapshot() -> ThreatSnapshot {
        ThreatSnapshot {
            flagged_connections: vec![FlaggedConnection {
                remote_address: "203.0.113.8".to_owned(),
                remote_port: 443,
                pid: Some(1234),
                matched_rule: "203.0.113.0/24".to_owned(),
                match_type: ThreatMatchType::Cidr,
                detected_at: "2026-10-26T00:00:00Z".to_owned(),
            }],
            ..ThreatSnapshot::default()
        }
    }

    #[test]
    fn assembles_required_fields_and_sends_only_scheduled_optional_data() {
        let mut provider = FakeProvider::default();
        let mut sent = None;
        let mut cleared = false;
        assemble_and_send_telemetry(
            &mut provider,
            &preferences(),
            30,
            Some(threat_snapshot()),
            |payload| {
                let includes_threats = payload["snapshot"].get("threatSnapshot").is_some();
                sent = Some(payload);
                Ok(includes_threats)
            },
            |_| cleared = true,
        )
        .unwrap();

        let payload = sent.unwrap();
        let snapshot = payload.get("snapshot").unwrap();
        assert_eq!(snapshot["cpu"], 12.5);
        assert_eq!(snapshot["memoryPercent"], 25.0);
        assert_eq!(snapshot["memoryUsedBytes"], 25);
        assert_eq!(snapshot["memoryTotalBytes"], 100);
        assert_eq!(snapshot["diskReadBps"], 11.5);
        assert_eq!(snapshot["diskWriteBps"], 12.5);
        assert_eq!(snapshot["networkRxBps"], 13.5);
        assert_eq!(snapshot["networkTxBps"], 14.5);
        assert_eq!(snapshot["uptime"], 15);
        assert_eq!(snapshot["disks"][0]["fs"], "C:");
        assert_eq!(snapshot["disks"][0]["mount"], "C:");
        assert_eq!(snapshot["diskHealth"][0]["healthStatus"], "Healthy");
        assert_eq!(snapshot["topProcesses"][0]["name"], "example.exe");
        assert!(snapshot["topProcesses"][0].get("pid").is_none());
        assert!(snapshot["topProcesses"][0].get("imagePath").is_none());
        assert!(snapshot["threatSnapshot"].is_object());
        assert!(cleared);
        assert_eq!(provider.basic_calls, 1);
        assert_eq!(provider.disk_health_calls, 1);
        assert_eq!(provider.process_calls, 1);
    }

    #[test]
    fn privacy_toggles_and_tick_cadence_suppress_optional_data() {
        let mut provider = FakeProvider::default();
        let mut sent = None;
        let mut preferences = preferences();
        preferences.share_disk_health = false;
        preferences.share_process_list = false;
        preferences.share_threat_monitor = false;
        preferences.disabled_capabilities = vec!["disk-health", "process-list", "threat-monitor"];
        assemble_and_send_telemetry(
            &mut provider,
            &preferences,
            30,
            Some(threat_snapshot()),
            |payload| {
                sent = Some(payload);
                Ok(false)
            },
            |_| panic!("disabled threat sharing must not clear local data"),
        )
        .unwrap();
        let payload = sent.unwrap();
        let snapshot = payload.get("snapshot").unwrap();
        assert!(snapshot.get("diskHealth").is_none());
        assert!(snapshot.get("topProcesses").is_none());
        assert!(snapshot.get("threatSnapshot").is_none());
        assert_eq!(
            payload["disabledCapabilities"],
            json!(["disk-health", "process-list", "threat-monitor"])
        );
        assert_eq!(provider.disk_health_calls, 0);
        assert_eq!(provider.process_calls, 0);
    }

    #[test]
    fn does_not_clear_threats_when_telemetry_post_fails() {
        let mut provider = FakeProvider::default();
        let mut cleared = false;
        let result = assemble_and_send_telemetry(
            &mut provider,
            &preferences(),
            1,
            Some(threat_snapshot()),
            |_payload| Err("network failure".to_owned()),
            |_| cleared = true,
        );
        assert_eq!(result.unwrap_err(), "network failure");
        assert!(!cleared);
    }

    #[test]
    fn optional_collection_failures_do_not_hide_required_snapshot() {
        struct OptionalFailureProvider;
        impl KuduTelemetryProvider for OptionalFailureProvider {
            fn collect_basic(&mut self) -> Result<TelemetryBasicSample, String> {
                Ok(TelemetryBasicSample {
                    cpu_percent: 0.0,
                    memory_used_bytes: 0,
                    memory_total_bytes: 1,
                    ..TelemetryBasicSample::default()
                })
            }
            fn collect_disk_health(&mut self) -> Result<Vec<TelemetryDiskHealth>, String> {
                Err("not supported".to_owned())
            }
            fn collect_top_processes(
                &mut self,
                _memory_total_bytes: u64,
            ) -> Result<Vec<TelemetryProcess>, String> {
                Err("not supported".to_owned())
            }
        }
        let mut provider = OptionalFailureProvider;
        let mut sent: Option<Value> = None;
        assemble_and_send_telemetry(
            &mut provider,
            &preferences(),
            30,
            None,
            |payload| {
                sent = Some(payload);
                Ok(false)
            },
            |_| {},
        )
        .unwrap();
        let snapshot = sent.unwrap()["snapshot"].clone();
        assert!(snapshot.get("diskHealth").is_none());
        assert!(snapshot.get("topProcesses").is_none());
        assert_eq!(snapshot["cpu"], 0.0);
        assert_eq!(snapshot["memoryTotalBytes"], 1);
    }
}
