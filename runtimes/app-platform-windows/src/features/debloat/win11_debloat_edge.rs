use app_core::error::AppError;

pub const WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION: &str = "FORCE-REMOVE-MICROSOFT-EDGE";

pub fn force_remove_microsoft_edge(
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<String, AppError> {
    if !confirmed || confirmation_phrase != WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION {
        return Err(AppError::new(
            "强制卸载 Microsoft Edge 需要勾选确认并输入完整确认短语。",
        ));
    }
    #[cfg(windows)]
    {
        force_remove_edge_windows()
    }
    #[cfg(not(windows))]
    {
        Err(AppError::new(
            "强制卸载 Microsoft Edge 目前仅支持 Windows。",
        ))
    }
}

#[cfg(windows)]
fn force_remove_edge_windows() -> Result<String, AppError> {
    use std::{fs, process::Command};
    use windows::core::PCWSTR;
    use windows::Win32::{
        System::Registry::{
            RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE,
            KEY_WOW64_32KEY,
        },
        UI::Shell::IsUserAnAdmin,
    };

    if !unsafe { IsUserAnAdmin().as_bool() } {
        return Err(AppError::new(
            "强制卸载系统级 Microsoft Edge 需要管理员权限。",
        ));
    }
    let system_root = known_folder_path(&windows::Win32::UI::Shell::FOLDERID_Windows)?;
    let uninstall_key_path =
        to_wide(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Edge");
    let mut uninstall_key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(uninstall_key_path.as_ptr()),
            0,
            KEY_QUERY_VALUE | KEY_WOW64_32KEY,
            &mut uninstall_key,
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "找不到 Microsoft Edge 的 32 位卸载注册表项（Windows 错误 {}）。",
            status.0
        )));
    }
    let uninstall_key_guard = RegistryKey(uninstall_key);
    let uninstall_command = read_string_value(uninstall_key_guard.0, "UninstallString")?
        .ok_or_else(|| AppError::new("Edge 卸载注册表项缺少 UninstallString。"))?;
    let (uninstaller, mut arguments) = parse_edge_uninstall_command(&uninstall_command)?;
    if !uninstaller.is_file() {
        return Err(AppError::new("注册的 Edge 卸载程序不存在。"));
    }
    let uninstaller_path = std::fs::canonicalize(&uninstaller)
        .map_err(|error| AppError::new(format!("无法核验 Edge 卸载程序路径：{error}")))?;
    let normalized = uninstaller_path.to_string_lossy().replace('/', "\\");
    let expected_program_roots = [
        &windows::Win32::UI::Shell::FOLDERID_ProgramFiles,
        &windows::Win32::UI::Shell::FOLDERID_ProgramFilesX86,
    ]
    .into_iter()
    .filter_map(|id| known_folder_path(id).ok())
    .map(|root| {
        root.join(r"Microsoft\Edge\Application")
            .to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase()
    })
    .collect::<Vec<_>>();
    if !expected_program_roots.iter().any(|root| {
        normalized
            .to_ascii_lowercase()
            .starts_with(&format!("{}\\", root.trim_end_matches('\\')))
    }) || !uninstaller_path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("setup.exe"))
    {
        return Err(AppError::new(
            "Edge 卸载程序不在标准 Microsoft Edge Application 目录，拒绝执行。",
        ));
    }

    let stub_dir = system_root.join(r"SystemApps\Microsoft.MicrosoftEdge_8wekyb3d8bbwe");
    let stub_dir_existed = match fs::symlink_metadata(&stub_dir) {
        Ok(metadata) if metadata.file_type().is_dir() => true,
        Ok(_) => {
            return Err(AppError::new(
                "Edge 兼容占位路径不是普通目录；为避免覆盖系统文件，操作已停止。",
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(AppError::new(format!("无法检查 Edge 兼容目录：{error}"))),
    };
    crate::create_win11_debloat_system_restore_point().map_err(|error| {
        AppError::new(format!("无法创建系统还原点，已停止 Edge 强制卸载：{error}"))
    })?;
    let edge_update_key = create_registry_key(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\EdgeUpdateDev",
        KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_32KEY,
    )?;
    let old_allow_uninstall = read_string_value(edge_update_key.0, "AllowUninstall")?;
    set_empty_string_value(edge_update_key.0, "AllowUninstall")?;

    let mut stub_dir_created = false;
    let mut stub_file_created = false;
    let run_result: Result<(), AppError> = (|| {
        if !stub_dir_existed {
            fs::create_dir(&stub_dir)
                .map_err(|error| AppError::new(format!("无法创建 Edge 兼容目录：{error}")))?;
            stub_dir_created = true;
        }
        let stub_executable = stub_dir.join("MicrosoftEdge.exe");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&stub_executable)
            .map_err(|error| AppError::new(format!("无法创建 Edge 兼容文件：{error}")))?;
        stub_file_created = true;
        arguments.push("--force-uninstall".to_owned());
        let output =
            crate::run_hidden_output(Command::new(&uninstaller).args(&arguments), &uninstaller)
                .map_err(|error| AppError::new(format!("无法启动 Edge 卸载程序：{error}")))?;
        let status = output.status;
        if !status.success() {
            return Err(AppError::new(format!(
                "Edge 卸载程序退出码 {:?}。",
                status.code()
            )));
        }
        remove_edge_shortcuts()?;
        remove_edge_autostart_values()?;
        Ok(())
    })();

    let restore_flag_result = match old_allow_uninstall {
        Some(value) => set_string_value(edge_update_key.0, "AllowUninstall", &value),
        None => delete_optional_value(edge_update_key.0, "AllowUninstall"),
    };
    let remove_stub_result: Result<(), AppError> = (|| {
        if stub_file_created {
            let stub_executable = stub_dir.join("MicrosoftEdge.exe");
            fs::remove_file(&stub_executable)
                .map_err(|error| AppError::new(format!("删除兼容文件失败：{error}")))?;
        }
        if stub_dir_created {
            fs::remove_dir(&stub_dir)
                .map_err(|error| AppError::new(format!("删除兼容目录失败：{error}")))?;
        }
        Ok(())
    })();
    match (run_result, restore_flag_result, remove_stub_result) {
        (Ok(()), Ok(()), Ok(())) => Ok(
            "Edge 强制卸载完成。该卸载不可通过注册表备份回滚；请重新启动 Windows 使组件状态完全生效。"
                .to_owned(),
        ),
        (Err(operation), flag, stub) => Err(AppError::new(format!(
            "Edge 卸载未完整完成：{operation}{}{}",
            flag.err()
                .map(|error| format!("；恢复 AllowUninstall 失败：{error}"))
                .unwrap_or_default(),
            stub.err()
                .map(|error| format!("；清理兼容目录失败：{error}"))
                .unwrap_or_default()
        ))),
        (Ok(()), Err(flag), stub) => Err(AppError::new(format!(
            "Edge 已卸载，但恢复 AllowUninstall 失败：{flag}{}",
            stub.err()
                .map(|error| format!("；清理兼容目录失败：{error}"))
                .unwrap_or_default()
        ))),
        (Ok(()), Ok(()), Err(stub)) => Err(AppError::new(format!(
            "Edge 已卸载，但清理兼容目录失败：{stub}"
        ))),
    }
}

#[cfg(windows)]
fn parse_edge_uninstall_command(
    command: &str,
) -> Result<(std::path::PathBuf, Vec<String>), AppError> {
    let command = command.trim();
    let Some(quoted) = command.strip_prefix('"') else {
        return Err(AppError::new(
            "Edge UninstallString 必须以引号包裹程序路径；为避免参数注入，拒绝执行。",
        ));
    };
    let Some((executable, remainder)) = quoted.split_once('"') else {
        return Err(AppError::new("Edge UninstallString 引号不匹配。"));
    };
    if executable.is_empty() || executable.contains('"') || executable.contains('\0') {
        return Err(AppError::new("Edge UninstallString 中的程序路径无效。"));
    }
    let mut arguments = Vec::new();
    for argument in remainder.split_whitespace() {
        if !matches!(
            argument.to_ascii_lowercase().as_str(),
            "--uninstall" | "--msedge" | "--system-level" | "--verbose-logging"
        ) {
            return Err(AppError::new(format!(
                "Edge UninstallString 含未知参数 {argument:?}；拒绝执行。"
            )));
        }
        arguments.push(argument.to_owned());
    }
    if !arguments
        .iter()
        .any(|argument| argument.eq_ignore_ascii_case("--uninstall"))
    {
        return Err(AppError::new("Edge UninstallString 缺少 --uninstall。"));
    }
    Ok((std::path::PathBuf::from(executable), arguments))
}

#[cfg(windows)]
fn remove_edge_shortcuts() -> Result<(), AppError> {
    use std::fs;
    use windows::Win32::UI::Shell::{
        FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_PublicDesktop, FOLDERID_RoamingAppData,
    };

    let common_programs = known_folder_path(&FOLDERID_CommonPrograms)?;
    let roaming = known_folder_path(&FOLDERID_RoamingAppData)?;
    let public_desktop = known_folder_path(&FOLDERID_PublicDesktop)?;
    let user_desktop = known_folder_path(&FOLDERID_Desktop)?;
    let candidates = [
        common_programs.join("Microsoft Edge.lnk"),
        roaming.join(r"Microsoft\Internet Explorer\Quick Launch\Microsoft Edge.lnk"),
        roaming.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Microsoft Edge.lnk"),
        roaming.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\Tombstones\Microsoft Edge.lnk"),
        public_desktop.join("Microsoft Edge.lnk"),
        user_desktop.join("Microsoft Edge.lnk"),
    ];
    for path in candidates {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_file() || metadata.file_type().is_symlink() => {
                fs::remove_file(&path).map_err(|error| {
                    AppError::new(format!(
                        "删除 Edge 快捷方式 {} 失败：{error}",
                        path.display()
                    ))
                })?;
            }
            Ok(_) => {
                return Err(AppError::new(format!(
                    "Edge 快捷方式路径不是普通文件：{}",
                    path.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(AppError::new(format!(
                    "检查 Edge 快捷方式 {} 失败：{error}",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
fn remove_edge_autostart_values() -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegDeleteValueW, HKEY_CURRENT_USER, KEY_SET_VALUE};

    const VALUES: [(&str, &str); 4] = [
        (
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            "MicrosoftEdgeAutoLaunch_A9F6DCE4ABADF4F51CF45CD7129E3C6C",
        ),
        (
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            "Microsoft Edge Update",
        ),
        (
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            "MicrosoftEdgeAutoLaunch_A9F6DCE4ABADF4F51CF45CD7129E3C6C",
        ),
        (
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            "Microsoft Edge Update",
        ),
    ];
    for (path, name) in VALUES {
        let Some(key) = open_registry_key_optional(HKEY_CURRENT_USER, path, KEY_SET_VALUE)? else {
            continue;
        };
        let name_wide = to_wide(name);
        let status = unsafe { RegDeleteValueW(key.0, PCWSTR::from_raw(name_wide.as_ptr())) };
        if status.0 != 0 && status.0 != ERROR_FILE_NOT_FOUND.0 {
            return Err(AppError::new(format!(
                "删除 Edge 自启动项 {path}\\{name} 失败（Windows 错误 {}）。",
                status.0
            )));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn read_string_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<Option<String>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegGetValueW, REG_SZ, RRF_RT_REG_SZ};

    let name_wide = to_wide(name);
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(name_wide.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Edge 注册表值 {name} 失败（错误 {}）。",
            status.0
        )));
    }
    let mut data = vec![0u16; bytes.div_ceil(2) as usize];
    let mut value_type = REG_SZ;
    let status = unsafe {
        RegGetValueW(
            key,
            PCWSTR::null(),
            PCWSTR::from_raw(name_wide.as_ptr()),
            RRF_RT_REG_SZ,
            Some(&mut value_type),
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Edge 注册表值 {name} 失败（错误 {}）。",
            status.0
        )));
    }
    let end = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    Ok(Some(String::from_utf16_lossy(&data[..end])))
}

#[cfg(windows)]
fn set_empty_string_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<(), AppError> {
    set_string_value(key, name, "")
}

#[cfg(windows)]
fn set_string_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
    value: &str,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegSetValueExW, REG_SZ};
    let name_wide = to_wide(name);
    let data = to_wide(value);
    let bytes = std::mem::size_of_val(data.as_slice()) as u32;
    let data_bytes =
        unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), bytes as usize) };
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            0,
            REG_SZ,
            Some(data_bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "写入 Edge 注册表值 {name} 失败（错误 {}）。",
            status.0
        )))
    }
}

#[cfg(windows)]
fn delete_optional_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteValueW;
    let name_wide = to_wide(name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name_wide.as_ptr())) };
    if status.0 == 0 || status.0 == ERROR_FILE_NOT_FOUND.0 {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "恢复 Edge 注册表值 {name} 失败（错误 {}）。",
            status.0
        )))
    }
}

#[cfg(windows)]
fn open_registry_key_optional(
    root: windows::Win32::System::Registry::HKEY,
    path: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<Option<RegistryKey>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::RegOpenKeyExW;
    let path_wide = to_wide(path);
    let mut handle = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(path_wide.as_ptr()),
            0,
            access,
            &mut handle,
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 || status.0 == ERROR_PATH_NOT_FOUND.0 {
        Ok(None)
    } else if status.0 == 0 {
        Ok(Some(RegistryKey(handle)))
    } else {
        Err(AppError::new(format!(
            "打开 Edge 注册表项 {path} 失败（Windows 错误 {}）。",
            status.0
        )))
    }
}

#[cfg(windows)]
fn create_registry_key(
    root: windows::Win32::System::Registry::HKEY,
    path: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<RegistryKey, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCreateKeyExW, REG_OPTION_NON_VOLATILE};
    let path_wide = to_wide(path);
    let mut handle = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR::from_raw(path_wide.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            access,
            None,
            &mut handle,
            None,
        )
    };
    if status.0 == 0 {
        Ok(RegistryKey(handle))
    } else {
        Err(AppError::new(format!(
            "创建 Edge 注册表项 {path} 失败（Windows 错误 {}）。",
            status.0
        )))
    }
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn known_folder_path(folder_id: &windows::core::GUID) -> Result<std::path::PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let pointer = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) }
        .map_err(|error| AppError::new(format!("无法获取 Windows 系统目录：{error}")))?;
    let mut length = 0usize;
    unsafe {
        while *pointer.0.add(length) != 0 {
            length += 1;
        }
    }
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(unsafe {
        std::slice::from_raw_parts(pointer.0, length)
    }));
    unsafe { CoTaskMemFree(Some(pointer.0.cast())) };
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{force_remove_microsoft_edge, WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION};

    #[test]
    fn edge_removal_requires_explicit_confirmation_before_platform_access() {
        assert!(
            force_remove_microsoft_edge(false, WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION).is_err()
        );
        assert!(force_remove_microsoft_edge(true, "").is_err());
        #[cfg(not(windows))]
        assert!(
            force_remove_microsoft_edge(true, WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION)
                .unwrap_err()
                .to_string()
                .contains("仅支持 Windows")
        );
    }

    #[cfg(windows)]
    #[test]
    fn edge_uninstaller_parser_rejects_unquoted_paths_and_unknown_arguments() {
        assert!(super::parse_edge_uninstall_command(
            r#""C:\Program Files (x86)\Microsoft\Edge\Application\123\Installer\setup.exe" --uninstall --msedge --system-level"#
        )
        .is_ok());
        assert!(super::parse_edge_uninstall_command(
            r#"C:\Program Files\Microsoft\Edge\Application\setup.exe --uninstall"#
        )
        .is_err());
        assert!(super::parse_edge_uninstall_command(
            r#""C:\Program Files\Microsoft\Edge\Application\setup.exe" --uninstall & calc.exe"#
        )
        .is_err());
    }
}
