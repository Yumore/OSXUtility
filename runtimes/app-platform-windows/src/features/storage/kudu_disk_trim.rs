use app_core::kudu_disk_maintenance::{TrimProgress, TrimProgressPhase};
use std::time::{Duration, Instant};
use windows::core::{BSTR, PCWSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOLE_AUTHENTICATION_CAPABILITIES, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE, VARIANT, VT_BOOL, VT_BSTR, VT_EMPTY, VT_I2, VT_I4, VT_NULL,
    VT_UI2, VT_UI4,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IWbemCallResult, IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_S_NO_ERROR, WBEM_S_TIMEDOUT,
};

const STORAGE_NAMESPACE: &str = "ROOT\\Microsoft\\Windows\\Storage";
const SOFT_TIMEOUT_WARNING_INTERVAL: Duration = Duration::from_secs(30);
const CALL_STATUS_WAIT_MS: i32 = 1_000;
const MAX_EXTENDED_STATUS_CHARS: usize = 16 * 1024;

pub(super) struct ReTrimOutcome {
    pub return_code: u32,
    pub summary: String,
    pub log: String,
}

pub(super) fn run_retrim(
    volume_object_path: &str,
    soft_timeout: Duration,
    progress: &dyn Fn(TrimProgress),
    drive_id: &str,
) -> Result<ReTrimOutcome, String> {
    if volume_object_path.trim().is_empty() {
        return Err("The storage volume has no WMI object path; ReTrim was not run.".to_owned());
    }
    const LOCATOR_CLSID: windows::core::GUID =
        windows::core::GUID::from_u128(0x4590f811_1d3a_11d0_891f_00aa004b2e24);

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Storage WMI 失败：{error}"))?;
    let _apartment = StorageComApartment;
    let locator: IWbemLocator = unsafe {
        CoCreateInstance(&LOCATOR_CLSID, None, CLSCTX_INPROC_SERVER)
            .map_err(|error| format!("创建 Windows Storage WMI 定位器失败：{error}"))?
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
    .map_err(|error| format!("设置 Windows Storage WMI 代理安全级别失败：{error}"))?;

    let input = create_retrim_input(&services)?;
    let mut call_result: Option<IWbemCallResult> = None;
    unsafe {
        services
            .ExecMethod(
                &BSTR::from(volume_object_path),
                &BSTR::from("Optimize"),
                WBEM_FLAG_RETURN_IMMEDIATELY.0,
                None,
                Some(&input),
                None,
                Some(&mut call_result),
            )
            .map_err(|error| format!("提交 Windows Storage ReTrim 失败：{error}"))?;
    }
    let call_result =
        call_result.ok_or_else(|| "Windows Storage WMI 没有返回 ReTrim 调用状态。".to_owned())?;
    let started = Instant::now();
    progress(TrimProgress {
        drive_id: drive_id.to_owned(),
        phase: TrimProgressPhase::Running,
        percent: -1,
        message: "Windows 存储服务正在执行 ReTrim；系统没有提供百分比进度。".to_owned(),
    });
    let mut next_warning = soft_timeout;

    loop {
        let elapsed = started.elapsed();
        if elapsed >= next_warning {
            progress(TrimProgress {
                drive_id: drive_id.to_owned(),
                phase: TrimProgressPhase::Running,
                percent: -1,
                message: format!(
                    "ReTrim 已等待超过 {} 分钟，仍在等待系统存储服务返回；结果未确认，请勿重复启动。",
                    elapsed.as_secs() / 60
                ),
            });
            next_warning = elapsed.saturating_add(SOFT_TIMEOUT_WARNING_INTERVAL);
        }

        let mut operation_status = 0;
        // Preserve the HRESULT so WBEM_S_TIMEDOUT is distinct from the final
        // operation status returned through plStatus.
        let call_status = unsafe {
            (windows::core::Interface::vtable(&call_result).GetCallStatus)(
                windows::core::Interface::as_raw(&call_result),
                CALL_STATUS_WAIT_MS,
                &mut operation_status,
            )
        };
        if call_status.0 == WBEM_S_TIMEDOUT.0 {
            continue;
        }
        if call_status.0 != WBEM_S_NO_ERROR.0 {
            return Err(format!(
                "无法确认 Windows Storage ReTrim 的执行状态（HRESULT 0x{:08X}）；结果未知，请勿立即重复启动。",
                call_status.0 as u32
            ));
        }
        if operation_status != WBEM_S_NO_ERROR.0 {
            return Err(format!(
                "Windows Storage ReTrim 调用以 HRESULT 0x{:08X} 结束。",
                operation_status as u32
            ));
        }
        break;
    }

    let output = unsafe { call_result.GetResultObject(0) }
        .map_err(|error| format!("ReTrim 已结束，但读取 Storage provider 结果失败：{error}"))?;
    let return_code = read_u32(&output, "ReturnValue")
        .ok_or_else(|| "ReTrim 已结束，但 Storage provider 未返回有效 ReturnValue。".to_owned())?;
    let extended_status = read_string(&output, "ExtendedStatus");
    let log = extended_status
        .filter(|status| !status.trim().is_empty())
        .map(|status| {
            let bounded = status
                .chars()
                .take(MAX_EXTENDED_STATUS_CHARS)
                .collect::<String>();
            format!("Windows Storage extended status: {bounded}")
        })
        .unwrap_or_default();

    Ok(ReTrimOutcome {
        return_code,
        summary: summarize_return_code(return_code),
        log,
    })
}

fn create_retrim_input(services: &IWbemServices) -> Result<IWbemClassObject, String> {
    let mut class_object = None;
    unsafe {
        services
            .GetObject(
                &BSTR::from("MSFT_Volume"),
                0,
                None,
                Some(&mut class_object),
                None,
            )
            .map_err(|error| format!("读取 MSFT_Volume 方法定义失败：{error}"))?;
    }
    let class_object =
        class_object.ok_or_else(|| "Windows Storage 未返回 MSFT_Volume 类定义。".to_owned())?;
    let method_name = wide("Optimize");
    let mut input_signature = None;
    let mut output_signature = None;
    unsafe {
        class_object
            .GetMethod(
                PCWSTR::from_raw(method_name.as_ptr()),
                0,
                &mut input_signature,
                &mut output_signature,
            )
            .map_err(|error| format!("读取 MSFT_Volume.Optimize 参数失败：{error}"))?;
    }
    let input = unsafe {
        input_signature
            .ok_or_else(|| "MSFT_Volume.Optimize 没有输入参数定义。".to_owned())?
            .SpawnInstance(0)
            .map_err(|error| format!("创建 MSFT_Volume.Optimize 输入失败：{error}"))?
    };
    set_boolean(&input, "ReTrim", true)?;
    set_boolean(&input, "Analyze", false)?;
    set_boolean(&input, "Defrag", false)?;
    set_boolean(&input, "SlabConsolidate", false)?;
    set_boolean(&input, "TierOptimize", false)?;
    Ok(input)
}

fn set_boolean(object: &IWbemClassObject, name: &str, value: bool) -> Result<(), String> {
    let property_name = wide(name);
    let mut variant = VariantGuard::default();
    unsafe {
        let value_union = &mut variant.0.Anonymous.Anonymous;
        value_union.vt = VT_BOOL;
        value_union.Anonymous.boolVal = VARIANT_BOOL(if value { -1 } else { 0 });
        object
            .Put(PCWSTR::from_raw(property_name.as_ptr()), 0, &variant.0, 0)
            .map_err(|error| format!("设置 ReTrim 参数 {name} 失败：{error}"))?;
    }
    Ok(())
}

fn read_string(object: &IWbemClassObject, property: &str) -> Option<String> {
    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL || value.vt != VT_BSTR {
            return None;
        }
        let text = value.Anonymous.bstrVal.to_string();
        (!text.is_empty()).then_some(text)
    }
}

fn read_u32(object: &IWbemClassObject, property: &str) -> Option<u32> {
    let value = get_property(object, property)?;
    unsafe {
        let value = &value.0.Anonymous.Anonymous;
        if value.vt == VT_EMPTY || value.vt == VT_NULL {
            return None;
        }
        if value.vt == VT_BSTR {
            return value.Anonymous.bstrVal.to_string().parse().ok();
        }
        if value.vt == VT_I2 {
            return u32::try_from(value.Anonymous.iVal).ok();
        }
        if value.vt == VT_UI2 {
            return Some(u32::from(value.Anonymous.uiVal));
        }
        if value.vt == VT_I4 {
            return u32::try_from(value.Anonymous.lVal).ok();
        }
        if value.vt == VT_UI4 {
            Some(value.Anonymous.ulVal)
        } else {
            None
        }
    }
}

fn get_property(object: &IWbemClassObject, property: &str) -> Option<VariantGuard> {
    let property_name = wide(property);
    let mut value = VariantGuard::default();
    unsafe {
        object
            .Get(
                PCWSTR::from_raw(property_name.as_ptr()),
                0,
                &mut value.0,
                None,
                None,
            )
            .ok()?;
    }
    Some(value)
}

fn summarize_return_code(code: u32) -> String {
    let explanation = match code {
        0 => "ReTrim completed successfully.",
        1 => "The storage provider does not support ReTrim for this volume.",
        2 => "The storage provider returned an unspecified error.",
        3 => "The storage provider timed out before ReTrim completed.",
        4 => "The storage provider reported that ReTrim failed.",
        5 => "The storage provider rejected the ReTrim parameters.",
        7 => "The storage provider does not support this x86-on-x64 operation.",
        _ => "The storage provider returned an unknown ReTrim status.",
    };
    explanation.to_owned()
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[derive(Default)]
struct VariantGuard(VARIANT);

impl Drop for VariantGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Ole::VariantClear(&mut self.0) };
    }
}

struct StorageComApartment;

impl Drop for StorageComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}
