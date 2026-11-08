use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::core::{BSTR, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemCallResult, IWbemClassObject, IWbemLocator, IWbemServices,
    WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
    WBEM_S_FALSE, WBEM_S_NO_ERROR, WBEM_S_TIMEDOUT,
};

const NAMESPACE: &str = "ROOT\\CIMV2\\Security\\MicrosoftVolumeEncryption";
const QUERY: &str = "SELECT DriveLetter FROM Win32_EncryptableVolume";
const MAX_ENUMERATED_VOLUMES: usize = 1_000;
const QUERY_BUDGET: Duration = Duration::from_secs(15);
const NEXT_WAIT_MS: i32 = 1_000;

pub(super) fn collect_protection_statuses() -> Result<HashMap<char, String>, String> {
    const LOCATOR_CLSID: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 BitLocker WMI 失败：{error}"))?;
    let _apartment = BitLockerComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&LOCATOR_CLSID, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 BitLocker WMI 定位器失败：{error}"))?
    };
    let services = unsafe {
        locator
            .ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
            .map_err(|error| format!("连接 BitLocker WMI 命名空间失败：{error}"))?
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
    .map_err(|error| format!("设置 BitLocker WMI 代理安全级别失败：{error}"))?;

    let started = Instant::now();
    let volumes = query_encryptable_volumes(&services, &started)?;
    let mut candidates = HashMap::<char, Vec<String>>::new();
    for volume in volumes {
        if started.elapsed() >= QUERY_BUDGET {
            break;
        }
        let Some(letter) = read_string(&volume, "DriveLetter")
            .and_then(|value| value.chars().find(|letter| letter.is_ascii_alphabetic()))
        else {
            continue;
        };
        let Some(path) = read_string(&volume, "__PATH") else {
            continue;
        };
        let Some(status) = query_protection_status(&services, &path, &started) else {
            continue;
        };
        candidates
            .entry(letter.to_ascii_uppercase())
            .or_default()
            .push(status);
    }
    Ok(candidates
        .into_iter()
        .filter_map(|(letter, statuses)| {
            (statuses.len() == 1).then(|| (letter, statuses.into_iter().next().unwrap_or_default()))
        })
        .collect())
}

fn query_encryptable_volumes(
    services: &IWbemServices,
    started: &Instant,
) -> Result<Vec<IWbemClassObject>, String> {
    let enumerator: IEnumWbemClassObject = unsafe {
        services
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(QUERY),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .map_err(|error| format!("查询 BitLocker 加密卷失败：{error}"))?
    };
    let mut volumes = Vec::new();
    loop {
        if started.elapsed() >= QUERY_BUDGET {
            return Err("查询 BitLocker 加密卷超过 15 秒。".to_owned());
        }
        let mut batch = [None];
        let mut returned = 0;
        let status = unsafe { enumerator.Next(NEXT_WAIT_MS, &mut batch, &mut returned) };
        if status.0 == WBEM_S_TIMEDOUT.0 && returned == 0 {
            continue;
        }
        if status.0 == WBEM_S_FALSE.0 && returned == 0 {
            break;
        }
        if status.0 < 0 {
            return Err(format!("读取 BitLocker 加密卷失败：{status:?}"));
        }
        if returned != 1 || batch[0].is_none() {
            return Err("BitLocker WMI 返回了不完整的卷对象状态。".to_owned());
        }
        if let Some(volume) = batch[0].take() {
            volumes.push(volume);
        }
        if volumes.len() > MAX_ENUMERATED_VOLUMES {
            return Err("BitLocker WMI 卷对象超过安全上限。".to_owned());
        }
        if status.0 == WBEM_S_FALSE.0 {
            break;
        }
    }
    Ok(volumes)
}

fn query_protection_status(
    services: &IWbemServices,
    path: &str,
    started: &Instant,
) -> Option<String> {
    if started.elapsed() >= QUERY_BUDGET {
        return None;
    }
    let mut call_result: Option<IWbemCallResult> = None;
    unsafe {
        services
            .ExecMethod(
                &BSTR::from(path),
                &BSTR::from("GetProtectionStatus"),
                WBEM_FLAG_RETURN_IMMEDIATELY.0,
                None,
                None,
                None,
                Some(&mut call_result),
            )
            .ok()?;
    }
    let call_result = call_result?;
    loop {
        if started.elapsed() >= QUERY_BUDGET {
            return None;
        }
        let mut operation_status = 0;
        // Preserve the HRESULT so WBEM_S_TIMEDOUT cannot be mistaken for the
        // final operation status exposed by the generated convenience wrapper.
        let status = unsafe {
            (windows::core::Interface::vtable(&call_result).GetCallStatus)(
                windows::core::Interface::as_raw(&call_result),
                NEXT_WAIT_MS,
                &mut operation_status,
            )
        };
        if status.0 == WBEM_S_TIMEDOUT.0 {
            continue;
        }
        if status.0 != WBEM_S_NO_ERROR.0 || operation_status != WBEM_S_NO_ERROR.0 {
            return None;
        }
        break;
    }
    let output = unsafe { call_result.GetResultObject(0).ok()? };
    if read_u32(&output, "ReturnValue")? != 0 {
        return None;
    }
    match read_u32(&output, "ProtectionStatus")? {
        0 => Some("Off".to_owned()),
        1 => Some("On".to_owned()),
        2 => Some("Unknown".to_owned()),
        value => Some(value.to_string()),
    }
}

fn read_string(object: &IWbemClassObject, property: &str) -> Option<String> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_NULL};

    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL || value.vt != VT_BSTR {
            return None;
        }
        let string = value.Anonymous.bstrVal.to_string();
        (!string.is_empty()).then_some(string)
    }
}

fn read_u32(object: &IWbemClassObject, property: &str) -> Option<u32> {
    use windows::Win32::System::Com::{VT_BSTR, VT_EMPTY, VT_I2, VT_I4, VT_NULL, VT_UI2, VT_UI4};

    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL {
            return None;
        }
        let number = if value.vt == VT_BSTR {
            return value.Anonymous.bstrVal.to_string().parse().ok();
        } else if value.vt == VT_I2 {
            u32::try_from(value.Anonymous.iVal).ok()?
        } else if value.vt == VT_UI2 {
            u32::from(value.Anonymous.uiVal)
        } else if value.vt == VT_I4 {
            u32::try_from(value.Anonymous.lVal).ok()?
        } else if value.vt == VT_UI4 {
            value.Anonymous.ulVal
        } else {
            return None;
        };
        Some(number)
    }
}

fn get_property(object: &IWbemClassObject, property: &str) -> Option<VariantGuard> {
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

#[derive(Default)]
struct VariantGuard(windows::Win32::System::Com::VARIANT);

impl Drop for VariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

struct BitLockerComApartment;

impl Drop for BitLockerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}
