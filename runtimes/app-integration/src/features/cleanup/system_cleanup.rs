use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::system_cleanup::{
    SystemCleanupAction, SystemCleanupCommandResult, SystemCleanupProvider, SystemCleanupSnapshot,
    CLEANMGR_CATEGORIES,
};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

const SHADOW_COPY_MARKER: &str = "Shadow Copy Volume";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const SHADOW_LIST_ARGUMENTS: [&str; 2] = ["List", "Shadows"];
const HIBERNATION_DISABLE_ARGUMENTS: [&str; 2] = ["-h", "off"];
const SHADOW_DELETE_PREFIX: [&str; 2] = ["Delete", "Shadows"];
const SHADOW_DELETE_SUFFIX: [&str; 2] = ["/Oldest", "/Quiet"];
const CLEANMGR_TIMEOUT: Duration = Duration::from_secs(8 * 60 * 60);
const CLEANMGR_MAX_STATE_ID: u16 = 9_999;
const VOLUME_CACHE_ROOT: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";
#[cfg(windows)]
type RegistryValueData = (u32, Vec<u8>);
#[cfg(windows)]
type VolumeCacheValue = (bool, Option<RegistryValueData>);

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsSystemCleanup;

impl SystemCleanupProvider for WindowsSystemCleanup {
    fn inspect(&self) -> Result<SystemCleanupSnapshot, AppError> {
        inspect_system_cleanup(true, true, true, true)
    }

    fn inspect_for_action(
        &self,
        action: SystemCleanupAction,
    ) -> Result<SystemCleanupSnapshot, AppError> {
        inspect_system_cleanup(
            matches!(action, SystemCleanupAction::DeleteWindowsOld),
            matches!(action, SystemCleanupAction::DeleteOldestShadowCopy),
            matches!(action, SystemCleanupAction::DisableHibernation),
            matches!(action, SystemCleanupAction::RunCleanMgr),
        )
    }

    fn execute(&self, action: SystemCleanupAction) -> Result<SystemCleanupCommandResult, AppError> {
        #[cfg(windows)]
        if !is_elevated() {
            return Err(AppError::new("系统清理操作需要管理员权限。"));
        }
        match action {
            SystemCleanupAction::DeleteOldestShadowCopy => {
                let snapshot = inspect_system_cleanup(false, true, false, false)?;
                if !snapshot.shadow_copy_count.is_some_and(|count| count > 1) {
                    return Err(AppError::new(
                        "没有检测到可删除的旧 Shadow Copy；操作已取消。",
                    ));
                }
                let arguments = shadow_delete_arguments(&snapshot.system_drive);
                run_system_command("vssadmin.exe", arguments)
            }
            SystemCleanupAction::DisableHibernation => {
                let snapshot = inspect_system_cleanup(false, false, true, false)?;
                if snapshot.hibernation_file_bytes.is_none() {
                    return Err(AppError::new("当前没有检测到 hiberfil.sys；操作已取消。"));
                }
                run_system_command(
                    "powercfg.exe",
                    HIBERNATION_DISABLE_ARGUMENTS
                        .into_iter()
                        .map(OsString::from),
                )
            }
            SystemCleanupAction::DeleteWindowsOld => {
                let system_drive = system_drive_root()?;
                let old_directory = PathBuf::from(&system_drive).join("Windows.old");
                verify_windows_old_root(&old_directory, &system_drive)?;
                if let Err(error) = std::fs::remove_dir_all(&old_directory) {
                    let remaining = windows_old_tree_size(&old_directory)
                        .ok()
                        .flatten()
                        .map_or_else(
                            || "剩余大小无法重新计算".to_owned(),
                            |bytes| format!("剩余约 {bytes} 字节"),
                        );
                    return Err(AppError::new(format!(
                        "Windows.old 删除未完全成功，可能已部分删除：{error}；{remaining}。"
                    )));
                }
                Ok(SystemCleanupCommandResult {
                    exit_code: Some(0),
                    stdout: "Windows.old 已删除。".to_owned(),
                    stderr: String::new(),
                    elapsed_milliseconds: 0,
                    timed_out: false,
                })
            }
            SystemCleanupAction::RunCleanMgr => run_cleanmgr(),
        }
    }
}

#[cfg(windows)]
fn inspect_system_cleanup(
    include_windows_old: bool,
    include_shadow_copies: bool,
    include_hibernation: bool,
    include_cleanmgr: bool,
) -> Result<SystemCleanupSnapshot, AppError> {
    if !is_elevated() {
        return Err(AppError::new("检查系统还原点与休眠状态需要管理员权限。"));
    }
    let system_drive = system_drive_root()?;
    let (shadow_copy_count, shadow_copy_output) = if include_shadow_copies {
        let command = run_system_command(
            "vssadmin.exe",
            SHADOW_LIST_ARGUMENTS.into_iter().map(OsString::from),
        )?;
        let output = format!(
            "{}{}{}",
            command.stdout,
            if command.stderr.is_empty() { "" } else { "\n" },
            command.stderr
        );
        (
            command.succeeded().then(|| count_shadow_copies(&output)),
            output,
        )
    } else {
        (None, String::new())
    };
    let hibernation_file_bytes = if include_hibernation {
        hibernation_file_bytes(&system_drive)?
    } else {
        None
    };
    let (windows_old_bytes, windows_old_scan_error) = if include_windows_old {
        let windows_old_path = PathBuf::from(&system_drive).join("Windows.old");
        match windows_old_tree_size(&windows_old_path) {
            Ok(Some(byte_count)) => (Some(byte_count), None),
            Ok(None) => (None, None),
            Err(error) => (None, Some(error)),
        }
    } else {
        (None, None)
    };
    let cleanmgr_available = if include_cleanmgr {
        system_executable_exists("cleanmgr.exe")?
    } else {
        false
    };
    Ok(SystemCleanupSnapshot {
        system_drive,
        shadow_copy_count,
        shadow_copy_output,
        hibernation_file_bytes,
        windows_old_bytes,
        windows_old_scan_error,
        cleanmgr_available,
    })
}

#[cfg(not(windows))]
fn inspect_system_cleanup(
    _include_windows_old: bool,
    _include_shadow_copies: bool,
    _include_hibernation: bool,
    _include_cleanmgr: bool,
) -> Result<SystemCleanupSnapshot, AppError> {
    Err(AppError::new("系统清理操作目前仅支持 Windows。"))
}

#[cfg(windows)]
fn system_drive_root() -> Result<String, AppError> {
    let drive = std::env::var("SystemDrive")
        .map_err(|_| AppError::new("无法读取 SystemDrive 环境变量。"))?;
    Ok(format!("{}\\", drive.trim_end_matches(['\\', '/'])))
}

#[cfg(not(windows))]
fn system_drive_root() -> Result<String, AppError> {
    Err(AppError::new("系统清理操作目前仅支持 Windows。"))
}

#[cfg(windows)]
fn hibernation_file_bytes(system_drive: &str) -> Result<Option<u64>, AppError> {
    let path = PathBuf::from(system_drive).join("hiberfil.sys");
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata.len())),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AppError::new(format!("读取休眠文件状态失败：{error}"))),
    }
}

#[cfg(windows)]
fn run_system_command(
    executable_name: &str,
    arguments: impl IntoIterator<Item = OsString>,
) -> Result<SystemCleanupCommandResult, AppError> {
    run_system_command_with_timeout(executable_name, arguments, COMMAND_TIMEOUT)
}

#[cfg(windows)]
fn run_system_command_with_timeout(
    executable_name: &str,
    arguments: impl IntoIterator<Item = OsString>,
    timeout: Duration,
) -> Result<SystemCleanupCommandResult, AppError> {
    let executable = system_directory_path()?.join(executable_name);
    if !executable.is_file() {
        return Err(AppError::new(format!(
            "系统目录中没有找到 {}。",
            executable.display()
        )));
    }
    let command = crate::CommandSpec {
        executable,
        arguments: arguments.into_iter().collect(),
        working_directory: None,
        timeout,
        expected_sha256: None,
    };
    let result = crate::ProcessRunner.run(&command, &CancellationToken::default())?;
    Ok(SystemCleanupCommandResult {
        exit_code: result.exit_code,
        stdout: result.stdout,
        stderr: result.stderr,
        elapsed_milliseconds: result.elapsed.as_millis(),
        timed_out: result.timed_out,
    })
}

#[cfg(windows)]
fn system_directory_path() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppError::new("无法通过 Windows API 获取系统目录。"));
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

#[cfg(windows)]
fn system_executable_exists(executable_name: &str) -> Result<bool, AppError> {
    Ok(system_directory_path()?.join(executable_name).is_file())
}

#[cfg(not(windows))]
fn run_system_command(
    _executable_name: &str,
    _arguments: impl IntoIterator<Item = OsString>,
) -> Result<SystemCleanupCommandResult, AppError> {
    Err(AppError::new("系统清理操作目前仅支持 Windows。"))
}

#[cfg(not(windows))]
fn run_system_command_with_timeout(
    _executable_name: &str,
    _arguments: impl IntoIterator<Item = OsString>,
    _timeout: Duration,
) -> Result<SystemCleanupCommandResult, AppError> {
    Err(AppError::new("系统清理操作目前仅支持 Windows。"))
}

#[cfg(not(windows))]
fn system_executable_exists(_executable_name: &str) -> Result<bool, AppError> {
    Err(AppError::new("系统清理操作目前仅支持 Windows。"))
}

#[cfg(windows)]
fn is_elevated() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    unsafe { IsUserAnAdmin().as_bool() }
}

#[cfg(windows)]
fn run_cleanmgr() -> Result<SystemCleanupCommandResult, AppError> {
    if !system_executable_exists("cleanmgr.exe")? {
        return Err(AppError::new("系统目录中没有找到 cleanmgr.exe。"));
    }
    let (sage_run_id, category_paths) = allocate_cleanmgr_state_id()?;
    let value_name = format!("StateFlags{sage_run_id}");
    let mut written_paths = Vec::new();
    for key_path in &category_paths {
        let (key_exists, prior_value) = match read_volume_cache_value(key_path, &value_name) {
            Ok(value) => value,
            Err(error) => {
                let rollback = remove_cleanmgr_state_flags(&written_paths, &value_name);
                return Err(AppError::new(match rollback {
                    Ok(()) => format!("检查 cleanmgr 临时标记失败：{error}"),
                    Err(rollback_error) => format!(
                        "检查 cleanmgr 临时标记失败：{error}；回滚注册表标记也失败：{rollback_error}"
                    ),
                }));
            }
        };
        if !key_exists {
            continue;
        }
        if prior_value.is_some() {
            let rollback = remove_cleanmgr_state_flags(&written_paths, &value_name);
            return Err(AppError::new(match rollback {
                Ok(()) => "临时 cleanmgr 注册表标记发生冲突，操作已取消。".to_owned(),
                Err(error) => format!(
                    "临时 cleanmgr 注册表标记发生冲突；已尝试回滚，但仍有标记未清除：{error}"
                ),
            }));
        }
        if let Err(error) = set_volume_cache_dword(key_path, &value_name, 2) {
            let rollback = remove_cleanmgr_state_flags(&written_paths, &value_name);
            return Err(AppError::new(match rollback {
                Ok(()) => format!("写入 cleanmgr 临时选择失败：{error}"),
                Err(rollback_error) => format!(
                    "写入 cleanmgr 临时选择失败：{error}；回滚注册表标记也失败：{rollback_error}"
                ),
            }));
        }
        written_paths.push(key_path.clone());
    }
    if written_paths.is_empty() {
        return Err(AppError::new(
            "没有找到可供 cleanmgr 处理的 VolumeCaches 类别；操作已取消。",
        ));
    }

    let command_result = run_system_command_with_timeout(
        "cleanmgr.exe",
        [OsString::from(format!("/sagerun:{sage_run_id}"))],
        CLEANMGR_TIMEOUT,
    );
    let restore_result = remove_cleanmgr_state_flags(&written_paths, &value_name);
    match (command_result, restore_result) {
        (Ok(mut result), Ok(())) => {
            let summary = format!(
                "cleanmgr 已完成；临时启用 {} 个可用 VolumeCaches 类别（/sagerun:{sage_run_id}），原有 StateFlags 未覆盖。",
                written_paths.len()
            );
            result.stdout = if result.stdout.trim().is_empty() {
                summary
            } else {
                format!("{summary}\n{}", result.stdout)
            };
            Ok(result)
        }
        (Err(error), Ok(())) => Err(error),
        (Ok(result), Err(restore_error)) => Err(AppError::new(format!(
            "cleanmgr 已退出（退出码 {:?}，超时 {}），但未能清理所有临时注册表标记：{restore_error}。请检查 VolumeCaches 下的 {}。",
            result.exit_code, result.timed_out, value_name
        ))),
        (Err(error), Err(restore_error)) => Err(AppError::new(format!(
            "cleanmgr 执行失败：{error}；清理临时注册表标记也失败：{restore_error}。请检查 VolumeCaches 下的 {}。",
            value_name
        ))),
    }
}

#[cfg(not(windows))]
fn run_cleanmgr() -> Result<SystemCleanupCommandResult, AppError> {
    Err(AppError::new("cleanmgr 目前仅支持 Windows。"))
}

#[cfg(windows)]
fn allocate_cleanmgr_state_id() -> Result<(u16, Vec<String>), AppError> {
    let all_category_paths = enumerate_volume_cache_paths()?;
    let seed = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u32)
        .wrapping_add(std::process::id())
        % (u32::from(CLEANMGR_MAX_STATE_ID) + 1);
    for offset in 0..=CLEANMGR_MAX_STATE_ID {
        let sage_run_id =
            ((seed + u32::from(offset)) % (u32::from(CLEANMGR_MAX_STATE_ID) + 1)) as u16;
        let value_name = format!("StateFlags{sage_run_id}");
        let mut collision = false;
        for key_path in &all_category_paths {
            let (_, value) = read_volume_cache_value(key_path, &value_name)?;
            if value.is_some() {
                collision = true;
                break;
            }
        }
        if !collision {
            let selected_paths = CLEANMGR_CATEGORIES
                .iter()
                .map(|category| format!("{VOLUME_CACHE_ROOT}\\{category}"))
                .filter(|selected| {
                    all_category_paths
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(selected))
                })
                .collect();
            return Ok((sage_run_id, selected_paths));
        }
    }
    Err(AppError::new(
        "无法为 cleanmgr 分配未占用的临时 StateFlags 编号。",
    ))
}

#[cfg(windows)]
fn enumerate_volume_cache_paths() -> Result<Vec<String>, AppError> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS,
        KEY_QUERY_VALUE, KEY_WOW64_64KEY,
    };

    let wide_root = wide_string(VOLUME_CACHE_ROOT);
    let mut root = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(wide_root.as_ptr()),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut root,
        )
    };
    if opened.0 == 2 {
        return Ok(Vec::new());
    }
    if opened.0 != 0 {
        return Err(AppError::new(format!(
            "打开 VolumeCaches 根注册表键失败（Win32 {}）。",
            opened.0
        )));
    }
    let _guard = RegistryKeyGuard(root);
    let mut paths = Vec::new();
    let mut index = 0u32;
    loop {
        let mut name = vec![0u16; 32_768];
        let mut name_length = name.len() as u32;
        let enumerated = unsafe {
            RegEnumKeyExW(
                root,
                index,
                PWSTR::from_raw(name.as_mut_ptr()),
                &mut name_length,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if enumerated.0 == 259 {
            break;
        }
        if enumerated.0 != 0 {
            return Err(AppError::new(format!(
                "枚举 VolumeCaches 类别失败（Win32 {}）。",
                enumerated.0
            )));
        }
        name.truncate(name_length as usize);
        let category = String::from_utf16(&name)
            .map_err(|_| AppError::new("VolumeCaches 类别名不是有效的 Unicode。"))?;
        paths.push(format!("{VOLUME_CACHE_ROOT}\\{category}"));
        index = index.saturating_add(1);
    }
    Ok(paths)
}

#[cfg(windows)]
fn read_volume_cache_value(key_path: &str, value_name: &str) -> Result<VolumeCacheValue, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE,
        KEY_WOW64_64KEY, REG_VALUE_TYPE,
    };

    let wide_path = wide_string(key_path);
    let wide_name = wide_string(value_name);
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if opened.0 == 2 {
        return Ok((false, None));
    }
    if opened.0 != 0 {
        return Err(AppError::new(format!(
            "读取 VolumeCaches 注册表键失败：{}（Win32 {}）。",
            key_path, opened.0
        )));
    }
    let _guard = RegistryKeyGuard(key);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut data_length = 0u32;
    let queried = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut data_length),
        )
    };
    if queried.0 == 2 {
        return Ok((true, None));
    }
    if queried.0 != 0 && queried.0 != 234 {
        return Err(AppError::new(format!(
            "读取 VolumeCaches 标记失败：{}\\{}（Win32 {}）。",
            key_path, value_name, queried.0
        )));
    }
    if data_length > 1_048_576 {
        return Err(AppError::new("VolumeCaches 注册表值超过允许的读取上限。"));
    }
    let mut data = vec![0u8; data_length as usize];
    let queried = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut data_length),
        )
    };
    if queried.0 != 0 || data_length as usize > data.len() {
        return Err(AppError::new(format!(
            "读取 VolumeCaches 标记数据失败：{}\\{}（Win32 {}）。",
            key_path, value_name, queried.0
        )));
    }
    data.truncate(data_length as usize);
    Ok((true, Some((value_type.0, data))))
}

#[cfg(windows)]
fn set_volume_cache_dword(key_path: &str, value_name: &str, value: u32) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, KEY_WOW64_64KEY,
        REG_VALUE_TYPE,
    };

    let wide_path = wide_string(key_path);
    let wide_name = wide_string(value_name);
    let mut key = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(wide_path.as_ptr()),
            0,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if opened.0 != 0 {
        return Err(AppError::new(format!(
            "打开 VolumeCaches 注册表键写入失败：{}（Win32 {}）。",
            key_path, opened.0
        )));
    }
    let _guard = RegistryKeyGuard(key);
    let data = value.to_le_bytes();
    let written = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            0,
            REG_VALUE_TYPE(4),
            Some(&data),
        )
    };
    if written.0 != 0 {
        return Err(AppError::new(format!(
            "写入 VolumeCaches 临时标记失败：{}\\{}（Win32 {}）。",
            key_path, value_name, written.0
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn remove_cleanmgr_state_flags(key_paths: &[String], value_name: &str) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE,
        KEY_WOW64_64KEY,
    };

    let mut failures = Vec::new();
    for key_path in key_paths {
        match read_volume_cache_value(key_path, value_name) {
            Ok((_, None)) => continue,
            Ok((_, Some((4, data)))) if data == 2u32.to_le_bytes() => {}
            Ok((_, Some(_))) => {
                failures.push(format!(
                    "{}\\{} 已被外部修改，予以保留",
                    key_path, value_name
                ));
                continue;
            }
            Err(error) => {
                failures.push(error.to_string());
                continue;
            }
        }
        let wide_path = wide_string(key_path);
        let wide_name = wide_string(value_name);
        let mut key = HKEY::default();
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR::from_raw(wide_path.as_ptr()),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY,
                &mut key,
            )
        };
        if opened.0 != 0 {
            failures.push(format!("重新打开 {} 失败（Win32 {}）", key_path, opened.0));
            continue;
        }
        let _guard = RegistryKeyGuard(key);
        let deleted = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(wide_name.as_ptr())) };
        if deleted.0 != 0 && deleted.0 != 2 {
            failures.push(format!(
                "清除 {}\\{} 失败（Win32 {}）",
                key_path, value_name, deleted.0
            ));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(failures.join("；")))
    }
}

#[cfg(windows)]
fn wide_string(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn windows_old_tree_size(root: &std::path::Path) -> Result<Option<u64>, String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    let root_metadata = match std::fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("读取目录属性失败：{error}")),
    };
    if !root_metadata.is_dir()
        || root_metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err("Windows.old 根路径不是普通目录或包含重解析点。".to_owned());
    }
    let mut total_bytes = 0u64;
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("枚举目录 {} 失败：{error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| format!("读取目录项失败：{error}"))?;
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| format!("读取项目属性 {} 失败：{error}", path.display()))?;
            if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                total_bytes = total_bytes.saturating_add(metadata.len());
            } else {
                return Err(format!("Windows.old 内有不支持的项目：{}", path.display()));
            }
        }
    }
    Ok(Some(total_bytes))
}

#[cfg(not(windows))]
fn windows_old_tree_size(_root: &std::path::Path) -> Result<Option<u64>, String> {
    Err("Windows.old 清理目前仅支持 Windows。".to_owned())
}

#[cfg(not(windows))]
fn verify_windows_old_root(_path: &std::path::Path, _system_drive: &str) -> Result<(), AppError> {
    Err(AppError::new("Windows.old 清理目前仅支持 Windows。"))
}

#[cfg(windows)]
fn verify_windows_old_root(path: &std::path::Path, system_drive: &str) -> Result<(), AppError> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    let expected = PathBuf::from(system_drive).join("Windows.old");
    if !path
        .to_string_lossy()
        .eq_ignore_ascii_case(&expected.to_string_lossy())
    {
        return Err(AppError::new("拒绝删除非系统盘根目录下的 Windows.old。"));
    }
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("重新核对 Windows.old 失败：{error}")))?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(AppError::new(
            "Windows.old 已变化或变为重解析点，已取消删除。",
        ));
    }
    Ok(())
}

pub fn count_shadow_copies(output: &str) -> usize {
    output
        .lines()
        .filter(|line| {
            line.to_ascii_lowercase()
                .contains(&SHADOW_COPY_MARKER.to_ascii_lowercase())
        })
        .count()
}

fn shadow_delete_arguments(system_drive: &str) -> Vec<OsString> {
    SHADOW_DELETE_PREFIX
        .into_iter()
        .map(OsString::from)
        .chain(std::iter::once(OsString::from(format!(
            "/For={}",
            system_drive.trim_end_matches(['\\', '/'])
        ))))
        .chain(SHADOW_DELETE_SUFFIX.into_iter().map(OsString::from))
        .collect()
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::windows_old_tree_size;
    use super::{
        count_shadow_copies, shadow_delete_arguments, HIBERNATION_DISABLE_ARGUMENTS,
        SHADOW_LIST_ARGUMENTS,
    };
    use std::ffi::OsString;

    #[test]
    fn counts_legacy_vssadmin_shadow_volume_lines() {
        let output = "Contents of shadow copy set ID: {a}\n   Shadow Copy Volume: \\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy1\nContents of shadow copy set ID: {b}\n   Shadow Copy Volume: \\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy2\n";
        assert_eq!(count_shadow_copies(output), 2);
        assert_eq!(count_shadow_copies(" shadow copy volume: entry"), 1);
        assert_eq!(
            count_shadow_copies("No items found that satisfy the query."),
            0
        );
    }

    #[test]
    fn shadow_delete_arguments_target_the_system_drive_and_preserve_legacy_mode() {
        assert_eq!(
            shadow_delete_arguments("C:\\"),
            ["Delete", "Shadows", "/For=C:", "/Oldest", "/Quiet"]
                .into_iter()
                .map(OsString::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(SHADOW_LIST_ARGUMENTS, ["List", "Shadows"]);
        assert_eq!(HIBERNATION_DISABLE_ARGUMENTS, ["-h", "off"]);
    }

    #[test]
    #[cfg(windows)]
    fn windows_old_scan_sums_nested_files_and_returns_none_when_missing() {
        let unique = format!(
            "antidefender-windows-old-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = std::env::temp_dir().join(unique);
        let nested = root.join("Windows").join("System32");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("component.bin"), [1u8; 37]).unwrap();
        assert_eq!(windows_old_tree_size(&root).unwrap(), Some(37));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(windows_old_tree_size(&root).unwrap(), None);
    }
}
