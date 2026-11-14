use std::mem::size_of;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_INSUFFICIENT_BUFFER, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Power::{
    BatteryInformation, BATTERY_CAPACITY_RELATIVE, BATTERY_INFORMATION, BATTERY_IS_SHORT_TERM,
    BATTERY_QUERY_INFORMATION, BATTERY_SYSTEM_BATTERY, GUID_DEVICE_BATTERY,
    IOCTL_BATTERY_QUERY_INFORMATION, IOCTL_BATTERY_QUERY_TAG,
};
use windows::Win32::System::IO::DeviceIoControl;

const MAX_BATTERY_DEVICES: u32 = 32;
const MAX_DEVICE_DETAIL_BYTES: u32 = 64 * 1024;
const BATTERY_LIFECYCLE_CACHE_AGE: Duration = Duration::from_secs(30);

pub(super) fn battery_health_and_cycles() -> (Option<u64>, Option<f64>) {
    static CACHE: OnceLock<Mutex<Option<(Instant, (Option<u64>, Option<f64>))>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((sampled_at, details)) = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
    {
        if sampled_at.elapsed() < BATTERY_LIFECYCLE_CACHE_AGE {
            return *details;
        }
    }

    let details = read_battery_health_and_cycles();
    *cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), details));
    details
}

fn read_battery_health_and_cycles() -> (Option<u64>, Option<f64>) {
    let device_set = unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVICE_BATTERY),
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .ok();
    let Some(device_set) = device_set else {
        return (None, None);
    };
    let _device_set = DeviceInfoSet(device_set);

    for index in 0..MAX_BATTERY_DEVICES {
        let mut interface = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if !unsafe {
            SetupDiEnumDeviceInterfaces(
                device_set,
                None,
                &GUID_DEVICE_BATTERY,
                index,
                &mut interface,
            )
        }
        .as_bool()
        {
            break;
        }

        let Some(handle) = open_battery_device(device_set, &interface) else {
            continue;
        };
        let _handle = BatteryHandle(handle);
        let Some(tag) = query_battery_tag(handle) else {
            continue;
        };
        let Some(information) = query_battery_information(handle, tag) else {
            continue;
        };
        if information.Capabilities & BATTERY_SYSTEM_BATTERY == 0
            || information.Capabilities & BATTERY_IS_SHORT_TERM != 0
        {
            continue;
        }

        let cycle_count = (information.CycleCount > 0).then_some(u64::from(information.CycleCount));
        let health_percent = if information.Capabilities & BATTERY_CAPACITY_RELATIVE == 0
            && information.DesignedCapacity > 0
            && information.FullChargedCapacity > 0
        {
            Some(
                (f64::from(information.FullChargedCapacity)
                    / f64::from(information.DesignedCapacity)
                    * 100.0)
                    .clamp(0.0, 100.0),
            )
        } else {
            None
        };
        if cycle_count.is_some() || health_percent.is_some() {
            return (cycle_count, health_percent);
        }
    }

    (None, None)
}

fn open_battery_device(
    device_set: HDEVINFO,
    interface: &SP_DEVICE_INTERFACE_DATA,
) -> Option<HANDLE> {
    let mut required_size = 0_u32;
    let first_call = unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            device_set,
            interface,
            None,
            0,
            Some(&mut required_size),
            None,
        )
    };
    if first_call.as_bool()
        || required_size == 0
        || required_size > MAX_DEVICE_DETAIL_BYTES
        || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER
    {
        return None;
    }

    let words = (required_size as usize).div_ceil(size_of::<usize>());
    let mut aligned_buffer = vec![0_usize; words];
    let detail = aligned_buffer
        .as_mut_ptr()
        .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
    unsafe {
        std::ptr::addr_of_mut!((*detail).cbSize)
            .write_unaligned(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32);
    }
    if !unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            device_set,
            interface,
            Some(detail),
            required_size,
            Some(&mut required_size),
            None,
        )
    }
    .as_bool()
    {
        return None;
    }

    let device_path = unsafe { std::ptr::addr_of!((*detail).DevicePath).cast::<u16>() };
    unsafe {
        CreateFileW(
            PCWSTR::from_raw(device_path),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()
}

fn query_battery_tag(handle: HANDLE) -> Option<u32> {
    let timeout_ms = 0_u32;
    let mut tag = 0_u32;
    let mut bytes_returned = 0_u32;
    let succeeded = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_TAG,
            Some((&timeout_ms as *const u32).cast()),
            size_of::<u32>() as u32,
            Some((&mut tag as *mut u32).cast()),
            size_of::<u32>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .as_bool();
    (succeeded && bytes_returned >= size_of::<u32>() as u32 && tag != 0).then_some(tag)
}

fn query_battery_information(handle: HANDLE, tag: u32) -> Option<BATTERY_INFORMATION> {
    let query = BATTERY_QUERY_INFORMATION {
        BatteryTag: tag,
        InformationLevel: BatteryInformation,
        AtRate: 0,
    };
    let mut information = BATTERY_INFORMATION::default();
    let mut bytes_returned = 0_u32;
    let succeeded = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_BATTERY_QUERY_INFORMATION,
            Some((&query as *const BATTERY_QUERY_INFORMATION).cast()),
            size_of::<BATTERY_QUERY_INFORMATION>() as u32,
            Some((&mut information as *mut BATTERY_INFORMATION).cast()),
            size_of::<BATTERY_INFORMATION>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .as_bool();
    (succeeded && bytes_returned >= size_of::<BATTERY_INFORMATION>() as u32).then_some(information)
}

struct DeviceInfoSet(HDEVINFO);

impl Drop for DeviceInfoSet {
    fn drop(&mut self) {
        let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

struct BatteryHandle(HANDLE);

impl Drop for BatteryHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
