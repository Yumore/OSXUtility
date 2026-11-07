use app_core::defender_status::{DefenderStatus, DefenderStatusProvider, DefenderStatusSnapshot};
use windows::core::{BSTR, PCWSTR};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsDefenderStatus;

impl DefenderStatusProvider for WindowsDefenderStatus {
    fn collect(&self) -> DefenderStatus {
        #[cfg(windows)]
        {
            collect_windows_defender_status().unwrap_or_else(|error| DefenderStatus::Unavailable {
                reason: format!("{error}"),
            })
        }

        #[cfg(not(windows))]
        {
            DefenderStatus::Unavailable {
                reason: "Defender 状态采集目前仅支持 Windows。".to_owned(),
            }
        }
    }
}

#[cfg(windows)]
fn collect_windows_defender_status() -> windows::core::Result<DefenderStatus> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
    use windows::Win32::System::Wmi::{
        IEnumWbemClassObject, IWbemLocator, WBEM_E_NOT_FOUND, WBEM_FLAG_FORWARD_ONLY,
        WBEM_FLAG_RETURN_IMMEDIATELY,
    };

    const CLSID_WBEM_LOCATOR: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);
    const NAMESPACE: &str = "ROOT\\Microsoft\\Windows\\Defender";
    const QUERY: &str = "SELECT AMServiceEnabled, AntivirusEnabled, RealTimeProtectionEnabled, QuickScanAge, FullScanAge, AntivirusSignatureVersion FROM MSFT_MpComputerStatus";

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED)? };
    let _com_apartment = ComApartment;
    let locator: IWbemLocator =
        unsafe { CoCreateInstance(&CLSID_WBEM_LOCATOR, None, CLSCTX_INPROC_SERVER)? };
    let services = unsafe {
        locator.ConnectServer(
            &BSTR::from(NAMESPACE),
            &BSTR::new(),
            &BSTR::new(),
            &BSTR::new(),
            0,
            &BSTR::new(),
            None,
        )?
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
        )?;
    }
    let enumerator: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(QUERY),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?
    };
    let object = next_object(&enumerator)?;
    let Some(object) = object else {
        return Err(windows::core::Error::new(
            windows::core::HRESULT(WBEM_E_NOT_FOUND.0),
            "WMI 查询没有返回 Defender 状态对象".into(),
        ));
    };

    Ok(DefenderStatus::Available(DefenderStatusSnapshot {
        service_enabled: read_boolean(&object, "AMServiceEnabled")?,
        antivirus_enabled: read_boolean(&object, "AntivirusEnabled")?,
        real_time_protection_enabled: read_boolean(&object, "RealTimeProtectionEnabled")?,
        quick_scan_age_days: read_optional_i4(&object, "QuickScanAge")?,
        full_scan_age_days: read_optional_i4(&object, "FullScanAge")?,
        signature_version: read_optional_string(&object, "AntivirusSignatureVersion")?,
    }))
}

#[cfg(windows)]
fn next_object(
    enumerator: &windows::Win32::System::Wmi::IEnumWbemClassObject,
) -> windows::core::Result<Option<windows::Win32::System::Wmi::IWbemClassObject>> {
    use windows::Win32::System::Wmi::WBEM_INFINITE;
    let mut objects = [None];
    let mut returned = 0;
    let result = unsafe { enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned) };
    result.ok()?;
    Ok((returned > 0).then(|| objects[0].take()).flatten())
}

#[cfg(windows)]
fn get_variant(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> windows::core::Result<VariantGuard> {
    let wide_property = property
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut value = VariantGuard::default();
    unsafe {
        object.Get(
            PCWSTR::from_raw(wide_property.as_ptr()),
            0,
            &mut value.0,
            None,
            None,
        )?;
    }
    Ok(value)
}

#[cfg(windows)]
fn read_boolean(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> windows::core::Result<bool> {
    let value = get_variant(object, property)?;
    unsafe {
        if value.0.Anonymous.Anonymous.vt != windows::Win32::System::Com::VT_BOOL {
            return Err(wmi_type_mismatch(property));
        }
        Ok(value.0.Anonymous.Anonymous.Anonymous.boolVal.0 != 0)
    }
}

#[cfg(windows)]
fn read_optional_i4(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> windows::core::Result<Option<u32>> {
    let value = get_variant(object, property)?;
    unsafe {
        if value.0.Anonymous.Anonymous.vt == windows::Win32::System::Com::VT_NULL {
            return Ok(None);
        }
        if value.0.Anonymous.Anonymous.vt != windows::Win32::System::Com::VT_I4 {
            return Err(wmi_type_mismatch(property));
        }
        Ok(u32::try_from(value.0.Anonymous.Anonymous.Anonymous.lVal).ok())
    }
}

#[cfg(windows)]
fn read_optional_string(
    object: &windows::Win32::System::Wmi::IWbemClassObject,
    property: &str,
) -> windows::core::Result<Option<String>> {
    let value = get_variant(object, property)?;
    unsafe {
        if value.0.Anonymous.Anonymous.vt == windows::Win32::System::Com::VT_NULL {
            return Ok(None);
        }
        if value.0.Anonymous.Anonymous.vt != windows::Win32::System::Com::VT_BSTR {
            return Err(wmi_type_mismatch(property));
        }
        Ok(Some(
            value.0.Anonymous.Anonymous.Anonymous.bstrVal.to_string(),
        ))
    }
}

#[cfg(windows)]
fn wmi_type_mismatch(property: &str) -> windows::core::Error {
    use windows::Win32::System::Wmi::WBEM_E_TYPE_MISMATCH;
    windows::core::Error::new(
        windows::core::HRESULT(WBEM_E_TYPE_MISMATCH.0),
        format!("Defender WMI 属性 {property} 的数据类型不符合预期").into(),
    )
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
