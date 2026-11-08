use app_core::error::AppError;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const START_MENU_RELATIVE_PATH: &str =
    "AppData/Local/Packages/Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy/LocalState";
const EMPTY_START_MENU: &[u8] =
    include_bytes!("../../../../../scripts/thirdParty/win11Debloat/Assets/Start/start2.bin");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win11DebloatStartMenuScope {
    CurrentUser,
    AllUsers,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win11DebloatStartMenuAction {
    Clear,
    Replace,
    RestoreLatest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatStartMenuItemResult {
    pub profile: String,
    pub succeeded: bool,
    pub backup: Option<PathBuf>,
    pub message: String,
}

pub const WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION: &str =
    "APPLY-WIN11-DEBLOAT-START-MENU-CURRENT";
pub const WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION: &str =
    "APPLY-WIN11-DEBLOAT-START-MENU-ALL-USERS";
pub const WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION: &str =
    "RESTORE-WIN11-DEBLOAT-START-MENU-CURRENT";
pub const WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION: &str =
    "RESTORE-WIN11-DEBLOAT-START-MENU-ALL-USERS";

pub fn apply_win11_debloat_start_menu(
    scope: Win11DebloatStartMenuScope,
    action: Win11DebloatStartMenuAction,
    template_path: Option<&Path>,
    apply: bool,
    confirmation: &str,
) -> Result<Vec<Win11DebloatStartMenuItemResult>, AppError> {
    if !apply {
        return Err(AppError::new("Win11Debloat 开始菜单操作要求显式 Apply。"));
    }
    let expected = match (scope, action) {
        (Win11DebloatStartMenuScope::CurrentUser, Win11DebloatStartMenuAction::RestoreLatest) => {
            WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::AllUsers, Win11DebloatStartMenuAction::RestoreLatest) => {
            WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::CurrentUser, _) => {
            WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::AllUsers, _) => WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION,
    };
    if confirmation != expected {
        return Err(AppError::new(format!(
            "开始菜单操作确认短语不匹配，要求输入：{expected}"
        )));
    }
    if scope == Win11DebloatStartMenuScope::AllUsers && !is_elevated() {
        return Err(AppError::new("处理所有用户的开始菜单需要管理员权限。"));
    }
    if action == Win11DebloatStartMenuAction::Replace && template_path.is_none() {
        return Err(AppError::new("自定义开始菜单替换需要 .bin 模板文件。"));
    }
    let template = if action == Win11DebloatStartMenuAction::Clear {
        None
    } else if action == Win11DebloatStartMenuAction::Replace {
        Some(validated_template(template_path.expect("checked above"))?)
    } else {
        None
    };
    let profiles = profile_roots(scope)?;
    if profiles.is_empty() {
        return Err(AppError::new("没有找到可处理的 Windows 用户配置文件。"));
    }
    let mut results = Vec::new();
    for profile in profiles {
        let name = profile
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("unknown")
            .to_owned();
        let local_state = profile.join(START_MENU_RELATIVE_PATH);
        let result = match action {
            Win11DebloatStartMenuAction::Clear | Win11DebloatStartMenuAction::Replace => {
                let contents = template.as_deref().unwrap_or(EMPTY_START_MENU);
                replace_profile_start_menu(&profile, &local_state, contents)
            }
            Win11DebloatStartMenuAction::RestoreLatest => restore_profile_start_menu(
                &profile,
                &local_state,
                scope == Win11DebloatStartMenuScope::AllUsers
                    && profile
                        .file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case("Default")),
            ),
        };
        match result {
            Ok((backup, message)) => results.push(Win11DebloatStartMenuItemResult {
                profile: name,
                succeeded: true,
                backup,
                message,
            }),
            Err(error) => results.push(Win11DebloatStartMenuItemResult {
                profile: name,
                succeeded: false,
                backup: None,
                message: error.to_string(),
            }),
        }
    }
    Ok(results)
}

fn validated_template(path: &Path) -> Result<Vec<u8>, AppError> {
    if !path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("bin"))
    {
        return Err(AppError::new("开始菜单模板扩展名必须是 .bin。"));
    }
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("无法读取开始菜单模板：{error}")))?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err(AppError::new(
            "开始菜单模板必须是普通文件，不能是链接或目录。",
        ));
    }
    let bytes =
        fs::read(path).map_err(|error| AppError::new(format!("无法读取开始菜单模板：{error}")))?;
    if bytes.is_empty() || bytes.len() > 4 * 1024 * 1024 {
        return Err(AppError::new("开始菜单模板为空或超过 4 MiB。"));
    }
    Ok(bytes)
}

fn replace_profile_start_menu(
    profile: &Path,
    local_state: &Path,
    contents: &[u8],
) -> Result<(Option<PathBuf>, String), AppError> {
    validate_profile_target(profile, local_state)?;
    if !local_state.is_dir() {
        if profile
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Default"))
        {
            fs::create_dir_all(local_state).map_err(|error| {
                AppError::new(format!("无法创建 Default 用户 LocalState：{error}"))
            })?;
        } else {
            return Err(AppError::new(
                "用户的 StartMenu LocalState 目录不存在，已跳过。",
            ));
        }
    }
    validate_profile_target(profile, local_state)?;
    let target = local_state.join("start2.bin");
    ensure_regular_or_missing(&target)?;
    let backup = if target.exists() {
        Some(create_backup(
            local_state,
            &target,
            "Win11Debloat-StartBackup",
        )?)
    } else {
        None
    };
    atomic_replace(local_state, &target, contents)?;
    let message = if backup.is_some() {
        "已替换，原文件已备份。"
    } else {
        "已替换；原文件不存在，因此没有可恢复备份。"
    };
    Ok((backup, message.to_owned()))
}

fn restore_profile_start_menu(
    profile: &Path,
    local_state: &Path,
    reset_default_layout: bool,
) -> Result<(Option<PathBuf>, String), AppError> {
    validate_profile_target(profile, local_state)?;
    if !local_state.is_dir() {
        return Err(AppError::new("用户的 StartMenu LocalState 目录不存在。"));
    }
    if reset_default_layout {
        let target = local_state.join("start2.bin");
        ensure_regular_or_missing(&target)?;
        if target.exists() {
            let safety = create_backup(local_state, &target, "Win11Debloat-StartRestore")?;
            fs::remove_file(&target).map_err(|error| {
                AppError::new(format!("无法恢复 Default 开始菜单默认值：{error}"))
            })?;
            return Ok((
                Some(safety),
                "已移除 Default 配置的 start2.bin，恢复新用户默认布局。".to_owned(),
            ));
        }
        return Ok((None, "Default 配置没有 start2.bin，无需还原。".to_owned()));
    }
    let backup = fs::read_dir(local_state)
        .map_err(|error| AppError::new(format!("无法枚举开始菜单备份：{error}")))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("Win11Debloat-StartBackup-") && name.ends_with(".bak")
                })
        })
        .filter(|path| {
            fs::symlink_metadata(path)
                .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
        })
        .max_by_key(|path| path.file_name().map(|name| name.to_os_string()));
    let backup =
        backup.ok_or_else(|| AppError::new("没有找到该用户的 Win11Debloat 开始菜单备份。"))?;
    let bytes = fs::read(&backup)
        .map_err(|error| AppError::new(format!("无法读取开始菜单备份：{error}")))?;
    let target = local_state.join("start2.bin");
    ensure_regular_or_missing(&target)?;
    let safety = if target.exists() {
        Some(create_backup(
            local_state,
            &target,
            "Win11Debloat-StartRestore",
        )?)
    } else {
        None
    };
    atomic_replace(local_state, &target, &bytes)?;
    Ok((
        safety,
        format!(
            "已从 {} 还原。",
            backup
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("备份")
        ),
    ))
}

fn ensure_regular_or_missing(path: &Path) -> Result<(), AppError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
            Err(AppError::new("目标 start2.bin 不是普通文件，已拒绝覆盖。"))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::new(format!("无法检查 start2.bin：{error}"))),
    }
}

fn create_backup(directory: &Path, source: &Path, prefix: &str) -> Result<PathBuf, AppError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for suffix in 0..100u32 {
        let (year, month, day, hour, minute, second) = utc_components(stamp);
        let timestamp = format!("{year:04}{month:02}{day:02}_{hour:02}{minute:02}{second:02}");
        let name = if suffix == 0 {
            format!("{prefix}-{timestamp}.bak")
        } else {
            format!("{prefix}-{timestamp}_{suffix:03}.bak")
        };
        let destination = directory.join(name);
        match fs::hard_link(source, &destination) {
            Ok(()) => return Ok(destination),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let mut output = match OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)
                {
                    Ok(file) => file,
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => {
                        return Err(AppError::new(format!("无法创建 start2.bin 备份：{error}")));
                    }
                };
                let copy_result = fs::read(source)
                    .and_then(|bytes| output.write_all(&bytes))
                    .and_then(|()| output.sync_all());
                if let Err(error) = copy_result {
                    drop(output);
                    let _ = fs::remove_file(&destination);
                    return Err(AppError::new(format!("无法写入 start2.bin 备份：{error}")));
                }
                return Ok(destination);
            }
        }
    }
    Err(AppError::new("无法生成不冲突的开始菜单备份名称。"))
}

fn utc_components(unix_seconds: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = (unix_seconds / 86_400) as i64;
    let seconds_of_day = unix_seconds % 86_400;
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (
        year as u64,
        month as u64,
        day as u64,
        seconds_of_day / 3_600,
        seconds_of_day % 3_600 / 60,
        seconds_of_day % 60,
    )
}

fn atomic_replace(directory: &Path, target: &Path, contents: &[u8]) -> Result<(), AppError> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = directory.join(format!(".start2-{}-{nonce}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|error| AppError::new(format!("无法创建临时开始菜单文件：{error}")))?;
    if let Err(error) = file.write_all(contents).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(AppError::new(format!("写入临时开始菜单文件失败：{error}")));
    }
    drop(file);
    #[cfg(windows)]
    let replace_result = {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = temp
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination = target
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let result = unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(destination.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if result.as_bool() {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    };
    #[cfg(not(windows))]
    let replace_result = fs::rename(&temp, target);
    if let Err(error) = replace_result {
        let _ = fs::remove_file(&temp);
        return Err(AppError::new(format!("替换 start2.bin 失败：{error}")));
    }
    Ok(())
}

fn validate_profile_target(profile: &Path, local_state: &Path) -> Result<(), AppError> {
    if local_state != profile.join(START_MENU_RELATIVE_PATH) {
        return Err(AppError::new("开始菜单目标路径与用户配置目录不匹配。"));
    }
    let profile_metadata = fs::symlink_metadata(profile)
        .map_err(|error| AppError::new(format!("无法检查用户配置目录：{error}")))?;
    if !profile_metadata.is_dir() || profile_metadata.file_type().is_symlink() {
        return Err(AppError::new("用户配置目录不是普通目录，已拒绝访问。"));
    }
    let canonical_profile = profile
        .canonicalize()
        .map_err(|error| AppError::new(format!("无法规范化用户配置目录：{error}")))?;
    let mut component = profile.to_path_buf();
    for part in Path::new(START_MENU_RELATIVE_PATH).components() {
        component.push(part);
        match fs::symlink_metadata(&component) {
            Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
                return Err(AppError::new(
                    "StartMenu 路径包含链接或非目录组件，已拒绝访问。",
                ));
            }
            Ok(_) => {
                let canonical_component = component.canonicalize().map_err(|error| {
                    AppError::new(format!("无法规范化 StartMenu 路径：{error}"))
                })?;
                if !canonical_component.starts_with(&canonical_profile) {
                    return Err(AppError::new(
                        "StartMenu 路径超出用户配置目录，已拒绝访问。",
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(AppError::new(format!("无法检查 StartMenu 路径：{error}"))),
        }
    }
    Ok(())
}

fn profile_roots(scope: Win11DebloatStartMenuScope) -> Result<Vec<PathBuf>, AppError> {
    #[cfg(windows)]
    {
        let root = profiles_directory()?;
        let mut profiles = match scope {
            Win11DebloatStartMenuScope::CurrentUser => vec![local_profile()?],
            Win11DebloatStartMenuScope::AllUsers => fs::read_dir(&root)
                .map_err(|error| AppError::new(format!("无法枚举用户配置目录：{error}")))?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    fs::symlink_metadata(path).is_ok_and(|metadata| {
                        metadata.is_dir() && !metadata.file_type().is_symlink()
                    }) && (path
                        .file_name()
                        .is_some_and(|name| name.eq_ignore_ascii_case("Default"))
                        || path.join(START_MENU_RELATIVE_PATH).is_dir())
                })
                .collect(),
        };
        if scope == Win11DebloatStartMenuScope::AllUsers {
            let default = root.join("Default");
            if !profiles.iter().any(|path| path == &default) && default.is_dir() {
                profiles.push(default);
            }
        }
        Ok(profiles)
    }
    #[cfg(not(windows))]
    {
        let _ = scope;
        Err(AppError::new("Win11Debloat 开始菜单仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn profiles_directory() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::core::PWSTR;
    use windows::Win32::UI::Shell::GetProfilesDirectoryW;
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    let success = unsafe { GetProfilesDirectoryW(PWSTR(buffer.as_mut_ptr()), &mut length) };
    if !success.as_bool() || length == 0 || length as usize > buffer.len() {
        return Err(AppError::new("无法通过 Windows API 获取用户配置目录。"));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(
        &buffer[..length as usize - 1],
    )))
}

#[cfg(windows)]
fn local_profile() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Profile, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let pointer = unsafe { SHGetKnownFolderPath(&FOLDERID_Profile, KF_FLAG_DEFAULT, None) }
        .map_err(|error| AppError::new(format!("无法获取当前用户配置目录：{error}")))?;
    let mut length = 0usize;
    unsafe {
        while *pointer.0.add(length) != 0 {
            length += 1;
        }
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(unsafe {
        std::slice::from_raw_parts(pointer.0, length)
    }));
    unsafe {
        CoTaskMemFree(Some(pointer.0.cast()));
    }
    Ok(path)
}

#[cfg(windows)]
pub(crate) fn is_elevated() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    unsafe { IsUserAnAdmin().as_bool() }
}

#[cfg(not(windows))]
pub(crate) fn is_elevated() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{
        apply_win11_debloat_start_menu, replace_profile_start_menu, restore_profile_start_menu,
        utc_components, validate_profile_target, Win11DebloatStartMenuAction,
        Win11DebloatStartMenuScope, WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION,
    };
    use std::fs;
    use std::path::Path;

    #[test]
    fn requires_apply_and_scope_specific_confirmation_before_touching_profiles() {
        assert!(apply_win11_debloat_start_menu(
            Win11DebloatStartMenuScope::CurrentUser,
            Win11DebloatStartMenuAction::Clear,
            None,
            false,
            WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION
        )
        .is_err());
        assert!(apply_win11_debloat_start_menu(
            Win11DebloatStartMenuScope::CurrentUser,
            Win11DebloatStartMenuAction::Clear,
            None,
            true,
            "wrong"
        )
        .is_err());
    }

    #[test]
    fn custom_template_requires_a_bin_path_before_profile_access() {
        assert!(apply_win11_debloat_start_menu(
            Win11DebloatStartMenuScope::CurrentUser,
            Win11DebloatStartMenuAction::Replace,
            None,
            true,
            WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION
        )
        .unwrap_err()
        .to_string()
        .contains("模板"));
    }

    #[test]
    fn replacement_creates_backup_and_restore_latest_recovers_original_bytes() {
        let profile = std::env::temp_dir().join(format!(
            "antidefender-start-menu-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let local_state = profile.join(super::START_MENU_RELATIVE_PATH);
        fs::create_dir_all(&local_state).unwrap();
        let target = local_state.join("start2.bin");
        fs::write(&target, b"old-layout").unwrap();

        let (backup, _) = replace_profile_start_menu(&profile, &local_state, b"new-layout")
            .expect("replacement succeeds in isolated profile");
        assert!(backup.as_ref().is_some_and(|path| path.is_file()));
        assert_eq!(fs::read(&target).unwrap(), b"new-layout");

        let (safety, _) = restore_profile_start_menu(&profile, &local_state, false)
            .expect("latest backup restores original layout");
        assert_eq!(fs::read(&target).unwrap(), b"old-layout");
        let safety = safety.expect("current layout is preserved before restoring");
        assert_eq!(fs::read(safety).unwrap(), b"new-layout");
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn start_menu_operation_rejects_a_target_outside_the_profile() {
        let profile = Path::new(r"C:\Users\Example");
        let outside = Path::new(
            r"C:\Users\Other\AppData\Local\Packages\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\LocalState",
        );
        assert!(validate_profile_target(profile, outside).is_err());
    }

    #[test]
    fn default_profile_restore_removes_layout_but_keeps_a_safety_copy() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-start-menu-default-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let profile = root.join("Default");
        let local_state = profile.join(super::START_MENU_RELATIVE_PATH);
        fs::create_dir_all(&local_state).unwrap();
        fs::write(local_state.join("start2.bin"), b"custom-default").unwrap();
        let (safety, message) = restore_profile_start_menu(&profile, &local_state, true)
            .expect("Default profile can return to the system layout");
        assert!(message.contains("默认布局"));
        assert!(!local_state.join("start2.bin").exists());
        assert_eq!(fs::read(safety.unwrap()).unwrap(), b"custom-default");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn backup_timestamp_uses_legacy_sortable_calendar_format() {
        assert_eq!(utc_components(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(utc_components(1_704_067_200), (2024, 1, 1, 0, 0, 0));
    }
}
