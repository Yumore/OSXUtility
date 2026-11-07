use app_core::error::AppError;
use app_core::user_data_migration::{
    UserDataMigrationAudit, UserDataMigrationItem, UserDataMigrationProvider,
    UserDataMigrationStatus,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsUserDataMigration;

impl UserDataMigrationProvider for WindowsUserDataMigration {
    fn run(&self, target_drive: &str, apply: bool) -> Result<UserDataMigrationAudit, AppError> {
        #[cfg(windows)]
        {
            scan_user_data_migration(target_drive, apply)
        }
        #[cfg(not(windows))]
        {
            let _ = (target_drive, apply);
            Err(AppError::new("用户目录迁移目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn scan_user_data_migration(
    target_drive: &str,
    apply: bool,
) -> Result<UserDataMigrationAudit, AppError> {
    let target_root = validate_target_drive(target_drive)?;
    if apply && !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("执行用户目录迁移需要以管理员身份运行。"));
    }
    let profile =
        std::env::var("USERPROFILE").map_err(|_| AppError::new("无法读取当前用户配置目录。"))?;
    let user_name = std::path::Path::new(&profile)
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| AppError::new("无法解析当前用户名。"))?;
    let target_base = join_windows_path(&join_windows_path(&target_root, "UserData"), user_name);
    let specifications = [
        ("Desktop", "Desktop", "Desktop"),
        (
            "Downloads",
            "Downloads",
            "{374DE290-123F-4565-9164-39C4925E467B}",
        ),
        ("Documents", "Documents", "Personal"),
        ("Favorites", "Favorites", "Favorites"),
        ("Pictures", "Pictures", "My Pictures"),
        ("Music", "Music", "My Music"),
        ("Videos", "Videos", "My Video"),
    ];
    let mut items = Vec::with_capacity(specifications.len());
    for (label, folder, shell_name) in specifications {
        let fallback = join_windows_path(&profile, folder);
        let source_path = read_shell_folder(shell_name)
            .map(|path| expand_environment(&path))
            .filter(|path| !path.trim().is_empty())
            .unwrap_or(fallback);
        let target_path = join_windows_path(&target_base, folder);
        let source_exists = std::path::Path::new(&source_path).is_dir();
        let target_exists = std::path::Path::new(&target_path).is_dir();
        let same_path = comparable_path(&source_path) == comparable_path(&target_path);
        let source_is_profile = comparable_path(&source_path) == comparable_path(&profile);
        let paths_overlap = paths_overlap(&source_path, &target_path);
        let unsafe_source =
            !same_path && (source_is_profile || is_drive_root(&source_path) || paths_overlap);
        let size_path = if unsafe_source {
            None
        } else if source_exists {
            Some(source_path.as_str())
        } else if target_exists {
            Some(target_path.as_str())
        } else {
            None
        };
        let size = match size_path {
            Some(path) => directory_size(path),
            None => Ok(0),
        };
        let (status, byte_count, message) = match size {
            Err(error) => (
                UserDataMigrationStatus::Failure,
                0,
                format!("Could not inspect directory size: {error}"),
            ),
            Ok(_) if unsafe_source => (
                UserDataMigrationStatus::Failure,
                0,
                "Source and destination overlap or source is a protected root; migration is blocked."
                    .to_owned(),
            ),
            Ok(byte_count) if !source_exists && target_exists => (
                UserDataMigrationStatus::AlreadyOnTarget,
                byte_count,
                "Source folder is absent and the destination already exists.".to_owned(),
            ),
            Ok(_) if !source_exists => (
                UserDataMigrationStatus::Skipped,
                0,
                "Source folder does not exist.".to_owned(),
            ),
            Ok(byte_count) if same_path => (
                UserDataMigrationStatus::AlreadyOnTarget,
                byte_count,
                "Source already matches the selected destination.".to_owned(),
            ),
            Ok(byte_count) if target_exists => (
                UserDataMigrationStatus::Failure,
                byte_count,
                "Destination already exists; it must be reviewed before migration.".to_owned(),
            ),
            Ok(byte_count) => (
                UserDataMigrationStatus::Preview,
                byte_count,
                "Would copy, verify, and register this folder after explicit authorization."
                    .to_owned(),
            ),
        };
        let mut item = UserDataMigrationItem {
            label: label.to_owned(),
            source_path,
            target_path,
            status,
            byte_count,
            message,
        };
        if apply {
            apply_user_data_item(&mut item, shell_name, &target_root)?;
        }
        items.push(item);
    }
    Ok(UserDataMigrationAudit {
        target_drive: target_root,
        apply_requested: apply,
        items,
    })
}

#[cfg(windows)]
fn validate_target_drive(target_drive: &str) -> Result<String, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let trimmed = target_drive.trim().trim_matches('"');
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return Err(AppError::new("目标必须是已就绪的固定盘符，例如 D:\\。"));
    }
    let target_root = format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
    let wide = to_wide(&target_root);
    if unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) } != 3 {
        return Err(AppError::new("目标必须是已就绪的固定盘。"));
    }
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    if target_root[..1].eq_ignore_ascii_case(&system_drive[..1]) {
        return Err(AppError::new("用户目录迁移目标不能是系统盘。"));
    }
    Ok(target_root)
}

#[cfg(windows)]
fn apply_user_data_item(
    item: &mut UserDataMigrationItem,
    shell_name: &str,
    target_root: &str,
) -> Result<(), AppError> {
    let result = apply_user_data_item_inner(item, shell_name, target_root);
    match result {
        Ok((status, message)) => {
            item.status = status;
            item.message = message;
        }
        Err(error) => {
            item.status = UserDataMigrationStatus::Failure;
            item.message = error.to_string();
        }
    }
    Ok(())
}

#[cfg(windows)]
fn apply_user_data_item_inner(
    item: &UserDataMigrationItem,
    shell_name: &str,
    target_root: &str,
) -> Result<(UserDataMigrationStatus, String), AppError> {
    match item.status {
        UserDataMigrationStatus::Skipped => {
            return Ok((item.status, item.message.clone()));
        }
        UserDataMigrationStatus::Failure => {
            return Ok((item.status, item.message.clone()));
        }
        UserDataMigrationStatus::Success | UserDataMigrationStatus::Partial => {
            return Ok((item.status, item.message.clone()));
        }
        UserDataMigrationStatus::Preview | UserDataMigrationStatus::AlreadyOnTarget => {}
    }

    let source = std::path::Path::new(&item.source_path);
    let target = std::path::Path::new(&item.target_path);
    if item.status == UserDataMigrationStatus::AlreadyOnTarget {
        if source.exists() && is_reparse_point(source)? {
            let resolved_source = std::fs::canonicalize(source)
                .map_err(|error| AppError::new(format!("无法解析现有用户目录链接：{error}")))?;
            let resolved_target = std::fs::canonicalize(target)
                .map_err(|error| AppError::new(format!("无法解析用户目录迁移目标：{error}")))?;
            if comparable_path(&resolved_source.to_string_lossy())
                != comparable_path(&resolved_target.to_string_lossy())
            {
                return Err(AppError::new("现有目录链接指向其他位置，已保留原状。"));
            }
            write_and_verify_shell_folder(shell_name, &item.target_path)?;
            if let Err(error) = std::fs::remove_dir(source) {
                return Ok((
                    UserDataMigrationStatus::Partial,
                    format!("注册表已指向并验证目标，但清理旧目录链接失败：{error}"),
                ));
            }
            return Ok((
                UserDataMigrationStatus::Success,
                "Existing migrated directory was verified and registered.".to_owned(),
            ));
        }
        write_and_verify_shell_folder(shell_name, &item.target_path)?;
        return Ok((
            UserDataMigrationStatus::Success,
            "Existing destination was registered and verified.".to_owned(),
        ));
    }

    if !source.is_dir() {
        return Err(AppError::new("源目录已不存在，未执行迁移。"));
    }
    if is_reparse_point(source)? {
        return Err(AppError::new(
            "源目录本身是重解析点，为避免跨目录操作已保留原状。",
        ));
    }
    if target.exists() {
        return Err(AppError::new(format!(
            "目标目录已存在：{}",
            item.target_path
        )));
    }
    ensure_no_reparse_ancestors(target)?;
    if tree_has_reparse_point(source)? {
        return Err(AppError::new(
            "源目录包含重解析点，为避免跨目录复制已保留原状。",
        ));
    }
    let source_manifest = collect_manifest(source)?;
    let required_bytes = item.byte_count.saturating_add(268_435_456);
    let available_bytes = available_bytes(target_root)?;
    if available_bytes < required_bytes {
        return Err(AppError::new(format!(
            "目标盘空间不足：需要 {required_bytes} 字节，可用 {available_bytes} 字节。"
        )));
    }

    let target_parent = target
        .parent()
        .ok_or_else(|| AppError::new("无法解析目标目录的父目录。"))?;
    std::fs::create_dir_all(target_parent)
        .map_err(|error| AppError::new(format!("创建目标父目录失败：{error}")))?;
    ensure_no_reparse_ancestors(target)?;
    let robocopy = robocopy_path()?;
    std::fs::create_dir(target)
        .map_err(|error| AppError::new(format!("创建目标目录失败或目标已存在：{error}")))?;
    let output = crate::run_hidden_output(
        std::process::Command::new(&robocopy)
            .arg(source)
            .arg(target)
            .args(["/E", "/COPY:DAT", "/R:1", "/W:1", "/NJH", "/NJS", "/NP"]),
        &robocopy,
    );
    let robocopy_status = match output {
        Ok(output) => output.status,
        Err(error) => {
            let cleanup_error = std::fs::remove_dir(target).err();
            return Err(match cleanup_error {
                Some(cleanup_error) => AppError::new(format!(
                    "启动 robocopy 失败：{error}；清理空目标目录失败：{cleanup_error}"
                )),
                None => AppError::new(format!("启动 robocopy 失败：{error}")),
            });
        }
    };
    let robocopy_code = robocopy_status.code().unwrap_or(16);
    if robocopy_code >= 8 {
        let cleanup_error = std::fs::remove_dir_all(target).err();
        return Err(match cleanup_error {
            Some(cleanup_error) => AppError::new(format!(
                "robocopy 复制失败（退出码 {robocopy_code}）；源目录保留，临时目标清理失败：{cleanup_error}"
            )),
            None => AppError::new(format!(
                "robocopy 复制失败（退出码 {robocopy_code}）；源目录保留。"
            )),
        });
    }

    let target_manifest = match collect_manifest(target) {
        Ok(manifest) => manifest,
        Err(error) => {
            let cleanup_error = std::fs::remove_dir_all(target).err();
            return Err(match cleanup_error {
                Some(cleanup_error) => AppError::new(format!(
                    "复制目标清单读取失败：{error}；清理临时目标失败：{cleanup_error}"
                )),
                None => error,
            });
        }
    };
    if source_manifest != target_manifest {
        let cleanup_error = std::fs::remove_dir_all(target).err();
        return Err(match cleanup_error {
            Some(cleanup_error) => AppError::new(format!(
                "复制后 SHA-256 清单不匹配；源目录保留，临时目标清理失败：{cleanup_error}"
            )),
            None => AppError::new("复制后 SHA-256 清单不匹配；源目录保留，迁移已停止。"),
        });
    }
    let latest_source_manifest = match collect_manifest(source) {
        Ok(manifest) => manifest,
        Err(error) => {
            let cleanup_error = std::fs::remove_dir_all(target).err();
            return Err(match cleanup_error {
                Some(cleanup_error) => AppError::new(format!(
                    "复制验证后读取源目录失败，源目录保留：{error}；清理临时目标失败：{cleanup_error}"
                )),
                None => AppError::new(format!("复制验证后读取源目录失败，源目录保留：{error}")),
            });
        }
    };
    if source_manifest != latest_source_manifest {
        let cleanup_error = std::fs::remove_dir_all(target).err();
        return Err(match cleanup_error {
            Some(cleanup_error) => AppError::new(format!(
                "复制期间源文件发生变化，停止迁移；清理临时目标失败：{cleanup_error}"
            )),
            None => AppError::new("复制期间源文件发生变化，停止迁移并保留源目录。"),
        });
    }
    let registry_snapshots = match write_and_verify_shell_folder(shell_name, &item.target_path) {
        Ok(snapshots) => snapshots,
        Err(error) => {
            return Err(match std::fs::remove_dir_all(target) {
                Ok(()) => error,
                Err(cleanup_error) => AppError::new(format!(
                    "注册表更新失败：{error}；清理已校验的目标副本失败：{cleanup_error}"
                )),
            });
        }
    };
    match collect_manifest(source) {
        Ok(current_manifest) if current_manifest == source_manifest => {}
        Ok(_) => {
            let registry_restore = registry_snapshots
                .iter()
                .try_for_each(restore_registry_snapshot);
            return Ok((
                UserDataMigrationStatus::Partial,
                match registry_restore {
                    Ok(()) => "切换期间源目录发生变化，已恢复原注册表值并保留源目录与已验证副本。"
                        .to_owned(),
                    Err(error) => format!(
                        "源目录在切换期间发生变化，源目录已保留；恢复原注册表值失败：{error}"
                    ),
                },
            ));
        }
        Err(error) => {
            let registry_restore = registry_snapshots
                .iter()
                .try_for_each(restore_registry_snapshot);
            return Ok((
                UserDataMigrationStatus::Partial,
                match registry_restore {
                    Ok(()) => format!(
                        "切换后无法再次校验源目录，已恢复原注册表值并保留源目录与副本：{error}"
                    ),
                    Err(restore_error) => format!(
                        "切换后无法再次校验源目录，源目录与副本均已保留；恢复原注册表失败：{restore_error}"
                    ),
                },
            ));
        }
    }
    if let Err(error) = std::fs::remove_dir_all(source) {
        return Ok((
            UserDataMigrationStatus::Partial,
            format!("目标已复制并验证，注册表已指向目标，但原目录清理失败：{error}"),
        ));
    }
    Ok((
        UserDataMigrationStatus::Success,
        "Copied, SHA-256 verified, registered, and removed the original directory.".to_owned(),
    ))
}

#[cfg(windows)]
fn is_reparse_point(path: &std::path::Path) -> Result<bool, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = to_wide(&path.to_string_lossy());
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        return Err(AppError::new(format!(
            "读取目录属性失败：{}",
            path.display()
        )));
    }
    Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &std::path::Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(component) = current {
        if component.exists() {
            if !component.is_dir() {
                return Err(AppError::new(format!(
                    "目标路径组件不是目录：{}",
                    component.display()
                )));
            }
            if is_reparse_point(component)? {
                return Err(AppError::new(format!(
                    "目标路径经过重解析点：{}",
                    component.display()
                )));
            }
        }
        current = component.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn tree_has_reparse_point(root: &std::path::Path) -> Result<bool, AppError> {
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory)
            .map_err(|error| AppError::new(format!("读取源目录失败：{error}")))?
        {
            let entry =
                entry.map_err(|error| AppError::new(format!("读取源目录项失败：{error}")))?;
            if is_reparse_point(&entry.path())? {
                return Ok(true);
            }
            if entry
                .file_type()
                .map_err(|error| AppError::new(format!("读取源目录项类型失败：{error}")))?
                .is_dir()
            {
                pending.push(entry.path());
            }
        }
    }
    Ok(false)
}

#[cfg(windows)]
fn collect_manifest(
    root: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, (u64, String)>, AppError> {
    let mut manifest = std::collections::BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory)
            .map_err(|error| AppError::new(format!("读取清单目录失败：{error}")))?
        {
            let entry =
                entry.map_err(|error| AppError::new(format!("读取清单目录项失败：{error}")))?;
            let path = entry.path();
            if is_reparse_point(&path)? {
                return Err(AppError::new("清单中检测到重解析点。"));
            }
            if entry
                .file_type()
                .map_err(|error| AppError::new(format!("读取清单项类型失败：{error}")))?
                .is_dir()
            {
                pending.push(path);
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|error| AppError::new(format!("生成相对路径失败：{error}")))?
                .to_string_lossy()
                .replace('/', "\\");
            let metadata = entry
                .metadata()
                .map_err(|error| AppError::new(format!("读取文件大小失败：{error}")))?;
            let digest = crate::sha256::sha256_file(&path)?;
            manifest.insert(relative.to_lowercase(), (metadata.len(), digest));
        }
    }
    Ok(manifest)
}

#[cfg(windows)]
fn available_bytes(root: &str) -> Result<u64, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide = to_wide(root);
    let mut available = 0u64;
    let status = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(wide.as_ptr()),
            Some(&mut available),
            None,
            None,
        )
    };
    if !status.as_bool() {
        return Err(AppError::new("读取目标盘可用空间失败。"));
    }
    Ok(available)
}

#[cfg(windows)]
fn robocopy_path() -> Result<std::path::PathBuf, AppError> {
    let system_root =
        std::env::var("SystemRoot").map_err(|_| AppError::new("无法读取 Windows 系统目录。"))?;
    let path = std::path::Path::new(&system_root)
        .join("System32")
        .join("robocopy.exe");
    if !path.is_file() {
        return Err(AppError::new("系统未找到 robocopy.exe。"));
    }
    Ok(path)
}

#[cfg(windows)]
fn read_shell_folder(name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE,
    };
    let subkey =
        to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
    let value_name = to_wide(name);
    let mut key = windows::Win32::System::Registry::HKEY(0);
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 != 0 {
        return None;
    }
    let value = (|| {
        let mut value_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let size_status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR::from_raw(value_name.as_ptr()),
                None,
                Some(&mut value_type),
                None,
                Some(&mut size),
            )
        };
        if size_status.0 != 0 || !(2..=65_536).contains(&size) {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        let query_status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR::from_raw(value_name.as_ptr()),
                None,
                Some(&mut value_type),
                Some(buffer.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if query_status.0 != 0 {
            return None;
        }
        let wide = buffer[..size as usize]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|character| *character != 0)
            .collect::<Vec<_>>();
        String::from_utf16(&wide).ok()
    })();
    unsafe {
        RegCloseKey(key);
    }
    value
}

#[cfg(windows)]
#[derive(Clone)]
struct RegistryValueSnapshot {
    key_path: &'static str,
    name: String,
    existed: bool,
    value_type: u32,
    data: Vec<u8>,
}

#[cfg(windows)]
fn write_and_verify_shell_folder(
    name: &str,
    path: &str,
) -> Result<Vec<RegistryValueSnapshot>, AppError> {
    let key_paths = [
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
        "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders",
    ];
    let snapshots = key_paths
        .iter()
        .map(|key_path| read_registry_snapshot(key_path, name))
        .collect::<Result<Vec<_>, _>>()?;
    let update = (|| {
        write_registry_string(key_paths[0], name, path, 2)?;
        write_registry_string(key_paths[1], name, path, 1)?;
        for snapshot in &snapshots {
            let actual = read_registry_snapshot(snapshot.key_path, name)?;
            let actual_path = decode_registry_string(&actual.data)?;
            if comparable_path(&expand_environment(&actual_path)) != comparable_path(path) {
                return Err(AppError::new(format!(
                    "注册表值回读验证失败：{}\\{}",
                    snapshot.key_path, name
                )));
            }
        }
        Ok(())
    })();
    if let Err(error) = update {
        let rollback = snapshots.iter().try_for_each(restore_registry_snapshot);
        if let Err(rollback_error) = rollback {
            return Err(AppError::new(format!(
                "注册表写入失败：{error}；恢复原值也失败：{rollback_error}"
            )));
        }
        return Err(error);
    }
    Ok(snapshots)
}

#[cfg(windows)]
fn read_registry_snapshot(
    key_path: &'static str,
    name: &str,
) -> Result<RegistryValueSnapshot, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE,
    };
    let subkey = to_wide(key_path);
    let value_name = to_wide(name);
    let mut key = windows::Win32::System::Registry::HKEY(0);
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if open.0 == 2 {
        return Ok(RegistryValueSnapshot {
            key_path,
            name: name.to_owned(),
            existed: false,
            value_type: 0,
            data: Vec::new(),
        });
    }
    if open.0 != 0 {
        return Err(AppError::new(format!(
            "打开注册表键失败：{key_path}（{}）",
            open.0
        )));
    }
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let query_size = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if query_size.0 == 2 {
        unsafe { RegCloseKey(key) };
        return Ok(RegistryValueSnapshot {
            key_path,
            name: name.to_owned(),
            existed: false,
            value_type: 0,
            data: Vec::new(),
        });
    }
    if query_size.0 != 0 || size > 65_536 {
        unsafe { RegCloseKey(key) };
        return Err(AppError::new(format!(
            "读取注册表值失败：{key_path}\\{name}（{}）",
            query_size.0
        )));
    }
    let mut data = vec![0u8; size as usize];
    let query = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe { RegCloseKey(key) };
    if query.0 != 0 {
        return Err(AppError::new(format!(
            "读取注册表数据失败：{key_path}\\{name}（{}）",
            query.0
        )));
    }
    data.truncate(size as usize);
    Ok(RegistryValueSnapshot {
        key_path,
        name: name.to_owned(),
        existed: true,
        value_type: value_type.0,
        data,
    })
}

#[cfg(windows)]
fn write_registry_string(
    key_path: &str,
    name: &str,
    value: &str,
    value_type: u32,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPEN_CREATE_OPTIONS, REG_VALUE_TYPE,
    };
    let subkey = to_wide(key_path);
    let value_name = to_wide(name);
    let mut key = windows::Win32::System::Registry::HKEY(0);
    let open = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if open.0 != 0 {
        return Err(AppError::new(format!(
            "创建或打开注册表键失败：{key_path}（{}）",
            open.0
        )));
    }
    let data = value
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            0,
            REG_VALUE_TYPE(value_type),
            Some(&data),
        )
    };
    unsafe { RegCloseKey(key) };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "写入注册表值失败：{key_path}\\{name}（{}）",
            status.0
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn restore_registry_snapshot(snapshot: &RegistryValueSnapshot) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY_CURRENT_USER,
        KEY_WRITE, REG_OPEN_CREATE_OPTIONS, REG_VALUE_TYPE,
    };
    let subkey = to_wide(snapshot.key_path);
    let value_name = to_wide(&snapshot.name);
    let mut key = windows::Win32::System::Registry::HKEY(0);
    let open = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if open.0 != 0 {
        return Err(AppError::new(format!(
            "恢复注册表键失败：{}（{}）",
            snapshot.key_path, open.0
        )));
    }
    let status = unsafe {
        if snapshot.existed {
            RegSetValueExW(
                key,
                PCWSTR::from_raw(value_name.as_ptr()),
                0,
                REG_VALUE_TYPE(snapshot.value_type),
                Some(&snapshot.data),
            )
        } else {
            RegDeleteValueW(key, PCWSTR::from_raw(value_name.as_ptr()))
        }
    };
    unsafe { RegCloseKey(key) };
    if status.0 != 0 && !(status.0 == 2 && !snapshot.existed) {
        return Err(AppError::new(format!(
            "恢复注册表值失败：{}\\{}（{}）",
            snapshot.key_path, snapshot.name, status.0
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn decode_registry_string(data: &[u8]) -> Result<String, AppError> {
    let wide = data
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|character| *character != 0)
        .collect::<Vec<_>>();
    String::from_utf16(&wide).map_err(|error| AppError::new(format!("注册表文本编码无效：{error}")))
}

#[cfg(windows)]
fn expand_environment(path: &str) -> String {
    std::env::vars().fold(path.to_owned(), |value, (key, replacement)| {
        value.replace(&format!("%{key}%"), &replacement)
    })
}

#[cfg(windows)]
fn comparable_path(path: &str) -> String {
    path.trim_end_matches(['\\', '/']).to_lowercase()
}

#[cfg(windows)]
fn paths_overlap(left: &str, right: &str) -> bool {
    let left = comparable_path(left);
    let right = comparable_path(right);
    path_within(&left, &right) || path_within(&right, &left)
}

#[cfg(windows)]
fn path_within(candidate: &str, root: &str) -> bool {
    candidate == root || candidate.starts_with(&(root.to_owned() + "\\"))
}

#[cfg(windows)]
fn is_drive_root(path: &str) -> bool {
    let normalized = path.trim_end_matches(['\\', '/']);
    normalized.len() == 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':'
}

#[cfg(windows)]
fn join_windows_path(root: &str, child: &str) -> String {
    format!(
        "{}\\{}",
        root.trim_end_matches(['\\', '/']),
        child.trim_matches(['\\', '/'])
    )
}

#[cfg(windows)]
fn directory_size(root: &str) -> std::io::Result<u64> {
    let mut total = 0u64;
    let mut pending = vec![std::path::PathBuf::from(root)];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            let metadata = std::fs::symlink_metadata(entry.path())?;
            let reparse = super::software_move::is_reparse_point_for_migration(&entry.path());
            if reparse {
                continue;
            }
            if metadata.is_dir() {
                pending.push(entry.path());
            } else {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

#[cfg(all(test, windows))]
mod tests {
    use super::{is_drive_root, paths_overlap};

    #[test]
    fn blocks_source_drive_root_that_contains_destination() {
        assert!(paths_overlap(r"D:\", r"D:\UserData\Alice\Documents"));
        assert!(is_drive_root(r"D:\"));
    }

    #[test]
    fn allows_separate_sibling_source_and_destination_paths() {
        assert!(!paths_overlap(
            r"D:\Documents",
            r"D:\UserData\Alice\Documents"
        ));
        assert!(!is_drive_root(r"D:\Documents"));
    }
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}
