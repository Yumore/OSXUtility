use app_core::error::AppError;

pub const WIN11_DEBLOAT_RESTORE_POINT_DESCRIPTION: &str =
    "Restore point created by AntiDefender Win11Debloat";

#[cfg(windows)]
pub fn create_win11_debloat_system_restore_point() -> Result<(), AppError> {
    create_system_restore_point(WIN11_DEBLOAT_RESTORE_POINT_DESCRIPTION)
}

#[cfg(windows)]
pub fn create_system_restore_point(description_text: &str) -> Result<(), AppError> {
    use std::{
        ffi::OsString,
        mem::transmute,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::PathBuf,
    };
    use windows::{
        core::{PCSTR, PCWSTR},
        Win32::{
            Foundation::{BOOL, HMODULE, RPC_E_TOO_LATE},
            System::{
                Com::{
                    CoInitializeEx, CoInitializeSecurity, COINIT_MULTITHREADED, EOAC_DISABLE_AAA,
                    EOAC_NO_CUSTOM_MARSHAL, EOLE_AUTHENTICATION_CAPABILITIES,
                    RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IDENTIFY,
                },
                LibraryLoader::{GetProcAddress, LoadLibraryW},
                SystemInformation::GetSystemDirectoryW,
            },
        },
    };

    const BEGIN_SYSTEM_CHANGE: u32 = 100;
    const END_SYSTEM_CHANGE: u32 = 101;
    const MODIFY_SETTINGS: u32 = 12;

    #[repr(C)]
    struct RestorePointInfo {
        event_type: u32,
        restore_point_type: u32,
        sequence_number: i64,
        description: [u16; 256],
    }

    #[repr(C)]
    struct StateManagerStatus {
        status: u32,
        sequence_number: i64,
    }

    type SetRestorePoint =
        unsafe extern "system" fn(*const RestorePointInfo, *mut StateManagerStatus) -> BOOL;

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.map_err(|error| {
        AppError::new(format!("初始化 System Restore COM apartment 失败：{error}"))
    })?;
    let _com_apartment = RestorePointComApartment;
    let security_result = unsafe {
        CoInitializeSecurity(
            None,
            -1,
            None,
            None,
            RPC_C_AUTHN_LEVEL_PKT_PRIVACY,
            RPC_C_IMP_LEVEL_IDENTIFY,
            None,
            EOLE_AUTHENTICATION_CAPABILITIES(EOAC_DISABLE_AAA.0 | EOAC_NO_CUSTOM_MARSHAL.0),
            None,
        )
    };
    if let Err(error) = security_result {
        if error.code().0 != RPC_E_TOO_LATE.0 {
            return Err(AppError::new(format!(
                "初始化 System Restore COM 安全设置失败：{error}"
            )));
        }
    }

    let mut system_directory = vec![0u16; 32_768];
    let directory_length = unsafe { GetSystemDirectoryW(Some(&mut system_directory)) } as usize;
    if directory_length == 0 || directory_length >= system_directory.len() {
        return Err(AppError::new(format!(
            "读取 Windows System32 路径失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let system_directory = OsString::from_wide(&system_directory[..directory_length]);
    let library_path = PathBuf::from(system_directory).join("srclient.dll");
    let library_path_wide = library_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let library: HMODULE = unsafe { LoadLibraryW(PCWSTR::from_raw(library_path_wide.as_ptr())) }
        .map_err(|error| AppError::new(format!("加载 System Restore API 失败：{error}")))?;
    let _library_guard = RestoreLibrary(library);
    let entry = unsafe { GetProcAddress(library, PCSTR(c"SRSetRestorePointW".as_ptr().cast())) }
        .ok_or_else(|| AppError::new("System Restore API 缺少 SRSetRestorePointW。"))?;
    let set_restore_point: SetRestorePoint = unsafe { transmute(entry) };

    let mut description = [0u16; 256];
    let encoded_description = description_text.encode_utf16().collect::<Vec<_>>();
    if encoded_description.len() >= description.len() {
        return Err(AppError::new("系统还原点描述超过 Windows API 限制。"));
    }
    description[..encoded_description.len()].copy_from_slice(&encoded_description);
    let mut info = RestorePointInfo {
        event_type: BEGIN_SYSTEM_CHANGE,
        restore_point_type: MODIFY_SETTINGS,
        sequence_number: 0,
        description,
    };
    let mut status = StateManagerStatus {
        status: 0,
        sequence_number: 0,
    };
    if !unsafe { set_restore_point(&info, &mut status) }.as_bool() || status.status != 0 {
        return Err(AppError::new(format!(
            "Windows 拒绝创建系统还原点（状态码 {}）。请确认系统保护已启用，且系统当前允许创建还原点。",
            status.status
        )));
    }

    info.event_type = END_SYSTEM_CHANGE;
    info.sequence_number = status.sequence_number;
    status.status = 0;
    status.sequence_number = 0;
    if !unsafe { set_restore_point(&info, &mut status) }.as_bool() || status.status != 0 {
        return Err(AppError::new(format!(
            "Windows 未能完成系统还原点（状态码 {}）。注册表方案未应用。",
            status.status
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn create_win11_debloat_system_restore_point() -> Result<(), AppError> {
    create_system_restore_point(WIN11_DEBLOAT_RESTORE_POINT_DESCRIPTION)
}

#[cfg(not(windows))]
pub fn create_system_restore_point(_description: &str) -> Result<(), AppError> {
    Err(AppError::new("创建 Windows 系统还原点目前仅支持 Windows。"))
}

#[cfg(windows)]
struct RestoreLibrary(windows::Win32::Foundation::HMODULE);

#[cfg(windows)]
impl Drop for RestoreLibrary {
    fn drop(&mut self) {
        use windows::Win32::System::LibraryLoader::FreeLibrary;
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

#[cfg(windows)]
struct RestorePointComApartment;

#[cfg(windows)]
impl Drop for RestorePointComApartment {
    fn drop(&mut self) {
        use windows::Win32::System::Com::CoUninitialize;
        unsafe {
            CoUninitialize();
        }
    }
}
