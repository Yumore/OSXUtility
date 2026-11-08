use app_core::error::AppError;
use app_core::rootkit_detect::RootkitAuditProvider;
use windows::core::{BSTR, PCWSTR, PWSTR};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsRootkitAudit;

impl RootkitAuditProvider for WindowsRootkitAudit {
    fn toolhelp_process_ids(&self) -> Result<Vec<u32>, AppError> {
        toolhelp_process_ids()
    }

    fn cim_process_ids(&self) -> Result<Vec<u32>, AppError> {
        query_wmi(
            "ROOT\\CIMV2",
            "SELECT ProcessId FROM Win32_Process",
            |object| read_u32(object, "ProcessId"),
        )
    }

    fn services(&self) -> Result<Vec<(String, String)>, AppError> {
        query_wmi(
            "ROOT\\CIMV2",
            "SELECT Name, PathName FROM Win32_Service",
            |object| {
                Ok((
                    read_string(object, "Name")?,
                    read_string(object, "PathName")?,
                ))
            },
        )
    }

    fn startup_items(&self) -> Result<Vec<(String, String)>, AppError> {
        startup_registry_values()
    }

    fn hosts_file(&self) -> Result<Option<(String, String)>, AppError> {
        let system_root = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| AppError::new("无法读取 Windows SystemRoot。"))?;
        let path = system_root.join(r"System32\drivers\etc\hosts");
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| AppError::new(format!("读取 Hosts 文件失败：{error}")))?;
        Ok(Some((
            path.display().to_string(),
            String::from_utf8_lossy(&bytes).into_owned(),
        )))
    }

    fn running_driver_names(&self) -> Result<Vec<String>, AppError> {
        query_wmi(
            "ROOT\\CIMV2",
            "SELECT Name, PathName, State FROM Win32_SystemDriver",
            |object| {
                let state = read_string(object, "State")?;
                if state != "Running" {
                    return Ok(None);
                }
                let path = read_string(object, "PathName")?;
                Ok(Some(
                    std::path::Path::new(&path)
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ))
            },
        )
        .map(|names| names.into_iter().flatten().collect())
    }
}

#[cfg(windows)]
fn toolhelp_process_ids() -> Result<Vec<u32>, AppError> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| AppError::new(format!("创建 Toolhelp32 进程快照失败：{error}")))?;
    let _handle = HandleGuard(snapshot);
    let mut entry = new_process_entry();
    let mut ids = Vec::new();
    let first = unsafe { Process32FirstW(snapshot, &mut entry) };
    if !first.as_bool() {
        return Err(AppError::new(format!(
            "读取 Toolhelp32 进程快照失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    loop {
        ids.push(entry.th32ProcessID);
        entry = new_process_entry();
        if !unsafe { Process32NextW(snapshot, &mut entry) }.as_bool() {
            break;
        }
    }
    Ok(ids)
}

#[cfg(windows)]
fn new_process_entry() -> windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W {
    use windows::Win32::System::Diagnostics::ToolHelp::PROCESSENTRY32W;
    PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    }
}

#[cfg(not(windows))]
fn toolhelp_process_ids() -> Result<Vec<u32>, AppError> {
    Err(AppError::new("Toolhelp32 进程采集目前仅支持 Windows。"))
}

#[cfg(windows)]
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
fn startup_registry_values() -> Result<Vec<(String, String)>, AppError> {
    use windows::Win32::System::Registry::{
        RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_EXPAND_SZ, REG_SZ,
    };

    let keys = [
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
    ];
    let mut values = Vec::new();
    for (root, subkey) in keys {
        let wide = subkey
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let mut key = HKEY::default();
        let status =
            unsafe { RegOpenKeyExW(root, PCWSTR::from_raw(wide.as_ptr()), 0, KEY_READ, &mut key) };
        if status.0 == 2 {
            continue;
        }
        if status.0 != 0 {
            return Err(AppError::new(format!(
                "读取启动项注册表失败：Win32 {}。",
                status.0
            )));
        }
        let _key = RegistryKeyGuard(key);
        let mut index = 0;
        loop {
            let mut name = vec![0u16; 32768];
            let mut name_len = name.len() as u32;
            let mut kind = 0u32;
            let mut data = vec![0u8; 65536];
            let mut data_len = data.len() as u32;
            let status = unsafe {
                RegEnumValueW(
                    key,
                    index,
                    PWSTR::from_raw(name.as_mut_ptr()),
                    &mut name_len,
                    None,
                    Some(&mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&mut data_len),
                )
            };
            if status.0 == 259 {
                break;
            }
            if status.0 != 0 {
                return Err(AppError::new(format!(
                    "枚举启动项注册表失败：Win32 {}。",
                    status.0
                )));
            }
            index += 1;
            let command = if kind == REG_SZ.0 || kind == REG_EXPAND_SZ.0 {
                let chars = data[..data_len as usize]
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .take_while(|value| *value != 0)
                    .collect::<Vec<_>>();
                expand_environment(&String::from_utf16_lossy(&chars))
            } else {
                String::new()
            };
            values.push((
                String::from_utf16_lossy(&name[..name_len as usize]),
                command,
            ));
        }
    }
    Ok(values)
}

#[cfg(not(windows))]
fn startup_registry_values() -> Result<Vec<(String, String)>, AppError> {
    Err(AppError::new("启动项注册表采集目前仅支持 Windows。"))
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

fn expand_environment(value: &str) -> String {
    let mut expanded = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find('%') else {
            expanded.push_str(&remaining[start..]);
            return expanded;
        };
        let variable = &after_start[..end];
        let original = &remaining[start..start + end + 2];
        expanded.push_str(&std::env::var(variable).unwrap_or_else(|_| original.to_owned()));
        remaining = &after_start[end + 1..];
    }
    expanded.push_str(remaining);
    expanded
}

#[cfg(windows)]
fn query_wmi<T>(
    namespace: &str,
    query: &str,
    mut map: impl FnMut(&windows::Win32::System::Wmi::IWbemClassObject) -> Result<T, AppError>,
) -> Result<Vec<T>, AppError> {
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
    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| AppError::new(format!("初始化 WMI COM 失败：{error}")))?;
    let _apartment = ComApartment;
    let locator: IWbemLocator =
        unsafe { CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("创建 WMI 定位器失败：{error}")))?;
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
    .map_err(|error| AppError::new(format!("连接 WMI 命名空间失败：{error}")))?;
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
    .map_err(|error| AppError::new(format!("设置 WMI 代理安全级别失败：{error}")))?;
    let enumerator: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(|error| AppError::new(format!("执行 WMI 查询失败：{error}")))?;
    let mut rows = Vec::new();
    loop {
        let mut objects = [None];
        let mut returned = 0;
        unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) }
            .ok()
            .map_err(|error| AppError::new(format!("读取 WMI 查询结果失败：{error}")))?;
        if returned == 0 {
            break;
        }
        if let Some(object) = objects[0].take() {
            rows.push(map(&object)?);
        }
    }
    Ok(rows)
}

#[cfg(not(windows))]
fn query_wmi<T>(
    _namespace: &str,
    _query: &str,
    _map: impl FnMut(&windows::Win32::System::Wmi::IWbemClassObject) -> Result<T, AppError>,
) -> Result<Vec<T>, AppError> {
    Err(AppError::new("WMI 采集目前仅支持 Windows。"))
}

#[cfg(windows)]
fn read_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<String, AppError> {
    let value = get_property(object, property)?;
    unsafe {
        if value.0.Anonymous.Anonymous.vt == windows::Win32::System::Com::VT_NULL {
            return Ok(String::new());
        }
        if value.0.Anonymous.Anonymous.vt != windows::Win32::System::Com::VT_BSTR {
            return Err(AppError::new(format!("WMI 属性 {property} 不是字符串。")));
        }
        Ok(value.0.Anonymous.Anonymous.Anonymous.bstrVal.to_string())
    }
}

#[cfg(windows)]
fn read_u32(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<u32, AppError> {
    let value = get_property(object, property)?;
    unsafe {
        match value.0.Anonymous.Anonymous.vt {
            windows::Win32::System::Com::VT_I4 => {
                u32::try_from(value.0.Anonymous.Anonymous.Anonymous.lVal)
                    .map_err(|_| AppError::new(format!("WMI 属性 {property} 小于零。")))
            }
            windows::Win32::System::Com::VT_UI4 => Ok(value.0.Anonymous.Anonymous.Anonymous.ulVal),
            _ => Err(AppError::new(format!("WMI 属性 {property} 不是整数。"))),
        }
    }
}

#[cfg(windows)]
fn get_property(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<VariantGuard, AppError> {
    let wide = property
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut value = VariantGuard::default();
    unsafe { object.Get(PCWSTR::from_raw(wide.as_ptr()), 0, &mut value.0, None, None) }
        .map_err(|error| AppError::new(format!("读取 WMI 属性 {property} 失败：{error}")))?;
    Ok(value)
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
struct ComApartment;

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(not(windows))]
fn read_string(
    _object: &windows::Win32::System::Wmi::IWbemClassObject,
    _property: &str,
) -> Result<String, AppError> {
    Err(AppError::new("WMI 属性读取目前仅支持 Windows。"))
}

#[cfg(not(windows))]
fn read_u32(
    _object: &windows::Win32::System::Wmi::IWbemClassObject,
    _property: &str,
) -> Result<u32, AppError> {
    Err(AppError::new("WMI 属性读取目前仅支持 Windows。"))
}
