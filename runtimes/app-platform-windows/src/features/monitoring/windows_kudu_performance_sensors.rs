use app_core::kudu_performance_monitor::{
    KuduGpuTemperature, KuduPerformanceDiskHealth, KuduPerformanceTemperatures,
};
use std::collections::HashMap;
use windows::core::{BSTR, PCWSTR};
use windows::Win32::System::Com::VARIANT;
use windows::Win32::System::Wmi::IWbemClassObject;

const WBEM_LOCATOR_CLSID: windows::core::GUID =
    windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);

#[derive(Clone, Debug)]
struct Hardware {
    identifier: String,
    name: String,
    kind: HardwareKind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HardwareKind {
    Cpu,
    Gpu,
}

#[derive(Clone, Debug)]
struct PhysicalDisk {
    device_id: String,
    model: String,
    media_type: u32,
    bus_type: u32,
    size_bytes: u64,
    health_status: u32,
}

pub fn collect_temperatures() -> Result<KuduPerformanceTemperatures, String> {
    let sampled_at_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    for namespace in ["root\\LibreHardwareMonitor", "root\\OpenHardwareMonitor"] {
        let sensors = match collect_temperature_namespace(namespace) {
            Ok(sensors) if !sensors.is_empty() => sensors,
            Ok(_) | Err(_) => continue,
        };
        let cpu_sensors = sensors
            .iter()
            .filter(|(kind, _, _, _)| *kind == HardwareKind::Cpu)
            .map(|(_, hardware_name, sensor_name, value)| {
                (hardware_name.as_str(), sensor_name.as_str(), *value)
            })
            .collect::<Vec<_>>();
        let package_sensors = cpu_sensors
            .iter()
            .filter(|(_, sensor_name, _)| {
                let name = sensor_name.to_ascii_lowercase();
                name.contains("package")
                    || name.contains("tctl")
                    || name.contains("tdie")
                    || name.contains("cpu die")
            })
            .map(|(_, _, value)| *value)
            .collect::<Vec<_>>();
        let primary = if package_sensors.is_empty() {
            cpu_sensors
                .iter()
                .map(|(_, _, value)| *value)
                .collect::<Vec<_>>()
        } else {
            package_sensors
        };
        let cpu_celsius = average(&primary);
        let cpu_max_celsius = cpu_sensors
            .iter()
            .map(|(_, _, value)| *value)
            .reduce(f64::max);
        let mut gpu_values = HashMap::<String, Vec<f64>>::new();
        for (kind, name, _, value) in sensors {
            if kind == HardwareKind::Gpu {
                gpu_values.entry(name).or_default().push(value);
            }
        }
        let mut gpus = gpu_values
            .into_iter()
            .map(|(name, values)| KuduGpuTemperature {
                name,
                celsius: values.into_iter().reduce(f64::max),
            })
            .collect::<Vec<_>>();
        gpus.sort_by_key(|gpu| gpu.name.to_lowercase());
        return Ok(KuduPerformanceTemperatures {
            sampled_at_unix_ms,
            cpu_celsius,
            cpu_max_celsius,
            gpus,
        });
    }
    Ok(KuduPerformanceTemperatures {
        sampled_at_unix_ms,
        cpu_celsius: None,
        cpu_max_celsius: None,
        gpus: Vec::new(),
    })
}

pub fn collect_disk_health() -> Result<Vec<KuduPerformanceDiskHealth>, String> {
    query_wmi(
        "root\\Microsoft\\Windows\\Storage",
        "SELECT DeviceId, FriendlyName, Model, MediaType, BusType, Size, HealthStatus FROM MSFT_PhysicalDisk",
        |object| {
            let device_id = read_string(object, "DeviceId")?.unwrap_or_default();
            let model = read_string(object, "Model")?
                .filter(|value| !value.trim().is_empty())
                .or(read_string(object, "FriendlyName")?)
                .unwrap_or_else(|| "未知磁盘".to_owned());
            let media_type = read_u32(object, "MediaType")?.unwrap_or_default();
            let bus_type = read_u32(object, "BusType")?.unwrap_or_default();
            let size_bytes = read_u64(object, "Size")?.unwrap_or_default();
            let health_status = read_u32(object, "HealthStatus")?.unwrap_or(u32::MAX);
            Ok(PhysicalDisk {
                device_id,
                model,
                media_type,
                bus_type,
                size_bytes,
                health_status,
            })
        },
    )
    .map(|disks| {
        disks
            .into_iter()
            .map(|disk| KuduPerformanceDiskHealth {
                device: format!(r"\\.\PHYSICALDRIVE{}", disk.device_id),
                model: disk.model,
                disk_type: disk_type(disk.bus_type, disk.media_type).to_owned(),
                size_bytes: disk.size_bytes,
                temperature_celsius: None,
                health_status: health_status(disk.health_status).to_owned(),
                power_on_hours: None,
                remaining_life_percent: None,
                media_errors: None,
            })
            .collect()
    })
}

fn collect_temperature_namespace(
    namespace: &str,
) -> Result<Vec<(HardwareKind, String, String, f64)>, String> {
    let hardware = query_wmi(
        namespace,
        "SELECT Identifier, Name, HardwareType FROM Hardware",
        |object| {
            let Some(identifier) = read_string(object, "Identifier")? else {
                return Ok(None);
            };
            let name = read_string(object, "Name")?.unwrap_or_else(|| identifier.clone());
            let kind = match read_string(object, "HardwareType")?
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str()
            {
                "cpu" => HardwareKind::Cpu,
                "gpu" => HardwareKind::Gpu,
                _ => return Ok(None),
            };
            Ok(Some(Hardware {
                identifier,
                name,
                kind,
            }))
        },
    )?
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if hardware.is_empty() {
        return Ok(Vec::new());
    }
    let hardware_by_id = hardware
        .into_iter()
        .map(|item| (item.identifier.to_ascii_lowercase(), item))
        .collect::<HashMap<_, _>>();
    let sensors = query_wmi(
        namespace,
        "SELECT Parent, Name, SensorType, Value FROM Sensor WHERE SensorType = 'Temperature'",
        |object| {
            let Some(parent) = read_string(object, "Parent")? else {
                return Ok(None);
            };
            let Some(parent_hardware) = hardware_by_id.get(&parent.to_ascii_lowercase()) else {
                return Ok(None);
            };
            let Some(value) = read_number(object, "Value")? else {
                return Ok(None);
            };
            if !(value.is_finite() && (0.0..150.0).contains(&value)) {
                return Ok(None);
            }
            Ok(Some((
                parent_hardware.kind,
                parent_hardware.name.clone(),
                read_string(object, "Name")?.unwrap_or_default(),
                value,
            )))
        },
    )?;
    Ok(sensors.into_iter().flatten().collect())
}

fn average(values: &[f64]) -> Option<f64> {
    (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
}

fn disk_type(bus_type: u32, media_type: u32) -> &'static str {
    match bus_type {
        17 => "NVMe",
        _ => match media_type {
            3 => "HDD",
            4 => "SSD",
            _ => "Unknown",
        },
    }
}

fn health_status(value: u32) -> &'static str {
    match value {
        0 => "Healthy",
        1 => "Caution",
        2 => "Bad",
        _ => "Unknown",
    }
}

fn query_wmi<T>(
    namespace: &str,
    query: &str,
    mut map: impl FnMut(&IWbemClassObject) -> Result<T, String>,
) -> Result<Vec<T>, String> {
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
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化传感器 WMI 失败：{error}"))?;
    let _apartment = ComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&WBEM_LOCATOR_CLSID, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator.ConnectServer(
            &BSTR::from(namespace),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )
    }
    .map_err(|error| format!("连接 WMI 命名空间失败：{error}"))?;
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
    .map_err(|error| format!("设置 WMI 代理安全级别失败：{error}"))?;
    let enumerator: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(|error| format!("执行 WMI 查询失败：{error}"))?;
    let mut values = Vec::new();
    loop {
        let mut objects = [None];
        let mut returned = 0;
        unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) }
            .ok()
            .map_err(|error| format!("读取 WMI 查询结果失败：{error}"))?;
        if returned == 0 {
            break;
        }
        if let Some(object) = objects[0].take() {
            values.push(map(&object)?);
        }
    }
    Ok(values)
}

fn read_variant(object: &IWbemClassObject, property: &str) -> Result<VariantGuard, String> {
    let property: Vec<u16> = property.encode_utf16().chain([0]).collect();
    let mut value = VariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .map_err(|error| format!("读取 WMI 属性失败：{error}"))?;
    }
    Ok(value)
}

fn read_string(object: &IWbemClassObject, property: &str) -> Result<Option<String>, String> {
    let value = read_variant(object, property)?;
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        if matches!(
            variant.vt,
            windows::Win32::System::Com::VT_NULL | windows::Win32::System::Com::VT_EMPTY
        ) {
            return Ok(None);
        }
        if variant.vt != windows::Win32::System::Com::VT_BSTR {
            return Err(format!("WMI 属性 {property} 不是字符串。"));
        }
        Ok(Some(variant.Anonymous.bstrVal.to_string()))
    }
}

fn read_u32(object: &IWbemClassObject, property: &str) -> Result<Option<u32>, String> {
    let value = read_variant(object, property)?;
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        match variant.vt {
            windows::Win32::System::Com::VT_NULL | windows::Win32::System::Com::VT_EMPTY => {
                Ok(None)
            }
            windows::Win32::System::Com::VT_UI4 => Ok(Some(variant.Anonymous.ulVal)),
            windows::Win32::System::Com::VT_I4 => Ok(u32::try_from(variant.Anonymous.lVal).ok()),
            windows::Win32::System::Com::VT_UI2 => Ok(Some(u32::from(variant.Anonymous.uiVal))),
            windows::Win32::System::Com::VT_I2 => Ok(u32::try_from(variant.Anonymous.iVal).ok()),
            _ => Err(format!("WMI 属性 {property} 不是无符号整数。")),
        }
    }
}

fn read_u64(object: &IWbemClassObject, property: &str) -> Result<Option<u64>, String> {
    let value = read_variant(object, property)?;
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        match variant.vt {
            windows::Win32::System::Com::VT_NULL | windows::Win32::System::Com::VT_EMPTY => {
                Ok(None)
            }
            windows::Win32::System::Com::VT_UI8 => Ok(Some(variant.Anonymous.ullVal)),
            windows::Win32::System::Com::VT_I8 => Ok(u64::try_from(variant.Anonymous.llVal).ok()),
            windows::Win32::System::Com::VT_UI4 => Ok(Some(u64::from(variant.Anonymous.ulVal))),
            windows::Win32::System::Com::VT_I4 => Ok(u64::try_from(variant.Anonymous.lVal).ok()),
            _ => Err(format!("WMI 属性 {property} 不是 64 位整数。")),
        }
    }
}

fn read_number(object: &IWbemClassObject, property: &str) -> Result<Option<f64>, String> {
    let value = read_variant(object, property)?;
    unsafe {
        let variant = &value.0.Anonymous.Anonymous;
        match variant.vt {
            windows::Win32::System::Com::VT_NULL | windows::Win32::System::Com::VT_EMPTY => {
                Ok(None)
            }
            windows::Win32::System::Com::VT_R4 => Ok(Some(f64::from(variant.Anonymous.fltVal))),
            windows::Win32::System::Com::VT_R8 => Ok(Some(variant.Anonymous.dblVal)),
            windows::Win32::System::Com::VT_I4 => Ok(Some(f64::from(variant.Anonymous.lVal))),
            windows::Win32::System::Com::VT_UI4 => Ok(Some(f64::from(variant.Anonymous.ulVal))),
            _ => Err(format!("WMI 属性 {property} 不是数值。")),
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
struct VariantGuard(VARIANT);

#[cfg(windows)]
impl Drop for VariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

#[cfg(windows)]
struct ComApartment;

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::{disk_type, health_status};

    #[test]
    fn maps_windows_storage_health_and_media_enums() {
        assert_eq!(disk_type(17, 4), "NVMe");
        assert_eq!(disk_type(0, 4), "SSD");
        assert_eq!(disk_type(0, 3), "HDD");
        assert_eq!(disk_type(0, 0), "Unknown");
        assert_eq!(health_status(0), "Healthy");
        assert_eq!(health_status(1), "Caution");
        assert_eq!(health_status(2), "Bad");
        assert_eq!(health_status(5), "Unknown");
    }

    #[test]
    fn averages_cpu_package_sensors_without_fabricating_missing_values() {
        assert_eq!(super::average(&[40.0, 50.0]), Some(45.0));
        assert_eq!(super::average(&[]), None);
    }
}
