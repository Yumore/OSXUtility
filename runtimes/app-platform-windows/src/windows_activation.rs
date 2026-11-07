use app_core::windows_activation::{
    WindowsActivationCommand, WindowsActivationConfirmation, WindowsActivationProvider,
    WindowsActivationStatus, WindowsLicenseChannel, WindowsLicenseState,
};
use std::ffi::OsString;
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(120);
#[cfg(windows)]
const ACTIVATION_WMI_ENUMERATION_TIMEOUT: Duration = Duration::from_secs(15);
#[cfg(windows)]
const ACTIVATION_WMI_NEXT_WAIT: Duration = Duration::from_secs(5);
const MAX_PRODUCT_ROWS: usize = 64;
const WINDOWS_APPLICATION_ID: &str = "55c92734-d682-4d71-983e-d6ec3f16059f";
const LICENSE_QUERY: &str = "SELECT Name, ProductKeyChannel, LicenseStatus, GracePeriodRemaining, LicenseStatusReason FROM SoftwareLicensingProduct WHERE ApplicationID='55c92734-d682-4d71-983e-d6ec3f16059f'";

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsActivation;

impl WindowsActivationProvider for WindowsActivation {
    fn read_status(&self) -> Result<WindowsActivationStatus, String> {
        #[cfg(windows)]
        {
            read_windows_activation_status()
        }
        #[cfg(not(windows))]
        {
            Err("Windows 授权状态读取仅支持 Windows。".to_owned())
        }
    }

    fn open_activation_settings(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            open_activation_settings()
        }
        #[cfg(not(windows))]
        {
            Err("Windows 激活设置仅支持 Windows。".to_owned())
        }
    }

    fn prepare_activation(
        &self,
        confirmation: WindowsActivationConfirmation,
    ) -> Result<WindowsActivationCommand, String> {
        let status = self.read_status()?;
        status
            .validate_attempt(confirmation)
            .map_err(str::to_owned)?;
        #[cfg(windows)]
        {
            activation_command()
        }
        #[cfg(not(windows))]
        {
            Err("Windows 激活命令仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Debug)]
struct ProductRecord {
    name: String,
    channel: WindowsLicenseChannel,
    state: WindowsLicenseState,
    grace_period_minutes: Option<u32>,
    license_status_reason: Option<u32>,
}

#[cfg(windows)]
fn read_windows_activation_status() -> Result<WindowsActivationStatus, String> {
    let records = query_windows_products()?;
    let record_count = records.len();
    let record = records
        .into_iter()
        .max_by_key(|record| {
            (
                matches!(record.state, WindowsLicenseState::Licensed),
                record.channel.is_known(),
                record.grace_period_minutes.unwrap_or_default() > 0,
            )
        })
        .ok_or_else(|| "Windows Software Licensing WMI 未返回产品状态记录。".to_owned())?;
    let has_installed_license =
        record.channel.is_known() && !matches!(record.state, WindowsLicenseState::Unlicensed);
    let diagnostic_message = (record_count > 1)
        .then(|| "WMI 返回多个 Windows 许可产品记录；已优先显示处于已授权状态的记录。".to_owned());
    Ok(WindowsActivationStatus {
        edition: normalize_edition(&record.name),
        organization_managed_hint: record.channel.requires_organization_confirmation(),
        channel: record.channel,
        license_state: record.state,
        grace_period_minutes: record.grace_period_minutes,
        license_status_reason: record.license_status_reason,
        has_installed_license,
        diagnostic_message,
    })
}

#[cfg(windows)]
fn query_windows_products() -> Result<Vec<ProductRecord>, String> {
    use windows::core::{BSTR, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
        WBEM_S_FALSE, WBEM_S_NO_ERROR, WBEM_S_TIMEDOUT,
    };

    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    const NAMESPACE: &str = "ROOT\\cimv2";

    debug_assert!(LICENSE_QUERY.contains(WINDOWS_APPLICATION_ID));
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化授权状态 WMI 失败：{error}"))?;
    let _com_apartment = ComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建授权状态 WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接授权状态 WMI 命名空间失败：{error}"))?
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
        .map_err(|error| format!("设置授权状态 WMI 权限失败：{error}"))?;
    }
    let enumerator: IEnumWbemClassObject = unsafe {
        services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(LICENSE_QUERY),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|error| format!("执行授权状态 WMI 查询失败：{error}"))?
    };
    let mut records = Vec::new();
    let enumeration_started = Instant::now();
    loop {
        let remaining =
            ACTIVATION_WMI_ENUMERATION_TIMEOUT.saturating_sub(enumeration_started.elapsed());
        if remaining.is_zero() {
            return Err("读取授权状态 WMI 结果超过 15 秒。许可状态未知。".to_owned());
        }
        let wait = remaining.min(ACTIVATION_WMI_NEXT_WAIT);
        let wait_milliseconds = wait.as_millis().clamp(1, i32::MAX as u128) as i32;
        let mut objects = [None];
        let mut returned = 0u32;
        let status = unsafe { enumerator.Next(wait_milliseconds, &mut objects, &mut returned) };
        ensure_activation_wmi_enumeration_within_deadline(&enumeration_started)?;
        let next_kind = if status.0 == WBEM_S_NO_ERROR.0 {
            WmiNextKind::ObjectAvailable
        } else if status.0 == WBEM_S_TIMEDOUT.0 {
            WmiNextKind::TimedOut
        } else if status.0 == WBEM_S_FALSE.0 {
            WmiNextKind::EndOfEnumeration
        } else {
            return Err(format!(
                "读取授权状态 WMI 结果失败（HRESULT 0x{:08X}）。",
                status.0 as u32
            ));
        };
        let action = classify_wmi_next(next_kind, returned)?;
        if matches!(action, WmiNextAction::Complete) {
            break;
        }
        if matches!(
            action,
            WmiNextAction::ProcessAndContinue | WmiNextAction::ProcessAndComplete
        ) {
            if records.len() >= MAX_PRODUCT_ROWS {
                return Err("授权状态 WMI 返回记录超过安全上限。".to_owned());
            }
            let Some(object) = objects[0].take() else {
                return Err("授权状态 WMI 报告返回对象，但对象为空。".to_owned());
            };
            let name = read_optional_string(&object, "Name")?.unwrap_or_default();
            let channel = WindowsLicenseChannel::from_wmi(
                read_optional_string(&object, "ProductKeyChannel")?.as_deref(),
            );
            let state = WindowsLicenseState::from_wmi(
                read_u32(&object, "LicenseStatus")?
                    .ok_or_else(|| "授权状态 WMI 未返回 LicenseStatus。".to_owned())?,
            );
            let grace_period_minutes = read_u32(&object, "GracePeriodRemaining")?;
            let license_status_reason = read_u32_bits(&object, "LicenseStatusReason")?;
            ensure_activation_wmi_enumeration_within_deadline(&enumeration_started)?;
            records.push(ProductRecord {
                name,
                channel,
                state,
                grace_period_minutes,
                license_status_reason,
            });
            if matches!(action, WmiNextAction::ProcessAndComplete) {
                break;
            }
        }
    }
    ensure_activation_wmi_enumeration_within_deadline(&enumeration_started)?;
    Ok(records)
}

#[cfg(windows)]
fn ensure_activation_wmi_enumeration_within_deadline(started: &Instant) -> Result<(), String> {
    if started.elapsed() >= ACTIVATION_WMI_ENUMERATION_TIMEOUT {
        Err("读取授权状态 WMI 结果超过 15 秒。许可状态未知。".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WmiNextKind {
    ObjectAvailable,
    TimedOut,
    EndOfEnumeration,
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WmiNextAction {
    Continue,
    Complete,
    ProcessAndContinue,
    ProcessAndComplete,
}

#[cfg(any(windows, test))]
fn classify_wmi_next(kind: WmiNextKind, returned: u32) -> Result<WmiNextAction, String> {
    match (kind, returned) {
        (WmiNextKind::ObjectAvailable, 1) => Ok(WmiNextAction::ProcessAndContinue),
        (WmiNextKind::TimedOut, 0) => Ok(WmiNextAction::Continue),
        (WmiNextKind::EndOfEnumeration, 0) => Ok(WmiNextAction::Complete),
        (WmiNextKind::EndOfEnumeration, 1) => Ok(WmiNextAction::ProcessAndComplete),
        _ => Err("授权状态 WMI 返回了不一致的枚举状态。许可状态未知。".to_owned()),
    }
}

#[cfg(windows)]
fn read_variant(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<VariantGuard, String> {
    use windows::core::PCWSTR;
    let property = property
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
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
            .map_err(|error| format!("读取 SoftwareLicensingProduct 属性失败：{error}"))?;
    }
    Ok(value)
}

#[cfg(windows)]
fn read_optional_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<String>, String> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};
    let value = read_variant(object, property)?;
    unsafe {
        match value.0.Anonymous.Anonymous.vt {
            VT_NULL | VT_EMPTY => Ok(None),
            VT_BSTR => Ok(Some(
                value.0.Anonymous.Anonymous.Anonymous.bstrVal.to_string(),
            )),
            _ => Err(format!("授权状态 WMI 属性 {property} 类型异常。")),
        }
    }
}

#[cfg(windows)]
fn read_u32(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<u32>, String> {
    use windows::Win32::System::Com::{VT_EMPTY, VT_I4, VT_NULL, VT_UI4};
    let value = read_variant(object, property)?;
    unsafe {
        match value.0.Anonymous.Anonymous.vt {
            VT_NULL | VT_EMPTY => Ok(None),
            VT_UI4 => Ok(Some(value.0.Anonymous.Anonymous.Anonymous.ulVal)),
            VT_I4 => Ok(u32::try_from(value.0.Anonymous.Anonymous.Anonymous.lVal).ok()),
            _ => Err(format!("授权状态 WMI 属性 {property} 类型异常。")),
        }
    }
}

#[cfg(windows)]
fn read_u32_bits(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> Result<Option<u32>, String> {
    use windows::Win32::System::Com::{VT_EMPTY, VT_I4, VT_NULL, VT_UI4};
    let value = read_variant(object, property)?;
    unsafe {
        match value.0.Anonymous.Anonymous.vt {
            VT_NULL | VT_EMPTY => Ok(None),
            VT_UI4 => Ok(Some(value.0.Anonymous.Anonymous.Anonymous.ulVal)),
            // WMI may expose this CIM_UINT32 as VT_I4. Preserve HRESULT/NTSTATUS high bits.
            VT_I4 => Ok(Some(i4_as_u32_bits(
                value.0.Anonymous.Anonymous.Anonymous.lVal,
            ))),
            _ => Err(format!("授权状态 WMI 属性 {property} 类型异常。")),
        }
    }
}

#[cfg(any(windows, test))]
fn i4_as_u32_bits(value: i32) -> u32 {
    value as u32
}

#[cfg(windows)]
fn normalize_edition(value: &str) -> String {
    let mut edition = value
        .replace("Windows(R),", "")
        .replace("Windows(R)", "")
        .replace("edition", "")
        .replace("Edition", "");
    edition.retain(|character| !character.is_control());
    let edition = edition.trim();
    if edition.is_empty() {
        "无法识别".to_owned()
    } else {
        edition.chars().take(120).collect()
    }
}

#[cfg(windows)]
fn activation_command() -> Result<WindowsActivationCommand, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(format!(
            "读取 Windows 系统目录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let system_directory = std::path::PathBuf::from(OsString::from_wide(&buffer[..length]));
    let cscript = system_directory.join("cscript.exe");
    let slmgr = system_directory.join("slmgr.vbs");
    if !cscript.is_file() || !slmgr.is_file() {
        return Err("Windows 系统目录中缺少 cscript.exe 或 slmgr.vbs。".to_owned());
    }
    Ok(WindowsActivationCommand {
        executable: cscript,
        arguments: vec![
            OsString::from("//nologo"),
            slmgr.into_os_string(),
            OsString::from("/ato"),
        ],
        timeout: ACTIVATION_TIMEOUT,
    })
}

#[cfg(windows)]
fn open_activation_settings() -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb = "open"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let uri = "ms-settings:activation"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(uri.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "无法打开 Windows 激活设置（ShellExecuteW 返回值 {}）。",
            result.0 as isize
        ))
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
struct ComApartment;

#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use super::{classify_wmi_next, i4_as_u32_bits, WmiNextAction, WmiNextKind};

    #[test]
    fn wmi_timeout_is_not_treated_as_end_of_enumeration() {
        assert_eq!(
            classify_wmi_next(WmiNextKind::TimedOut, 0),
            Ok(WmiNextAction::Continue)
        );
    }

    #[test]
    fn wmi_end_of_enumeration_processes_a_final_returned_object() {
        assert_eq!(
            classify_wmi_next(WmiNextKind::EndOfEnumeration, 1),
            Ok(WmiNextAction::ProcessAndComplete)
        );
        assert_eq!(
            classify_wmi_next(WmiNextKind::EndOfEnumeration, 0),
            Ok(WmiNextAction::Complete)
        );
    }

    #[test]
    fn wmi_next_rejects_inconsistent_status_and_object_counts() {
        assert!(classify_wmi_next(WmiNextKind::ObjectAvailable, 0).is_err());
        assert!(classify_wmi_next(WmiNextKind::TimedOut, 1).is_err());
        assert!(classify_wmi_next(WmiNextKind::EndOfEnumeration, 2).is_err());
    }

    #[test]
    fn signed_variant_preserves_license_reason_high_bits() {
        let raw = 0xC004_F123u32;
        let signed = i32::from_ne_bytes(raw.to_ne_bytes());
        assert!(signed < 0);
        assert_eq!(i4_as_u32_bits(signed), raw);
    }
}
