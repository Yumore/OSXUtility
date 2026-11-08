use app_core::win11_debloat_state::Win11DebloatSystemFeatureState as FeatureState;
use std::collections::BTreeMap;

const SANDBOX_FEATURE_NAME: &str = "Containers-DisposableClientVM";
const WSL_LINUX_FEATURE_NAME: &str = "Microsoft-Windows-Subsystem-Linux";
const WSL_VIRTUAL_MACHINE_FEATURE_NAME: &str = "VirtualMachinePlatform";
const OPTIONAL_FEATURE_NAMES: [&str; 3] = [
    SANDBOX_FEATURE_NAME,
    WSL_LINUX_FEATURE_NAME,
    WSL_VIRTUAL_MACHINE_FEATURE_NAME,
];

pub(crate) fn query_optional_feature_states() -> BTreeMap<String, FeatureState> {
    #[cfg(windows)]
    {
        query_optional_feature_states_windows().unwrap_or_else(unknown_all_features)
    }
    #[cfg(not(windows))]
    {
        unknown_all_features("DISM 可选功能查询仅支持 Windows。".to_owned())
    }
}

fn unknown_all_features(error: String) -> BTreeMap<String, FeatureState> {
    OPTIONAL_FEATURE_NAMES
        .into_iter()
        .map(|feature_name| {
            (
                feature_name.to_owned(),
                FeatureState::Unknown(error.clone()),
            )
        })
        .collect()
}

fn feature_state_from_dism(value: i32) -> FeatureState {
    match value {
        4 => FeatureState::Applied,
        0..=3 | 5..=7 => FeatureState::NotApplied,
        _ => FeatureState::Unknown(format!("DISM 返回未识别的可选功能状态值：{value}。")),
    }
}

#[cfg(windows)]
fn query_optional_feature_states_windows() -> Result<BTreeMap<String, FeatureState>, String> {
    use std::sync::{Mutex, MutexGuard};

    static DISM_QUERY_MUTEX: Mutex<()> = Mutex::new(());
    let _guard: MutexGuard<'_, ()> = DISM_QUERY_MUTEX
        .lock()
        .map_err(|_| "DISM 查询互斥锁已中毒。".to_owned())?;

    let api = DismApi::load()?;
    let work_directory = DismWorkDirectory::create()?;
    let work_path = work_directory
        .0
        .as_deref()
        .ok_or_else(|| "DISM 临时目录未初始化。".to_owned())?;
    let result = run_dism_feature_queries(&api, work_path);
    let cleanup = work_directory.remove();
    match (result, cleanup) {
        (Ok(states), Ok(())) => Ok(states),
        (Err(query_error), Ok(())) => Err(query_error),
        (Ok(_), Err(cleanup_error)) => Err(cleanup_error),
        (Err(query_error), Err(cleanup_error)) => Err(format!(
            "{query_error}；清理 DISM 临时数据失败：{cleanup_error}"
        )),
    }
}

#[cfg(windows)]
fn run_dism_feature_queries(
    api: &DismApi,
    work_directory: &std::path::Path,
) -> Result<BTreeMap<String, FeatureState>, String> {
    use std::{fs, os::windows::ffi::OsStrExt};

    const DISM_LOG_ERRORS_WARNINGS: i32 = 1;
    const DISM_PACKAGE_NONE: i32 = 0;
    const DISM_ONLINE_IMAGE: &str = "DISM_{53BFAE52-B167-4E2F-A258-0A37B57FF845}";

    let log_path = work_directory.join("dism-feature-state.log");
    let scratch_directory = work_directory.join("scratch");
    fs::create_dir(&scratch_directory)
        .map_err(|error| format!("创建 DISM scratch 子目录失败：{error}"))?;
    let log_path_wide = log_path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let scratch_path_wide = scratch_directory
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let initialize_hr = unsafe {
        (api.initialize)(
            DISM_LOG_ERRORS_WARNINGS,
            log_path_wide.as_ptr(),
            scratch_path_wide.as_ptr(),
        )
    };
    ensure_dism_success("DismInitialize", initialize_hr)?;

    let online_image = DISM_ONLINE_IMAGE
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut session = 0u32;
    let open_hr = unsafe {
        (api.open_session)(
            online_image.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            &mut session,
        )
    };
    if open_hr < 0 {
        let shutdown_hr = unsafe { (api.shutdown)() };
        return Err(merge_dism_lifecycle_errors(
            dism_hresult("DismOpenSession", open_hr),
            None,
            shutdown_hr,
        ));
    }

    let mut states = BTreeMap::new();
    for feature_name in OPTIONAL_FEATURE_NAMES {
        let feature_name_wide = feature_name
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let mut feature_info = std::ptr::null_mut::<DismFeatureInfo>();
        let query_hr = unsafe {
            (api.get_feature_info)(
                session,
                feature_name_wide.as_ptr(),
                std::ptr::null(),
                DISM_PACKAGE_NONE,
                &mut feature_info,
            )
        };
        let query_result = if query_hr < 0 {
            Err(dism_hresult("DismGetFeatureInfo", query_hr))
        } else if feature_info.is_null() {
            Err("DismGetFeatureInfo 成功但没有返回功能状态结构。".to_owned())
        } else {
            let state =
                unsafe { std::ptr::addr_of!((*feature_info).feature_state).read_unaligned() };
            match feature_state_from_dism(state) {
                FeatureState::Unknown(error) => Err(error),
                known_state => Ok(known_state),
            }
        };
        let delete_error = if feature_info.is_null() {
            None
        } else {
            let delete_hr = unsafe { (api.delete)(feature_info.cast()) };
            (delete_hr < 0).then(|| dism_hresult("DismDelete", delete_hr))
        };
        let state = match (query_result, delete_error) {
            (Ok(state), None) => state,
            (Err(query_error), None) => FeatureState::Unknown(query_error),
            (Ok(_), Some(delete_error)) => FeatureState::Unknown(delete_error),
            (Err(query_error), Some(delete_error)) => {
                FeatureState::Unknown(format!("{query_error}；{delete_error}"))
            }
        };
        states.insert(feature_name.to_owned(), state);
    }

    let close_hr = unsafe { (api.close_session)(session) };
    let shutdown_hr = unsafe { (api.shutdown)() };
    let close_error = (close_hr < 0).then(|| dism_hresult("DismCloseSession", close_hr));
    let shutdown_error = (shutdown_hr < 0).then(|| dism_hresult("DismShutdown", shutdown_hr));
    if close_error.is_some() || shutdown_error.is_some() {
        return Err(merge_dism_lifecycle_errors(
            String::new(),
            close_error,
            shutdown_hr,
        ));
    }
    Ok(states)
}

#[cfg(windows)]
fn ensure_dism_success(operation: &str, hresult: i32) -> Result<(), String> {
    if hresult < 0 {
        Err(dism_hresult(operation, hresult))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn dism_hresult(operation: &str, hresult: i32) -> String {
    const HRESULT_ELEVATION_REQUIRED: u32 = 0x8007_02e4;
    if hresult as u32 == HRESULT_ELEVATION_REQUIRED {
        return format!(
            "{operation} 需要管理员权限（HRESULT 0x{HRESULT_ELEVATION_REQUIRED:08X}）。"
        );
    }
    format!("{operation} 失败（HRESULT 0x{:08X}）。", hresult as u32)
}

#[cfg(windows)]
fn merge_dism_lifecycle_errors(
    primary_error: String,
    close_error: Option<String>,
    shutdown_hresult: i32,
) -> String {
    let mut errors = Vec::new();
    if !primary_error.is_empty() {
        errors.push(primary_error);
    }
    if let Some(error) = close_error {
        errors.push(error);
    }
    if shutdown_hresult < 0 {
        errors.push(dism_hresult("DismShutdown", shutdown_hresult));
    }
    errors.join("；")
}

#[cfg(windows)]
type DismInitializeFn = unsafe extern "system" fn(i32, *const u16, *const u16) -> i32;
#[cfg(windows)]
type DismShutdownFn = unsafe extern "system" fn() -> i32;
#[cfg(windows)]
type DismOpenSessionFn =
    unsafe extern "system" fn(*const u16, *const u16, *const u16, *mut u32) -> i32;
#[cfg(windows)]
type DismCloseSessionFn = unsafe extern "system" fn(u32) -> i32;
#[cfg(windows)]
type DismGetFeatureInfoFn =
    unsafe extern "system" fn(u32, *const u16, *const u16, i32, *mut *mut DismFeatureInfo) -> i32;
#[cfg(windows)]
type DismDeleteFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> i32;

#[cfg(windows)]
#[repr(C, packed(1))]
struct DismFeatureInfo {
    _feature_name: *const u16,
    feature_state: i32,
    _display_name: *const u16,
    _description: *const u16,
    _restart_required: i32,
    _custom_property: *mut std::ffi::c_void,
    _custom_property_count: u32,
}

#[cfg(windows)]
const _: [(); 44] = [(); std::mem::size_of::<DismFeatureInfo>()];
#[cfg(windows)]
const _: [(); 8] = [(); std::mem::offset_of!(DismFeatureInfo, feature_state)];
#[cfg(windows)]
const _: [(); 40] = [(); std::mem::offset_of!(DismFeatureInfo, _custom_property_count)];

#[cfg(windows)]
struct DismApi {
    initialize: DismInitializeFn,
    shutdown: DismShutdownFn,
    open_session: DismOpenSessionFn,
    close_session: DismCloseSessionFn,
    get_feature_info: DismGetFeatureInfoFn,
    delete: DismDeleteFn,
    _library: DismLibrary,
}

#[cfg(windows)]
impl DismApi {
    fn load() -> Result<Self, String> {
        use std::{
            ffi::OsString,
            mem::transmute,
            os::windows::ffi::{OsStrExt, OsStringExt},
            path::PathBuf,
        };
        use windows::{
            core::{PCSTR, PCWSTR},
            Win32::{
                Foundation::HMODULE,
                System::{
                    LibraryLoader::{GetProcAddress, LoadLibraryW},
                    SystemInformation::GetSystemDirectoryW,
                },
            },
        };

        let mut system_directory = vec![0u16; 32_768];
        let directory_length = unsafe { GetSystemDirectoryW(Some(&mut system_directory)) } as usize;
        if directory_length == 0 || directory_length >= system_directory.len() {
            return Err(format!(
                "读取 Windows System32 路径失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        let system_directory = OsString::from_wide(&system_directory[..directory_length]);
        let library_path = PathBuf::from(system_directory).join("dismapi.dll");
        let library_path_wide = library_path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let library: HMODULE =
            unsafe { LoadLibraryW(PCWSTR::from_raw(library_path_wide.as_ptr())) }
                .map_err(|error| format!("加载 System32 DISM API 失败：{error}"))?;
        let library = DismLibrary(library);

        macro_rules! load_dism_function {
            ($symbol:literal, $function_type:ty) => {{
                let address =
                    unsafe { GetProcAddress(library.0, PCSTR(concat!($symbol, "\0").as_ptr())) }
                        .ok_or_else(|| format!("System32 DismApi.dll 缺少 {0}。", $symbol))?;
                unsafe { transmute::<_, $function_type>(address) }
            }};
        }

        let api = Self {
            initialize: load_dism_function!("DismInitialize", DismInitializeFn),
            shutdown: load_dism_function!("DismShutdown", DismShutdownFn),
            open_session: load_dism_function!("DismOpenSession", DismOpenSessionFn),
            close_session: load_dism_function!("DismCloseSession", DismCloseSessionFn),
            get_feature_info: load_dism_function!("DismGetFeatureInfo", DismGetFeatureInfoFn),
            delete: load_dism_function!("DismDelete", DismDeleteFn),
            _library: library,
        };
        Ok(api)
    }
}

#[cfg(windows)]
struct DismLibrary(windows::Win32::Foundation::HMODULE);

#[cfg(windows)]
impl Drop for DismLibrary {
    fn drop(&mut self) {
        use windows::Win32::System::LibraryLoader::FreeLibrary;
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

#[cfg(windows)]
struct DismWorkDirectory(Option<std::path::PathBuf>);

#[cfg(windows)]
impl DismWorkDirectory {
    fn create() -> Result<Self, String> {
        use std::{
            os::windows::fs::MetadataExt,
            sync::atomic::{AtomicU64, Ordering},
        };

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        static NEXT_WORK_ID: AtomicU64 = AtomicU64::new(0);

        let temporary_root = std::env::temp_dir();
        if !temporary_root.is_absolute()
            || temporary_root
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err("Windows 临时目录不是绝对路径。".to_owned());
        }
        let ancestors = temporary_root
            .ancestors()
            .take_while(|ancestor| ancestor.has_root())
            .collect::<Vec<_>>();
        for ancestor in ancestors.into_iter().rev() {
            let metadata = std::fs::symlink_metadata(ancestor)
                .map_err(|error| format!("检查 Windows 临时目录祖先失败：{error}"))?;
            if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            {
                return Err("Windows 临时目录路径包含非目录或重解析点。".to_owned());
            }
        }

        for _ in 0..128 {
            let work_id = NEXT_WORK_ID.fetch_add(1, Ordering::Relaxed);
            let path = temporary_root.join(format!(
                "AntiDefender-DismState-{}-{work_id}",
                std::process::id()
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    let metadata = match std::fs::symlink_metadata(&path) {
                        Ok(metadata) => metadata,
                        Err(error) => {
                            let _ = std::fs::remove_dir(&path);
                            return Err(format!("检查新建的 DISM 临时目录失败：{error}"));
                        }
                    };
                    if !metadata.is_dir()
                        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                    {
                        let _ = std::fs::remove_dir(&path);
                        return Err("新建的 DISM 临时目录属性异常。".to_owned());
                    }
                    return Ok(Self(Some(path)));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("创建 DISM 临时目录失败：{error}")),
            }
        }
        Err("无法分配唯一的 DISM 临时目录。".to_owned())
    }

    fn remove(mut self) -> Result<(), String> {
        let Some(path) = self.0.take() else {
            return Ok(());
        };
        remove_dism_work_directory(&path)
    }
}

#[cfg(windows)]
fn remove_dism_work_directory(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("检查 DISM 临时目录清理目标失败：{error}"))?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("DISM 临时目录目标已变化，拒绝递归清理。".to_owned());
    }
    std::fs::remove_dir_all(path).map_err(|error| format!("删除 DISM 临时目录失败：{error}"))
}

#[cfg(windows)]
impl Drop for DismWorkDirectory {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = remove_dism_work_directory(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::dism_hresult;
    use super::feature_state_from_dism;
    use app_core::win11_debloat_state::Win11DebloatSystemFeatureState as FeatureState;

    #[test]
    fn dism_feature_states_match_the_previous_enabled_only_rule() {
        assert_eq!(feature_state_from_dism(4), FeatureState::Applied);
        for state in [0, 1, 2, 3, 5, 6, 7] {
            assert_eq!(feature_state_from_dism(state), FeatureState::NotApplied);
        }
        assert!(matches!(
            feature_state_from_dism(-1),
            FeatureState::Unknown(_)
        ));
        assert!(matches!(
            feature_state_from_dism(8),
            FeatureState::Unknown(_)
        ));
        #[cfg(windows)]
        assert!(dism_hresult("DismInitialize", 0x8007_02e4u32 as i32).contains("需要管理员权限"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "calls the host DISM API and only verifies its non-elevated read-only failure path"]
    fn non_elevated_host_dism_query_fails_closed_and_cleans_temp_files() {
        if crate::win11_debloat_start_menu::is_elevated() {
            return;
        }
        let error = super::query_optional_feature_states_windows()
            .expect_err("DISM should reject a non-elevated host query");
        assert!(error.contains("需要管理员权限"), "{error}");
        assert!(!error.contains("清理 DISM 临时数据失败"), "{error}");
        let prefix = format!("AntiDefender-DismState-{}-", std::process::id());
        let leftover = std::fs::read_dir(std::env::temp_dir())
            .expect("read temp directory")
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix));
        assert!(!leftover, "DISM temporary directory was left behind");
    }
}
