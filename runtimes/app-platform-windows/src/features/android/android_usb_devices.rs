use app_core::cancellation::CancellationToken;
use serde::Deserialize;
use std::fmt;

const DRIVER_SOURCE_MANIFEST: &str =
    include_str!("../../../../../configs/android/usb-driver-sources.json");
const MAX_USB_DEVICES: u32 = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AndroidUsbDeviceHealth {
    Working,
    Problem(u32),
    Unknown,
}

impl AndroidUsbDeviceHealth {
    pub fn label(&self) -> String {
        match self {
            Self::Working => "设备正常".to_owned(),
            Self::Problem(code) => format!("设备问题代码 {code}"),
            Self::Unknown => "状态未知".to_owned(),
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUsbDevice {
    /// Windows PnP instance ID can include a device serial; never log or display it.
    pub instance_id: String,
    pub hardware_ids: Vec<String>,
    pub vendor_id: String,
    pub product_id: Option<String>,
    pub friendly_name: String,
    pub device_class: String,
    pub health: AndroidUsbDeviceHealth,
    pub adb_interface_present: bool,
    pub vendor_name: String,
    pub official_source_url: String,
    pub driver_page_url: String,
    pub installation_supported: bool,
    pub installation_note: String,
}

impl fmt::Debug for AndroidUsbDevice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUsbDevice")
            .field("instance_id", &"<redacted>")
            .field("hardware_ids", &"<redacted>")
            .field("vendor_id", &self.vendor_id)
            .field("product_id", &self.product_id)
            .field("friendly_name", &self.friendly_name)
            .field("device_class", &self.device_class)
            .field("health", &self.health)
            .field("adb_interface_present", &self.adb_interface_present)
            .field("vendor_name", &self.vendor_name)
            .field("official_source_url", &self.official_source_url)
            .field("installation_supported", &self.installation_supported)
            .finish()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct AndroidUsbDriverSource {
    pub vendor_id: String,
    pub display_name: String,
    pub official_source_url: String,
    pub driver_page_url: String,
    pub accepted_signer_names: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DriverSourceManifest {
    schema_version: u32,
    vendors: Vec<AndroidUsbDriverSource>,
}

pub(crate) fn driver_sources() -> Result<Vec<AndroidUsbDriverSource>, String> {
    let manifest: DriverSourceManifest = serde_json::from_str(DRIVER_SOURCE_MANIFEST)
        .map_err(|error| format!("Android USB 厂商清单无效：{error}"))?;
    if manifest.schema_version != 1 || manifest.vendors.len() > 64 {
        return Err("Android USB 厂商清单版本或条目数无效。".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for source in &manifest.vendors {
        if source.vendor_id.len() != 4
            || !source
                .vendor_id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || !seen.insert(source.vendor_id.to_ascii_uppercase())
            || !is_https_url(&source.official_source_url)
            || !is_https_url(&source.driver_page_url)
            || source.accepted_signer_names.len() > 8
            || source.display_name.trim().is_empty()
        {
            return Err("Android USB 厂商清单包含无效或重复条目。".to_owned());
        }
    }
    Ok(manifest.vendors)
}

fn is_https_url(value: &str) -> bool {
    value.starts_with("https://") && !value.chars().any(char::is_control)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAndroidUsbDevices;

impl WindowsAndroidUsbDevices {
    pub fn scan(&self) -> Result<Vec<AndroidUsbDevice>, String> {
        self.scan_with_cancellation(&CancellationToken::default())
    }

    pub fn scan_with_cancellation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidUsbDevice>, String> {
        #[cfg(windows)]
        {
            scan_present_android_usb_devices(cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = cancellation;
            Err("Android USB 设备检测仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
fn scan_present_android_usb_devices(
    cancellation: &CancellationToken,
) -> Result<Vec<AndroidUsbDevice>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, DIGCF_ALLCLASSES,
        DIGCF_PRESENT, SPDRP_CLASS, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SPDRP_HARDWAREID,
        SP_DEVINFO_DATA,
    };
    use windows::Win32::Foundation::{GetLastError, ERROR_NO_MORE_ITEMS, HWND};

    if cancellation.is_cancelled() {
        return Err("Android USB 设备扫描已取消。".to_owned());
    }
    let sources = driver_sources()?;
    let usb_enumerator = "USB\0".encode_utf16().collect::<Vec<_>>();
    let device_set = unsafe {
        SetupDiGetClassDevsW(
            None,
            PCWSTR::from_raw(usb_enumerator.as_ptr()),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    }
    .map_err(|error| format!("枚举 Windows PnP 设备失败：{error}"))?;
    let _device_set = DeviceInfoSet(device_set);
    let mut devices = Vec::new();
    let mut enumeration_complete = false;
    for index in 0..MAX_USB_DEVICES {
        if cancellation.is_cancelled() {
            return Err("Android USB 设备扫描已取消。".to_owned());
        }
        let mut info = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if !unsafe { SetupDiEnumDeviceInfo(device_set, index, &mut info) }.as_bool() {
            let error = unsafe { GetLastError() };
            if error == ERROR_NO_MORE_ITEMS {
                enumeration_complete = true;
                break;
            }
            return Err(format!(
                "读取 Windows PnP 设备清单失败：错误码 {}。",
                error.0
            ));
        }
        let instance_id = read_instance_id(device_set, &info)?;
        let hardware_ids = read_device_multisz(device_set, &info, SPDRP_HARDWAREID)?;
        let vendor_id = hardware_ids
            .iter()
            .chain(std::iter::once(&instance_id))
            .find_map(|value| extract_vendor_id(value));
        let Some(vendor_id) = vendor_id else {
            continue;
        };
        let Some(source) = sources
            .iter()
            .find(|source| source.vendor_id.eq_ignore_ascii_case(&vendor_id))
        else {
            continue;
        };
        let friendly_name = read_device_string(device_set, &info, SPDRP_FRIENDLYNAME)?
            .or(read_device_string(device_set, &info, SPDRP_DEVICEDESC)?)
            .unwrap_or_else(|| format!("{} Android USB 设备", source.display_name));
        let device_class = read_device_string(device_set, &info, SPDRP_CLASS)?.unwrap_or_default();
        let adb_interface_present =
            looks_like_adb_interface(&instance_id, &hardware_ids, &friendly_name, &device_class);
        let android_interface_candidate = adb_interface_present
            || (instance_id.to_ascii_uppercase().contains("&MI_")
                && instance_id
                    .to_ascii_uppercase()
                    .contains(&format!("VID_{vendor_id}")));
        if !android_interface_candidate {
            continue;
        }
        let (health_status, problem_code) = unsafe {
            let mut status = 0;
            let mut problem = 0;
            let result = CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0);
            (result, problem)
        };
        let health = if health_status.0 == 0 && problem_code == 0 {
            AndroidUsbDeviceHealth::Working
        } else if health_status.0 == 0 {
            AndroidUsbDeviceHealth::Problem(problem_code)
        } else {
            AndroidUsbDeviceHealth::Unknown
        };
        devices.push(AndroidUsbDevice {
            product_id: extract_product_id(&hardware_ids, &instance_id),
            instance_id,
            hardware_ids,
            vendor_id,
            friendly_name: sanitize_text(&friendly_name, 180),
            device_class: sanitize_text(&device_class, 80),
            health,
            adb_interface_present,
            vendor_name: source.display_name.clone(),
            official_source_url: source.official_source_url.clone(),
            driver_page_url: source.driver_page_url.clone(),
            installation_supported: !source.accepted_signer_names.is_empty(),
            installation_note: if source.accepted_signer_names.is_empty() {
                "已列出厂商官方来源；签名者尚未核实，自动安装已禁用。".to_owned()
            } else {
                "PnPUtil 可能影响本机所有匹配此 INF 的设备；仅接受清单中的有效签名者。".to_owned()
            },
        });
    }
    if !enumeration_complete {
        return Err("当前 PnP 设备数量达到安全上限；未返回可能不完整的列表。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("Android USB 设备扫描已取消。".to_owned());
    }
    Ok(devices)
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
        return Err("Windows PnP 返回的设备标识长度无效。".to_owned());
    }
    let mut buffer = vec![0u16; required as usize];
    if !unsafe {
        SetupDiGetDeviceInstanceIdW(device_set, info, Some(&mut buffer), Some(&mut required))
    }
    .as_bool()
    {
        return Err("读取 Android USB 设备标识失败。".to_owned());
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    Ok(String::from_utf16_lossy(&buffer[..end]))
}

#[cfg(windows)]
fn read_device_string(
    device_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    info: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    property: u32,
) -> Result<Option<String>, String> {
    let Some(value) = read_device_multisz(device_set, info, property)?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    let value = value.trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

#[cfg(windows)]
fn read_device_multisz(
    device_set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    info: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    property: u32,
) -> Result<Vec<String>, String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiGetDeviceRegistryPropertyW, SPDRP_HARDWAREID,
    };
    use windows::Win32::Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_DATA};
    const REG_SZ: u32 = 1;
    const REG_MULTI_SZ: u32 = 7;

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
        if property == SPDRP_HARDWAREID {
            return Err("Windows PnP 返回了空的设备硬件 ID 属性。".to_owned());
        }
        return Ok(Vec::new());
    }
    if !first {
        let error = unsafe { GetLastError() };
        if error == ERROR_INVALID_DATA && property != SPDRP_HARDWAREID {
            return Ok(Vec::new());
        }
        if error != ERROR_INSUFFICIENT_BUFFER {
            return Err(format!(
                "读取 Windows PnP 设备属性失败：错误码 {}。",
                error.0
            ));
        }
    }
    if required == 0 || required > 64 * 1024 || required % 2 != 0 {
        return Err("Windows PnP 返回的设备属性长度无效或超出限制。".to_owned());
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
        if error == ERROR_INVALID_DATA && property != SPDRP_HARDWAREID {
            return Ok(Vec::new());
        }
        return Err(format!(
            "读取 Windows PnP 设备属性失败：错误码 {}。",
            error.0
        ));
    }
    if required == 0 || required as usize > buffer.len() || required % 2 != 0 {
        return Err("Windows PnP 设备属性长度在读取期间发生变化。".to_owned());
    }
    let wide = buffer
        .get(..required as usize)
        .ok_or_else(|| "Windows PnP 设备属性长度无效。".to_owned())?
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect::<Vec<_>>();
    let values = if property == SPDRP_HARDWAREID {
        if value_type != REG_MULTI_SZ || wide.len() < 2 || !wide.ends_with(&[0, 0]) {
            return Err("Windows PnP 返回的硬件 ID 列表格式无效。".to_owned());
        }
        let body = &wide[..wide.len() - 2];
        if body.is_empty() {
            return Err("Windows PnP 返回了空的设备硬件 ID 列表。".to_owned());
        } else {
            let mut values = Vec::new();
            for value in body.split(|unit| *unit == 0) {
                if value.is_empty() || values.len() == 128 {
                    return Err("Windows PnP 硬件 ID 数量或格式超出限制。".to_owned());
                }
                values.push(
                    String::from_utf16(value)
                        .map_err(|_| "Windows PnP 返回了无效的硬件 ID 编码。".to_owned())?,
                );
            }
            values
        }
    } else {
        if value_type != REG_SZ || wide.last() != Some(&0) {
            return Err("Windows PnP 返回的字符串属性格式无效。".to_owned());
        }
        let value = &wide[..wide.len() - 1];
        if value.contains(&0) {
            return Err("Windows PnP 字符串属性包含嵌入式终止符。".to_owned());
        }
        vec![String::from_utf16(value)
            .map_err(|_| "Windows PnP 返回了无效的字符串属性编码。".to_owned())?]
    };
    Ok(values)
}

fn extract_vendor_id(value: &str) -> Option<String> {
    let uppercase = value.to_ascii_uppercase();
    let start = uppercase.find("USB\\VID_")? + 8;
    let candidate = uppercase.get(start..start + 4)?;
    candidate
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| candidate.to_owned())
}

fn extract_product_id(hardware_ids: &[String], instance_id: &str) -> Option<String> {
    hardware_ids
        .iter()
        .find_map(|value| extract_product_id_from(value))
        .or_else(|| extract_product_id_from(instance_id))
}

fn extract_product_id_from(value: &str) -> Option<String> {
    let uppercase = value.to_ascii_uppercase();
    let start = uppercase.find("PID_")? + 4;
    let candidate = uppercase.get(start..start + 4)?;
    candidate
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| candidate.to_owned())
}

fn looks_like_adb_interface(
    instance_id: &str,
    hardware_ids: &[String],
    friendly_name: &str,
    device_class: &str,
) -> bool {
    instance_id.to_ascii_uppercase().contains("ADB")
        || hardware_ids
            .iter()
            .any(|value| value.to_ascii_uppercase().contains("ADB"))
        || friendly_name.to_ascii_lowercase().contains("adb")
        || device_class
            .to_ascii_lowercase()
            .contains("androidusbdevice")
}

fn sanitize_text(value: &str, maximum: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(maximum)
        .collect::<String>()
        .trim()
        .to_owned()
}
