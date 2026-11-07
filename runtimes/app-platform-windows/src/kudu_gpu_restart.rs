use app_core::kudu_gpu_restart::{
    KuduGpuRestartDevice, KuduGpuRestartError, KuduGpuRestartProvider, KuduGpuRestartResult,
};

#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
const MAX_DISPLAY_ADAPTERS: u32 = 128;
#[cfg(windows)]
const DEVICE_RESTART_DELAY: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduGpuRestart;

impl KuduGpuRestartProvider for WindowsKuduGpuRestart {
    fn check_access(&self) -> Result<(), KuduGpuRestartError> {
        #[cfg(windows)]
        {
            if cached_is_admin() {
                Ok(())
            } else {
                Err(KuduGpuRestartError::PermissionDenied)
            }
        }
        #[cfg(not(windows))]
        {
            Err(KuduGpuRestartError::UnsupportedPlatform)
        }
    }

    fn restart_gpu_drivers(&self) -> Result<KuduGpuRestartResult, KuduGpuRestartError> {
        #[cfg(windows)]
        {
            restart_gpu_drivers()
        }
        #[cfg(not(windows))]
        {
            Err(KuduGpuRestartError::UnsupportedPlatform)
        }
    }
}

#[cfg(windows)]
fn restart_gpu_drivers() -> Result<KuduGpuRestartResult, KuduGpuRestartError> {
    cached_is_admin()
        .then_some(())
        .ok_or(KuduGpuRestartError::PermissionDenied)?;

    let devices = match enumerate_ready_display_adapters() {
        Ok(devices) => devices,
        Err(error) => return Ok(failed_result(error)),
    };
    if devices.is_empty() {
        return Ok(KuduGpuRestartResult {
            ok: true,
            devices: Vec::new(),
            error: None,
        });
    }

    let mut attempted_by_us = vec![false; devices.len()];
    let mut restarted = Vec::with_capacity(devices.len());
    let mut operation_error = None;
    for (index, device) in devices.iter().enumerate() {
        // Even a failed disable call gets a postcondition check in case the OS changed state.
        attempted_by_us[index] = true;
        let disable_result = unsafe {
            windows::Win32::Devices::DeviceAndDriverInstallation::CM_Disable_DevNode(
                device.dev_inst,
                windows::Win32::Devices::DeviceAndDriverInstallation::CM_DISABLE_UI_NOT_OK,
            )
        };
        if disable_result.0 != 0 {
            operation_error = Some(format!(
                "无法停用显示适配器“{}”（配置管理器错误码 {}）。",
                device.name, disable_result.0
            ));
            break;
        }
        thread::sleep(DEVICE_RESTART_DELAY);

        let enable_result = unsafe {
            windows::Win32::Devices::DeviceAndDriverInstallation::CM_Enable_DevNode(
                device.dev_inst,
                0,
            )
        };
        if enable_result.0 != 0 {
            operation_error = Some(format!(
                "无法重新启用显示适配器“{}”（配置管理器错误码 {}）。",
                device.name, enable_result.0
            ));
            break;
        }
        restarted.push(KuduGpuRestartDevice {
            name: device.name.clone(),
            instance_id: device.instance_id.clone(),
        });
    }

    // Match the former worker's settle interval before checking that changed adapters returned.
    thread::sleep(DEVICE_RESTART_DELAY);
    let recovery_errors = recover_changed_adapters(&devices, &attempted_by_us);
    if !recovery_errors.is_empty() {
        let recovery_error = recovery_errors.join("；");
        return Ok(failed_result(match operation_error {
            Some(operation_error) => format!("{operation_error} 恢复检查：{recovery_error}"),
            None => recovery_error,
        }));
    }
    if let Some(error) = operation_error {
        return Ok(failed_result(error));
    }

    Ok(KuduGpuRestartResult {
        ok: true,
        devices: restarted,
        error: None,
    })
}

#[cfg(windows)]
#[derive(Clone, Debug)]
struct DisplayAdapter {
    dev_inst: u32,
    name: String,
    instance_id: String,
}

#[cfg(windows)]
fn enumerate_ready_display_adapters() -> Result<Vec<DisplayAdapter>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, DIGCF_PRESENT,
        DN_HAS_PROBLEM, DN_STARTED, GUID_DEVCLASS_DISPLAY, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME,
        SP_DEVINFO_DATA,
    };
    use windows::Win32::Foundation::{GetLastError, ERROR_NO_MORE_ITEMS, HWND};

    let device_set = unsafe {
        SetupDiGetClassDevsW(
            Some(&GUID_DEVCLASS_DISPLAY),
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT,
        )
    }
    .map_err(|error| format!("枚举显示适配器失败：{error}"))?;
    let _device_set = DeviceInfoSet(device_set);
    let mut adapters = Vec::new();

    for index in 0..=MAX_DISPLAY_ADAPTERS {
        let mut info = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if !unsafe { SetupDiEnumDeviceInfo(device_set, index, &mut info) }.as_bool() {
            let error = unsafe { GetLastError() };
            if error == ERROR_NO_MORE_ITEMS {
                break;
            }
            return Err(format!("读取显示适配器清单失败：错误码 {}。", error.0));
        }
        if index == MAX_DISPLAY_ADAPTERS {
            return Err("显示适配器数量达到安全上限；未操作可能不完整的设备列表。".to_owned());
        }

        let mut status = 0;
        let mut problem = 0;
        let status_result =
            unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0) };
        if status_result.0 != 0
            || status & DN_HAS_PROBLEM != 0
            || problem != 0
            || status & DN_STARTED == 0
        {
            continue;
        }

        let instance_id = read_instance_id(device_set, &info)?;
        let name = read_device_string(device_set, &info, SPDRP_FRIENDLYNAME)?
            .or(read_device_string(device_set, &info, SPDRP_DEVICEDESC)?)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "显示适配器".to_owned());
        adapters.push(DisplayAdapter {
            dev_inst: info.DevInst,
            name,
            instance_id,
        });
    }

    Ok(adapters)
}

#[cfg(windows)]
fn recover_changed_adapters(adapters: &[DisplayAdapter], attempted_by_us: &[bool]) -> Vec<String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::CM_Enable_DevNode;

    let mut failures = Vec::new();
    for (index, adapter) in adapters.iter().enumerate() {
        if !attempted_by_us.get(index).copied().unwrap_or(false) {
            continue;
        }

        match display_adapter_is_ready(adapter.dev_inst) {
            Ok(true) => continue,
            Ok(false) | Err(_) => {
                let enable_result = unsafe { CM_Enable_DevNode(adapter.dev_inst, 0) };
                if enable_result.0 != 0 {
                    failures.push(format!(
                        "{}（重新启用失败，错误码 {}）",
                        adapter.name, enable_result.0
                    ));
                    continue;
                }
                thread::sleep(DEVICE_RESTART_DELAY);
                if !matches!(display_adapter_is_ready(adapter.dev_inst), Ok(true)) {
                    failures.push(format!("{}（重新启用后的状态无法确认）", adapter.name));
                }
            }
        }
    }
    failures
}

#[cfg(windows)]
fn display_adapter_is_ready(dev_inst: u32) -> Result<bool, String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, DN_HAS_PROBLEM, DN_STARTED,
    };

    let mut status = 0;
    let mut problem = 0;
    let result = unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, dev_inst, 0) };
    if result.0 != 0 {
        return Err(format!("配置管理器错误码 {}。", result.0));
    }
    Ok(status & DN_HAS_PROBLEM == 0 && problem == 0 && status & DN_STARTED != 0)
}

#[cfg(windows)]
fn cached_is_admin() -> bool {
    static IS_ADMIN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS_ADMIN.get_or_init(|| unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() })
}

#[cfg(windows)]
fn failed_result(error: String) -> KuduGpuRestartResult {
    KuduGpuRestartResult {
        ok: false,
        devices: Vec::new(),
        error: Some(error),
    }
}

#[cfg(windows)]
struct DeviceInfoSet(windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO);

#[cfg(windows)]
impl Drop for DeviceInfoSet {
    fn drop(&mut self) {
        let _ = unsafe {
            windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiDestroyDeviceInfoList(
                self.0,
            )
        };
    }
}

#[cfg(windows)]
fn read_instance_id(
    device_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    info: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
) -> Result<String, String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetDeviceInstanceIdW;

    let mut required = 0;
    unsafe { SetupDiGetDeviceInstanceIdW(device_set, info, None, Some(&mut required)) };
    if required == 0 || required > 32_768 {
        return Err("Windows PnP 返回的显示适配器标识长度无效。".to_owned());
    }
    let mut buffer = vec![0u16; required as usize];
    if !unsafe {
        SetupDiGetDeviceInstanceIdW(device_set, info, Some(&mut buffer), Some(&mut required))
    }
    .as_bool()
    {
        return Err("读取显示适配器标识失败。".to_owned());
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    let instance_id = String::from_utf16(&buffer[..end])
        .map_err(|_| "Windows PnP 返回了无效的设备标识编码。".to_owned())?;
    if instance_id.trim().is_empty() || instance_id.chars().any(char::is_control) {
        return Err("Windows PnP 返回了无效的显示适配器标识。".to_owned());
    }
    Ok(instance_id)
}

#[cfg(windows)]
fn read_device_string(
    device_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    info: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    property: u32,
) -> Result<Option<String>, String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetDeviceRegistryPropertyW;
    use windows::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA};
    const REG_SZ: u32 = 1;
    const MAX_PROPERTY_BYTES: u32 = 64 * 1024;

    let mut required = 0;
    let mut value_type = 0;
    let first = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            device_set,
            info,
            property,
            Some(&mut value_type),
            None,
            Some(&mut required),
        )
    }
    .as_bool();
    if first && required == 0 {
        return Ok(None);
    }
    if !first {
        let error = unsafe { GetLastError() };
        if error == ERROR_INVALID_DATA {
            return Ok(None);
        }
        if error != ERROR_INSUFFICIENT_BUFFER {
            return Err(format!("读取显示适配器名称失败：错误码 {}。", error.0));
        }
    }
    if required == 0 || required > MAX_PROPERTY_BYTES || required % 2 != 0 {
        return Err("显示适配器名称长度无效或超出限制。".to_owned());
    }

    let mut buffer = vec![0u8; required as usize];
    if !unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            device_set,
            info,
            property,
            Some(&mut value_type),
            Some(&mut buffer),
            Some(&mut required),
        )
    }
    .as_bool()
    {
        let error = unsafe { GetLastError() };
        if error == ERROR_INVALID_DATA {
            return Ok(None);
        }
        return Err(format!("读取显示适配器名称失败：错误码 {}。", error.0));
    }
    if required == 0 || required as usize > buffer.len() || required % 2 != 0 {
        return Err("显示适配器名称长度在读取期间发生变化。".to_owned());
    }
    if value_type != REG_SZ {
        return Err("Windows PnP 返回的适配器名称不是 REG_SZ。".to_owned());
    }

    let wide = buffer[..required as usize]
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect::<Vec<_>>();
    if wide.last() != Some(&0) || wide[..wide.len() - 1].contains(&0) {
        return Err("Windows PnP 返回了无效的适配器名称字符串。".to_owned());
    }
    let name = String::from_utf16(&wide[..wide.len() - 1])
        .map_err(|_| "Windows PnP 返回了无效的适配器名称编码。".to_owned())?;
    Ok((!name.trim().is_empty()).then_some(name))
}

#[cfg(not(windows))]
fn cached_is_admin() -> bool {
    false
}
