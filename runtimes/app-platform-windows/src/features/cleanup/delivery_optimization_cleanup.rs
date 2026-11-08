use app_core::cancellation::CancellationToken;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{implement, Error, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::UI::LegacyWindowsEnvironmentFeatures::{
    IEmptyVolumeCache2, IEmptyVolumeCacheCallBack, IEmptyVolumeCacheCallBack_Impl,
};

const VOLUME_CACHES_KEY: &str =
    "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VolumeCaches";
const HANDLER_KEY: &str = "Delivery Optimization Files";
const HANDLER_CLSID: GUID = GUID::from_u128(0x4057c1ad_a51f_40bb_b960_22888ceb9812);
const HANDLER_CLSID_TEXT: &str = "{4057C1AD-A51F-40BB-B960-22888CEB9812}";
const E_ABORT: HRESULT = HRESULT(0x80004004_u32 as i32);
const HANDLER_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DeliveryOptimizationCleanupResult {
    pub space_available: u64,
    pub space_freed: u64,
    pub cancelled: bool,
    pub timed_out: bool,
}

struct ComApartment;

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct RegistryKey(HKEY);

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

struct ReturnedTaskMemory([PWSTR; 3]);

impl Drop for ReturnedTaskMemory {
    fn drop(&mut self) {
        for pointer in self.0 {
            if !pointer.0.is_null() {
                unsafe { CoTaskMemFree(Some(pointer.0.cast())) };
            }
        }
    }
}

#[implement(IEmptyVolumeCacheCallBack)]
struct DeliveryOptimizationCallback {
    cancellation: CancellationToken,
    space_freed: Arc<AtomicU64>,
    timed_out: Arc<std::sync::atomic::AtomicBool>,
    started: Instant,
}

impl DeliveryOptimizationCallback {
    fn should_abort(&self) -> bool {
        if self.cancellation.is_cancelled() {
            return true;
        }
        if self.started.elapsed() >= HANDLER_TIMEOUT {
            self.timed_out.store(true, Ordering::Release);
            return true;
        }
        false
    }
}

#[allow(non_snake_case)]
impl IEmptyVolumeCacheCallBack_Impl for DeliveryOptimizationCallback {
    fn ScanProgress(
        &self,
        _space_used: u64,
        _flags: u32,
        _status: &PCWSTR,
    ) -> windows::core::Result<()> {
        if self.should_abort() {
            Err(E_ABORT.into())
        } else {
            Ok(())
        }
    }

    fn PurgeProgress(
        &self,
        space_freed: u64,
        _space_to_free: u64,
        _flags: u32,
        _status: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.space_freed.store(space_freed, Ordering::Release);
        if self.should_abort() {
            Err(E_ABORT.into())
        } else {
            Ok(())
        }
    }
}

pub fn clean_delivery_optimization_cache(
    cancellation: &CancellationToken,
) -> Result<DeliveryOptimizationCleanupResult, String> {
    if cancellation.is_cancelled() {
        return Ok(DeliveryOptimizationCleanupResult {
            cancelled: true,
            ..DeliveryOptimizationCleanupResult::default()
        });
    }

    verify_system_handler_registration()?;
    let root_key = open_volume_caches_key()?;
    let volume = system_drive()?;
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format_com_error("初始化磁盘清理 COM apartment", error))?;
    let _apartment = ComApartment;

    let handler: IEmptyVolumeCache2 = unsafe {
        CoCreateInstance(&HANDLER_CLSID, None, CLSCTX_INPROC_SERVER).map_err(|error| {
            format_com_error("创建 Windows Delivery Optimization 清理处理器", error)
        })?
    };

    let key_name = wide(HANDLER_KEY);
    let volume = wide(&volume);
    let mut display_name = PWSTR::from_raw(std::ptr::null_mut());
    let mut description = PWSTR::from_raw(std::ptr::null_mut());
    let mut button_text = PWSTR::from_raw(std::ptr::null_mut());
    let mut flags = Default::default();
    let initialize = unsafe {
        handler.InitializeEx(
            root_key.0,
            PCWSTR::from_raw(volume.as_ptr()),
            PCWSTR::from_raw(key_name.as_ptr()),
            &mut display_name,
            &mut description,
            &mut button_text,
            &mut flags,
        )
    };
    let _returned_strings = ReturnedTaskMemory([display_name, description, button_text]);
    initialize
        .map_err(|error| format_com_error("初始化 Delivery Optimization 清理处理器", error))?;

    let callback_space_freed = Arc::new(AtomicU64::new(0));
    let callback_timed_out = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let callback: IEmptyVolumeCacheCallBack = DeliveryOptimizationCallback {
        cancellation: cancellation.clone(),
        space_freed: callback_space_freed.clone(),
        timed_out: callback_timed_out.clone(),
        started: Instant::now(),
    }
    .into();

    let operation = run_handler(
        &handler,
        &callback,
        cancellation,
        &callback_space_freed,
        &callback_timed_out,
    );
    let deactivate = unsafe { handler.Deactivate() };
    match (operation, deactivate) {
        (Ok(result), Ok(_)) => Ok(result),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(format_com_error(
            "关闭 Delivery Optimization 清理处理器",
            error,
        )),
    }
}

fn run_handler(
    handler: &IEmptyVolumeCache2,
    callback: &IEmptyVolumeCacheCallBack,
    cancellation: &CancellationToken,
    callback_space_freed: &AtomicU64,
    callback_timed_out: &std::sync::atomic::AtomicBool,
) -> Result<DeliveryOptimizationCleanupResult, String> {
    if cancellation.is_cancelled() {
        return Ok(DeliveryOptimizationCleanupResult {
            cancelled: true,
            ..DeliveryOptimizationCleanupResult::default()
        });
    }

    let mut space_available = 0_u64;
    if let Err(error) = unsafe { handler.GetSpaceUsed(&mut space_available, callback) } {
        if cancellation.is_cancelled() {
            return Ok(DeliveryOptimizationCleanupResult {
                cancelled: true,
                ..DeliveryOptimizationCleanupResult::default()
            });
        }
        if callback_timed_out.load(Ordering::Acquire) {
            return Ok(DeliveryOptimizationCleanupResult {
                timed_out: true,
                ..DeliveryOptimizationCleanupResult::default()
            });
        }
        return Err(format_com_error(
            "扫描可清理的 Delivery Optimization 缓存",
            error,
        ));
    }
    if cancellation.is_cancelled() {
        return Ok(DeliveryOptimizationCleanupResult {
            space_available,
            cancelled: true,
            ..DeliveryOptimizationCleanupResult::default()
        });
    }
    if callback_timed_out.load(Ordering::Acquire) {
        return Ok(DeliveryOptimizationCleanupResult {
            space_available,
            timed_out: true,
            ..DeliveryOptimizationCleanupResult::default()
        });
    }
    if space_available == 0 {
        return Ok(DeliveryOptimizationCleanupResult::default());
    }

    if let Err(error) = unsafe { handler.Purge(space_available, callback) } {
        if cancellation.is_cancelled() {
            return Ok(DeliveryOptimizationCleanupResult {
                space_available,
                space_freed: callback_space_freed.load(Ordering::Acquire),
                cancelled: true,
                timed_out: false,
            });
        }
        if callback_timed_out.load(Ordering::Acquire) {
            return Ok(DeliveryOptimizationCleanupResult {
                space_available,
                space_freed: callback_space_freed.load(Ordering::Acquire),
                timed_out: true,
                cancelled: false,
            });
        }
        return Err(format_com_error("清理 Delivery Optimization 缓存", error));
    }

    Ok(DeliveryOptimizationCleanupResult {
        space_available,
        space_freed: callback_space_freed.load(Ordering::Acquire),
        cancelled: false,
        timed_out: false,
    })
}

fn verify_system_handler_registration() -> Result<(), String> {
    let key = format!("{VOLUME_CACHES_KEY}\\{HANDLER_KEY}");
    let clsid = read_registry_string(HKEY_LOCAL_MACHINE, &key, None)?;
    if !clsid.trim().eq_ignore_ascii_case(HANDLER_CLSID_TEXT) {
        return Err(
            "Windows Delivery Optimization 清理处理器 CLSID 与受支持的系统处理器不匹配。"
                .to_owned(),
        );
    }

    let class_key = format!("SOFTWARE\\Classes\\CLSID\\{HANDLER_CLSID_TEXT}");
    match open_registry_key(HKEY_CURRENT_USER, &class_key) {
        Ok(_) => {
            return Err("检测到当前用户级清理处理器注册，已失败关闭。".to_owned());
        }
        Err(RegistryOpenError::NotFound) => {}
        Err(RegistryOpenError::Other(code)) => {
            return Err(format!(
                "无法核验当前用户级清理处理器注册（错误码 {code}）。"
            ));
        }
    }

    let server = read_registry_string(
        HKEY_LOCAL_MACHINE,
        &format!("{class_key}\\InprocServer32"),
        None,
    )?;
    let expected = system_directory()?.join("domgmt.dll");
    let actual = PathBuf::from(server.trim());
    if !actual.is_absolute() {
        return Err("Delivery Optimization 清理处理器不是由绝对系统路径加载。".to_owned());
    }
    let expected = expected
        .canonicalize()
        .map_err(|_| "Windows 系统目录中缺少 domgmt.dll。".to_owned())?;
    let actual = actual
        .canonicalize()
        .map_err(|_| "Delivery Optimization 清理处理器 DLL 路径无效。".to_owned())?;
    if !actual
        .as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&expected.as_os_str().to_string_lossy())
    {
        return Err("Delivery Optimization 清理处理器 DLL 不在 Windows 系统目录中。".to_owned());
    }
    Ok(())
}

fn open_volume_caches_key() -> Result<RegistryKey, String> {
    let path = wide(VOLUME_CACHES_KEY);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(path.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 != 0 {
        return Err(format!(
            "打开 Windows 磁盘清理处理器注册表失败（错误码 {}）。",
            status.0
        ));
    }
    Ok(RegistryKey(key))
}

enum RegistryOpenError {
    NotFound,
    Other(u32),
}

fn open_registry_key(hive: HKEY, path: &str) -> Result<RegistryKey, RegistryOpenError> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::RegOpenKeyExW;

    let path = wide(path);
    let mut key = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(hive, PCWSTR::from_raw(path.as_ptr()), 0, KEY_READ, &mut key) };
    if status.0 == ERROR_FILE_NOT_FOUND.0 || status.0 == ERROR_PATH_NOT_FOUND.0 {
        Err(RegistryOpenError::NotFound)
    } else if status.0 != 0 {
        Err(RegistryOpenError::Other(status.0 as u32))
    } else {
        Ok(RegistryKey(key))
    }
}

fn read_registry_string(
    hive: HKEY,
    subkey: &str,
    value_name: Option<&str>,
) -> Result<String, String> {
    use windows::Win32::System::Registry::RegGetValueW;

    let subkey = wide(subkey);
    let value_name = value_name.map(wide);
    let value_name = value_name
        .as_ref()
        .map(|value| PCWSTR::from_raw(value.as_ptr()))
        .unwrap_or_else(PCWSTR::null);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut byte_count = 0_u32;
    let status = unsafe {
        RegGetValueW(
            hive,
            PCWSTR::from_raw(subkey.as_ptr()),
            value_name,
            flags,
            None,
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 || byte_count == 0 || byte_count > 64 * 1024 {
        return Err(format!(
            "读取 Windows 清理处理器注册值失败（错误码 {}）。",
            status.0
        ));
    }
    let mut buffer = vec![0_u16; (byte_count as usize).div_ceil(std::mem::size_of::<u16>())];
    let mut actual_byte_count = byte_count;
    let status = unsafe {
        RegGetValueW(
            hive,
            PCWSTR::from_raw(subkey.as_ptr()),
            value_name,
            flags,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut actual_byte_count),
        )
    };
    if status.0 != 0 || actual_byte_count as usize > buffer.len() * std::mem::size_of::<u16>() {
        return Err(format!(
            "读取 Windows 清理处理器注册值失败（错误码 {}）。",
            status.0
        ));
    }
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16(&buffer[..length])
        .map_err(|_| "Windows 清理处理器注册值不是有效的 UTF-16 字符串。".to_owned())
}

fn system_directory() -> Result<PathBuf, String> {
    let mut buffer = vec![0_u16; 512];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 {
        return Err("读取 Windows 系统目录失败。".to_owned());
    }
    if length >= buffer.len() {
        buffer.resize(length + 1, 0);
        let second_length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
        if second_length == 0 || second_length >= buffer.len() {
            return Err("读取 Windows 系统目录失败。".to_owned());
        }
        buffer.truncate(second_length);
    } else {
        buffer.truncate(length);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer)))
}

fn system_drive() -> Result<String, String> {
    let drive = std::env::var("SystemDrive")
        .map_err(|_| "无法确定 Windows 系统卷，未运行缓存清理。".to_owned())?;
    let bytes = drive.as_bytes();
    if bytes.len() != 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return Err("Windows 系统卷标识格式无效，未运行缓存清理。".to_owned());
    }
    Ok(drive)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn format_com_error(context: &str, error: Error) -> String {
    format!(
        "{context}失败（HRESULT 0x{:08X}）：{error}",
        error.code().0 as u32
    )
}
