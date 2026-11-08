use serde_json::{json, Value};
use std::time::{Duration, Instant};

const STORAGE_NAMESPACE: &str = "ROOT\\Microsoft\\Windows\\Storage";
const MAX_ENUMERATED_OBJECTS: usize = 100_000;
const ENUMERATION_TIMEOUT: Duration = Duration::from_secs(15);
const ENUMERATION_WAIT: i32 = 1_000;

#[derive(Clone, Debug)]
struct Disk {
    number: Option<u32>,
    unique_id: Option<String>,
    bus_type: Option<u16>,
}

#[derive(Clone, Debug)]
struct PhysicalDisk {
    device_id: Option<String>,
    unique_id: Option<String>,
    media_type: Option<u16>,
    bus_type: Option<u16>,
}

#[derive(Clone, Debug)]
struct Partition {
    letter: Option<char>,
    disk_number: Option<u32>,
}

#[derive(Clone, Debug)]
struct Volume {
    letter: Option<char>,
    object_path: Option<String>,
    label: Option<String>,
    filesystem: Option<String>,
    size: Option<u64>,
    free: Option<u64>,
    drive_type: Option<u32>,
}

pub(super) fn collect_storage_inventory() -> Result<Value, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{IWbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT};

    const LOCATOR_CLSID: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化磁盘盘点 WMI 失败：{error}"))?;
    let _apartment = DiskInventoryComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&LOCATOR_CLSID, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建磁盘盘点 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(STORAGE_NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接 Windows Storage WMI 命名空间失败：{error}"))?
    };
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
    .map_err(|error| format!("设置磁盘盘点 WMI 代理安全级别失败：{error}"))?;

    let started = Instant::now();
    // Each class is an independent probe. If a provider class is unavailable,
    // keep the remaining inventory and let unmatched media remain Unknown.
    let disks = query_objects(
        &services,
        "MSFT_Disk",
        "Number, UniqueId, BusType",
        &started,
    )
    .unwrap_or_default()
    .iter()
    .map(|object| Disk {
        number: read_u32(object, "Number"),
        unique_id: read_string(object, "UniqueId"),
        bus_type: read_u16(object, "BusType"),
    })
    .collect::<Vec<_>>();
    let physical_disks = query_objects(
        &services,
        "MSFT_PhysicalDisk",
        "DeviceId, UniqueId, MediaType, BusType",
        &started,
    )
    .unwrap_or_default()
    .iter()
    .map(|object| PhysicalDisk {
        device_id: read_string(object, "DeviceId"),
        unique_id: read_string(object, "UniqueId"),
        media_type: read_u16(object, "MediaType"),
        bus_type: read_u16(object, "BusType"),
    })
    .collect::<Vec<_>>();
    let partitions = query_objects(
        &services,
        "MSFT_Partition",
        "DriveLetter, DiskNumber",
        &started,
    )
    .unwrap_or_default()
    .iter()
    .map(|object| Partition {
        letter: read_drive_letter(object, "DriveLetter"),
        disk_number: read_u32(object, "DiskNumber"),
    })
    .collect::<Vec<_>>();
    let volumes = query_objects(
        &services,
        "MSFT_Volume",
        "DriveLetter, FileSystemLabel, FileSystem, Size, SizeRemaining, DriveType, __PATH",
        &started,
    )
    .unwrap_or_default()
    .iter()
    .map(|object| Volume {
        letter: read_drive_letter(object, "DriveLetter"),
        object_path: read_string(object, "__PATH"),
        label: read_string(object, "FileSystemLabel"),
        filesystem: read_string(object, "FileSystem"),
        size: read_u64(object, "Size"),
        free: read_u64(object, "SizeRemaining"),
        drive_type: read_u32(object, "DriveType"),
    })
    .collect::<Vec<_>>();

    let partition_numbers = unique_partition_numbers(&partitions);
    let disk_rows = disks
        .iter()
        .filter_map(|disk| {
            let number = disk.number?;
            let physical = uniquely_associated_physical_disk(disk, &physical_disks);
            Some(json!({
                "Number": number,
                // MSFT_Disk is authoritative for NVMe bus type. For other
                // media, require a unique DeviceId + UniqueId match before
                // reporting the physical media type.
                "BusType": disk
                    .bus_type
                    .filter(|bus_type| *bus_type != 0)
                    .or_else(|| physical.and_then(|p| p.bus_type.filter(|bus_type| *bus_type != 0))),
                "MediaType": physical.and_then(|p| p.media_type).unwrap_or(0),
            }))
        })
        .collect::<Vec<_>>();
    let volume_rows = volumes
        .iter()
        .filter_map(|volume| {
            let letter = volume.letter?;
            if !letter.is_ascii_alphabetic() {
                return None;
            }
            let disk_number = partition_numbers.get(&letter).copied();
            Some(json!({
                "Letter": letter.to_ascii_uppercase().to_string(),
                "ObjectPath": volume.object_path,
                "Label": volume.label,
                "FS": volume.filesystem,
                "Size": volume.size,
                "Free": volume.free,
                "DiskNumber": disk_number,
                "DriveType": volume.drive_type,
            }))
        })
        .collect::<Vec<_>>();

    Ok(json!({ "disks": disk_rows, "volumes": volume_rows, "events": [] }))
}

fn unique_partition_numbers(partitions: &[Partition]) -> std::collections::HashMap<char, u32> {
    let mut candidates = std::collections::HashMap::<char, Vec<u32>>::new();
    for partition in partitions {
        if let (Some(letter), Some(number)) = (partition.letter, partition.disk_number) {
            candidates
                .entry(letter.to_ascii_uppercase())
                .or_default()
                .push(number);
        }
    }
    candidates
        .into_iter()
        .filter_map(|(letter, numbers)| (numbers.len() == 1).then(|| (letter, numbers[0])))
        .collect()
}

fn uniquely_associated_physical_disk<'a>(
    disk: &Disk,
    physical_disks: &'a [PhysicalDisk],
) -> Option<&'a PhysicalDisk> {
    let number = disk.number?;
    let unique_id = disk.unique_id.as_deref().filter(|id| !id.is_empty())?;
    let mut matches = physical_disks.iter().filter(|physical| {
        physical
            .device_id
            .as_deref()
            .and_then(|value| value.parse::<u32>().ok())
            == Some(number)
            && physical.unique_id.as_deref() == Some(unique_id)
    });
    let matched = matches.next()?;
    matches.next().is_none().then_some(matched)
}

#[cfg(windows)]
fn query_objects(
    services: &windows::Win32::System::Wmi::IWbemServices,
    class: &str,
    properties: &str,
    started: &Instant,
) -> Result<Vec<windows::Win32::System::Wmi::IWbemClassObject>, String> {
    use windows::core::BSTR;
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_FALSE,
        WBEM_S_TIMEDOUT,
    };

    let query = format!("SELECT {properties} FROM {class}");
    let enumerator: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(|error| format!("查询 {class} 失败：{error}"))?;

    let mut objects = Vec::new();
    loop {
        if started.elapsed() >= ENUMERATION_TIMEOUT {
            return Err(format!("查询 {class} 超过 15 秒。"));
        }
        let mut batch = [None];
        let mut returned = 0;
        let status = unsafe { enumerator.Next(ENUMERATION_WAIT, &mut batch, &mut returned) };
        if status.0 == WBEM_S_TIMEDOUT.0 && returned == 0 {
            continue;
        }
        if status.0 == WBEM_S_FALSE.0 && returned == 0 {
            break;
        }
        if status.0 < 0 {
            return Err(format!("读取 {class} 查询结果失败：{status:?}"));
        }
        if returned != 1 || batch[0].is_none() {
            return Err(format!("{class} 查询返回了不完整的对象状态。"));
        }
        if let Some(object) = batch[0].take() {
            objects.push(object);
        }
        if objects.len() > MAX_ENUMERATED_OBJECTS {
            return Err(format!("{class} 查询结果超过安全上限。"));
        }
        if status.0 == WBEM_S_FALSE.0 {
            break;
        }
    }
    Ok(objects)
}

#[cfg(windows)]
fn get_property(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Option<VariantGuard> {
    use windows::core::PCWSTR;

    let property = property.encode_utf16().chain([0]).collect::<Vec<_>>();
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
            .ok()?;
    }
    Some(value)
}

#[cfg(windows)]
fn read_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Option<String> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};

    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL {
            return None;
        }
        if value.vt == VT_BSTR {
            let text = value.Anonymous.bstrVal.to_string();
            return (!text.is_empty()).then_some(text);
        }
        scalar_number(value.vt.0, &value.Anonymous).map(|number| number.to_string())
    }
}

#[cfg(windows)]
fn read_u64(object: &windows::Win32::System::Wmi::IWbemClassObject, property: &str) -> Option<u64> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};

    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL {
            return None;
        }
        if value.vt == VT_BSTR {
            return value.Anonymous.bstrVal.to_string().parse().ok();
        }
        scalar_number(value.vt.0, &value.Anonymous).and_then(|number| u64::try_from(number).ok())
    }
}

#[cfg(windows)]
fn read_u32(object: &windows::Win32::System::Wmi::IWbemClassObject, property: &str) -> Option<u32> {
    read_u64(object, property).and_then(|number| u32::try_from(number).ok())
}

#[cfg(windows)]
fn read_u16(object: &windows::Win32::System::Wmi::IWbemClassObject, property: &str) -> Option<u16> {
    read_u64(object, property).and_then(|number| u16::try_from(number).ok())
}

#[cfg(windows)]
fn read_drive_letter(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Option<char> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_I2, VT_NULL, VT_UI2};

    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL {
            return None;
        }
        if value.vt == VT_BSTR {
            return value.Anonymous.bstrVal.to_string().chars().next();
        }
        let code = if value.vt == VT_UI2 {
            value.Anonymous.uiVal
        } else if value.vt == VT_I2 {
            u16::try_from(value.Anonymous.iVal).ok()?
        } else {
            return None;
        };
        char::from_u32(u32::from(code))
    }
}

#[cfg(windows)]
unsafe fn scalar_number(
    variant_type: u16,
    value: &windows::Win32::System::Com::VARIANT_0_0_0,
) -> Option<i128> {
    use windows::Win32::System::Com::{VT_I2, VT_I4, VT_I8, VT_UI2, VT_UI4, VT_UI8};

    match variant_type {
        kind if kind == VT_I2.0 => Some(i128::from(value.iVal)),
        kind if kind == VT_UI2.0 => Some(i128::from(value.uiVal)),
        kind if kind == VT_I4.0 => Some(i128::from(value.lVal)),
        kind if kind == VT_UI4.0 => Some(i128::from(value.ulVal)),
        kind if kind == VT_I8.0 => Some(i128::from(value.llVal)),
        kind if kind == VT_UI8.0 => Some(i128::from(value.ullVal)),
        _ => None,
    }
}

#[cfg(windows)]
#[derive(Default)]
struct VariantGuard(windows::Win32::System::Com::VARIANT);

#[cfg(windows)]
impl Drop for VariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

#[cfg(windows)]
struct DiskInventoryComApartment;

#[cfg(windows)]
impl Drop for DiskInventoryComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}
