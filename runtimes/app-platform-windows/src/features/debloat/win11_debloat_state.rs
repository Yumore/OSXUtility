use app_core::error::AppError;
use app_core::win11_debloat_state::is_win11_debloat_registry_feature_applied as evaluate_registry_state;
use app_core::win11_debloat_state::{
    win11_debloat_all_features_enabled, Win11DebloatSystemFeatureState as FeatureState,
    Win11DebloatSystemStateContext,
};
use std::collections::BTreeMap;

use crate::win11_debloat_catalog::Win11DebloatResources;

#[cfg(any(windows, test))]
const WIDGET_PACKAGE_IDS: [&str; 3] = [
    "Microsoft.StartExperiencesApp",
    "MicrosoftWindows.Client.WebExperience",
    "Microsoft.WidgetsPlatformRuntime",
];
const STORE_FEATURE_ID: &str = "DisableStoreSearchSuggestions";
const SANDBOX_FEATURE_NAME: &str = "Containers-DisposableClientVM";
const WSL_LINUX_FEATURE_NAME: &str = "Microsoft-Windows-Subsystem-Linux";
const WSL_VIRTUAL_MACHINE_FEATURE_NAME: &str = "VirtualMachinePlatform";

/// Inspects a registry-backed Win11Debloat `FeatureId` against its frozen `.reg`
/// actions. This API intentionally excludes the four special features, which
/// must be queried through `detect_win11_debloat_special_feature_states`.
pub fn is_win11_debloat_registry_feature_applied(
    feature_id: &str,
    resources: &Win11DebloatResources,
) -> Result<bool, AppError> {
    let Some(feature) = resources
        .catalog
        .features
        .iter()
        .find(|feature| feature.id.eq_ignore_ascii_case(feature_id))
    else {
        return Ok(false);
    };
    let Some(registry_key) = feature.registry_key.as_deref() else {
        return Ok(false);
    };
    let Some((_, operations)) = resources
        .registry_files
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(registry_key))
    else {
        return Ok(false);
    };
    if operations.is_empty() {
        return Ok(false);
    }

    let capture_plan =
        app_core::win11_debloat_regfile::build_win11_debloat_capture_plan(operations);
    let snapshots = crate::capture_win11_debloat_registry_snapshots(&capture_plan)?;
    Ok(evaluate_registry_state(operations, &snapshots))
}

/// Reads the frozen Win11Debloat special `FeatureId`s without applying changes.
/// Each feature returns an independent state so callers can keep the saved
/// selection for any probe that is unavailable or fails.
pub fn detect_win11_debloat_special_feature_states(
    context: Win11DebloatSystemStateContext,
) -> BTreeMap<String, FeatureState> {
    #[cfg(windows)]
    {
        detect_win11_debloat_special_feature_states_windows(context)
    }
    #[cfg(not(windows))]
    {
        let _ = context;
        app_core::win11_debloat_state::WIN11_DEBLOAT_SPECIAL_FEATURE_IDS
            .into_iter()
            .map(|feature_id| {
                (
                    feature_id.to_owned(),
                    FeatureState::Unknown(
                        "Win11Debloat 特殊功能状态检测仅支持 Windows。".to_owned(),
                    ),
                )
            })
            .collect()
    }
}

#[cfg(windows)]
fn detect_win11_debloat_special_feature_states_windows(
    context: Win11DebloatSystemStateContext,
) -> BTreeMap<String, FeatureState> {
    let widgets = FeatureState::from_applied_result(
        query_widget_state().map_err(|error| format!("读取 Widgets 包状态失败：{error}")),
    );
    let store_suggestions = FeatureState::from_applied_result(
        query_store_suggestions_state(context)
            .map_err(|error| format!("读取 Store 搜索建议状态失败：{error}")),
    );
    let optional_features = query_optional_feature_states();
    let sandbox = optional_features
        .get(SANDBOX_FEATURE_NAME)
        .cloned()
        .unwrap_or_else(|| {
            FeatureState::Unknown("未返回 Windows Sandbox 可选功能状态。".to_owned())
        });
    let wsl = win11_debloat_all_features_enabled(&[
        optional_features
            .get(WSL_LINUX_FEATURE_NAME)
            .cloned()
            .unwrap_or_else(|| FeatureState::Unknown("未返回 WSL 可选功能状态。".to_owned())),
        optional_features
            .get(WSL_VIRTUAL_MACHINE_FEATURE_NAME)
            .cloned()
            .unwrap_or_else(|| {
                FeatureState::Unknown("未返回 VirtualMachinePlatform 可选功能状态。".to_owned())
            }),
    ]);

    BTreeMap::from([
        ("DisableWidgets".to_owned(), widgets),
        (STORE_FEATURE_ID.to_owned(), store_suggestions),
        ("EnableWindowsSandbox".to_owned(), sandbox),
        ("EnableWindowsSubsystemForLinux".to_owned(), wsl),
    ])
}

#[cfg(windows)]
fn query_widget_state() -> Result<bool, String> {
    use windows::Management::Deployment::{PackageManager, PackageTypes};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    if !crate::win11_debloat_start_menu::is_elevated() {
        return Err("查询所有用户 Widgets 包状态需要管理员权限。".to_owned());
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
        .map_err(|error| format!("初始化 Windows Runtime 失败：{error}"))?;
    let _runtime = crate::appx_deployment::WinRtGuard;
    let manager =
        PackageManager::new().map_err(|error| format!("创建 AppX 管理器失败：{error}"))?;
    let packages = manager
        .FindPackagesWithPackageTypes(PackageTypes::Main | PackageTypes::Framework)
        .map_err(|error| format!("查询全用户 Main/Framework AppX 包失败：{error}"))?;
    let iterator = packages
        .First()
        .map_err(|error| format!("创建全用户 AppX 包枚举器失败：{error}"))?;
    const MAX_ALL_USER_WIDGET_PACKAGES: usize = 100_000;
    let mut scanned = 0;
    let mut found_any = false;
    while iterator
        .HasCurrent()
        .map_err(|error| format!("读取全用户 AppX 包枚举状态失败：{error}"))?
    {
        if scanned >= MAX_ALL_USER_WIDGET_PACKAGES {
            return Err(format!(
                "全用户 AppX 包枚举超过 {MAX_ALL_USER_WIDGET_PACKAGES} 项安全上限。"
            ));
        }
        scanned += 1;
        let package = iterator
            .Current()
            .map_err(|error| format!("读取全用户 AppX 包条目失败：{error}"))?;
        let identity = package
            .Id()
            .map_err(|error| format!("读取全用户 AppX 包身份失败：{error}"))?;
        let name = identity
            .Name()
            .map_err(|error| format!("读取全用户 AppX 包名失败：{error}"))?;
        found_any |= is_target_widget_package_name(name.to_string().as_str());
        iterator
            .MoveNext()
            .map_err(|error| format!("枚举全用户 AppX 包失败：{error}"))?;
    }
    Ok(!found_any)
}

#[cfg(windows)]
fn query_store_suggestions_state(context: Win11DebloatSystemStateContext) -> Result<bool, String> {
    let paths = match context {
        Win11DebloatSystemStateContext::CurrentUser => vec![current_user_store_database_path()?],
        Win11DebloatSystemStateContext::Sysprep => sysprep_store_database_paths_native()?,
    };
    if paths.is_empty() {
        return Ok(false);
    }
    let mut all_disabled = true;
    for path in paths {
        all_disabled &= store_database_is_disabled(&path)?;
    }
    Ok(all_disabled)
}

#[cfg(windows)]
fn current_user_store_database_path() -> Result<std::path::PathBuf, String> {
    const STORE_DB_RELATIVE_PATH: &str =
        r"Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db";
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.to_string_lossy().trim().is_empty())
        .ok_or_else(|| "未设置 LOCALAPPDATA。".to_owned())?;
    let root = std::path::PathBuf::from(local_app_data);
    if !root.is_absolute() {
        return Err("LOCALAPPDATA 不是绝对路径。".to_owned());
    }
    Ok(root.join(STORE_DB_RELATIVE_PATH))
}

#[cfg(windows)]
fn sysprep_store_database_paths_native() -> Result<Vec<std::path::PathBuf>, String> {
    let mut roots = Vec::new();
    if let Some(system_drive) = system_drive_root()? {
        roots.push(system_drive.join("Users"));
    }
    if let Some(user_profile) = environment_path("USERPROFILE")? {
        if let Some(parent) = user_profile.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    sysprep_store_database_paths_from_roots(&roots)
}

#[cfg(windows)]
fn sysprep_store_database_paths_from_roots(
    roots: &[std::path::PathBuf],
) -> Result<Vec<std::path::PathBuf>, String> {
    use std::path::PathBuf;

    const STORE_DB_RELATIVE_PATH: &str =
        r"Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db";
    const DEFAULT_STORE_DB_RELATIVE_PATH: &str =
        r"AppData\Local\Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db";

    let mut unique_roots = Vec::with_capacity(roots.len());
    for root in roots {
        if !unique_roots
            .iter()
            .any(|known: &PathBuf| path_eq_case_insensitive(known, &root))
        {
            unique_roots.push(root.clone());
        }
    }
    if unique_roots.is_empty() {
        return Err("无法从 SystemDrive 或 USERPROFILE 确定用户配置文件根目录。".to_owned());
    }

    let mut profile_root = None;
    for root in &unique_roots {
        if let Some(existing) = resolve_existing_directory(root)? {
            profile_root = Some(existing);
            break;
        }
    }
    let profile_root = profile_root.ok_or_else(|| "找不到用户配置文件根目录。".to_owned())?;

    let mut paths = Vec::new();
    let entries = std::fs::read_dir(&profile_root)
        .map_err(|error| format!("枚举配置文件根目录失败：{error}"))?;
    let mut inspected = 0usize;
    for entry in entries {
        let entry = entry.map_err(|error| format!("读取配置文件目录项失败：{error}"))?;
        inspected = inspected.saturating_add(1);
        if inspected > 4096 {
            return Err("配置文件根目录项超过 4096 个的安全上限。".to_owned());
        }
        let link_metadata = std::fs::symlink_metadata(entry.path())
            .map_err(|error| format!("读取配置文件目录项属性失败：{error}"))?;
        if is_hidden_metadata(&link_metadata) {
            continue;
        }
        let metadata = entry
            .metadata()
            .map_err(|error| format!("读取配置文件目录项属性失败：{error}"))?;
        if !metadata.is_dir() {
            continue;
        }
        if is_reparse_metadata(&link_metadata) {
            return Err("配置文件目录是重解析点，状态无法安全确认。".to_owned());
        }
        let packages_path = entry.path().join(r"AppData\Local\Packages");
        if let Some(packages_directory) = resolve_existing_directory(&packages_path)? {
            paths.push(packages_directory.join(STORE_DB_RELATIVE_PATH));
        }
    }

    let mut default_profile = None;
    for root in &unique_roots {
        if let Some(existing) = resolve_existing_directory(&root.join("Default"))? {
            default_profile = Some(existing);
            break;
        }
    }
    if let Some(default_profile) = default_profile {
        paths.push(default_profile.join(DEFAULT_STORE_DB_RELATIVE_PATH));
    }

    let mut unique_paths: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for path in paths {
        if !unique_paths
            .iter()
            .any(|known| path_eq_case_insensitive(known, &path))
        {
            unique_paths.push(path);
        }
    }
    Ok(unique_paths)
}

#[cfg(windows)]
fn system_drive_root() -> Result<Option<std::path::PathBuf>, String> {
    let Some(value) = std::env::var_os("SystemDrive") else {
        return Ok(None);
    };
    if value.to_string_lossy().trim().is_empty() {
        return Ok(None);
    }
    let mut value = value.to_string_lossy().into_owned();
    if value.len() == 2 && value.as_bytes()[1] == b':' {
        value.push('\\');
    }
    let path = std::path::PathBuf::from(value);
    if !path.is_absolute() {
        return Err("SystemDrive 不是绝对卷路径。".to_owned());
    }
    Ok(Some(path))
}

#[cfg(windows)]
fn environment_path(name: &str) -> Result<Option<std::path::PathBuf>, String> {
    let Some(value) = std::env::var_os(name) else {
        return Ok(None);
    };
    if value.to_string_lossy().trim().is_empty() {
        return Ok(None);
    }
    let path = std::path::PathBuf::from(value);
    if !path.is_absolute() {
        return Err(format!("{name} 不是绝对路径。"));
    }
    Ok(Some(path))
}

#[cfg(windows)]
fn resolve_existing_directory(
    path: &std::path::Path,
) -> Result<Option<std::path::PathBuf>, String> {
    match metadata_without_reparse_ancestors(path)? {
        Some(metadata) if metadata.is_dir() => Ok(Some(path.to_path_buf())),
        Some(_) => Err("配置文件路径不是目录。".to_owned()),
        None => Ok(None),
    }
}

#[cfg(windows)]
fn metadata_without_reparse_ancestors(
    path: &std::path::Path,
) -> Result<Option<std::fs::Metadata>, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err("文件系统路径不是安全的绝对路径。".to_owned());
    }
    let ancestors = path
        .ancestors()
        .take_while(|ancestor| ancestor.has_root())
        .collect::<Vec<_>>();
    if ancestors.is_empty() {
        return Err("文件系统路径缺少根目录。".to_owned());
    }

    let mut final_metadata = None;
    for ancestor in ancestors.into_iter().rev() {
        let metadata = match std::fs::symlink_metadata(ancestor) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("检查文件系统路径属性失败：{error}")),
        };
        if is_reparse_metadata(&metadata) || metadata.file_type().is_symlink() {
            return Err("文件系统路径包含重解析点，状态无法安全确认。".to_owned());
        }
        if ancestor != path && !metadata.is_dir() {
            return Err("文件系统路径的上级组件不是目录。".to_owned());
        }
        final_metadata = Some(metadata);
    }
    Ok(final_metadata)
}

#[cfg(windows)]
fn is_hidden_metadata(metadata: &std::fs::Metadata) -> bool {
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(windows)]
fn is_reparse_metadata(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(windows)]
fn path_eq_case_insensitive(left: &std::path::Path, right: &std::path::Path) -> bool {
    left.as_os_str()
        .to_string_lossy()
        .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy())
}

#[cfg(windows)]
fn store_database_is_disabled(path: &std::path::Path) -> Result<bool, String> {
    let Some(metadata) = metadata_without_reparse_ancestors(path)? else {
        return Ok(false);
    };
    if !metadata.is_file() {
        return Err("Store 数据库目标不是普通文件。".to_owned());
    }
    let sddl = crate::win11_debloat_store_suggestions::read_file_dacl_sddl(path)
        .map_err(|error| error.to_string())?;
    parse_store_dacl_sddl_disabled(&sddl)
}

#[cfg(windows)]
fn parse_store_dacl_sddl_disabled(sddl: &str) -> Result<bool, String> {
    const MAX_SDDL_BYTES: usize = 1024 * 1024;
    const MAX_ACE_COUNT: usize = 4096;
    if sddl.len() > MAX_SDDL_BYTES {
        return Err("Store 数据库 DACL 超过 1 MiB 安全上限。".to_owned());
    }
    let dacl = sddl
        .strip_prefix("D:")
        .ok_or_else(|| "Store 数据库安全描述符未返回 DACL。".to_owned())?;
    if dacl == "NO_ACCESS_CONTROL" {
        return Ok(false);
    }
    let Some(first_ace) = dacl.find('(') else {
        if valid_dacl_control_flags(dacl) {
            return Ok(false);
        }
        return Err("Store 数据库 DACL 控制标记无法解析。".to_owned());
    };
    if !valid_dacl_control_flags(&dacl[..first_ace]) {
        return Err("Store 数据库 DACL 控制标记无法解析。".to_owned());
    }

    let mut remainder = &dacl[first_ace..];
    let mut ace_count = 0usize;
    let mut disabled = false;
    while !remainder.is_empty() {
        let (ace, rest) = take_sddl_ace(remainder)?;
        remainder = rest;
        ace_count = ace_count.saturating_add(1);
        if ace_count > MAX_ACE_COUNT {
            return Err("Store 数据库 DACL ACE 数量超过 4096 项安全上限。".to_owned());
        }
        let fields = ace.split(';').collect::<Vec<_>>();
        if fields.len() < 6 {
            return Err("Store 数据库 DACL ACE 字段不完整。".to_owned());
        }
        match fields[0] {
            "D" => {
                if fields.len() != 6 {
                    return Err("Store 数据库标准拒绝 ACE 包含不支持的附加字段。".to_owned());
                }
                if is_everyone_sid(fields[5]) {
                    if !fields[3].is_empty() || !fields[4].is_empty() {
                        return Err(
                            "Store 数据库 Everyone 拒绝 ACE 使用对象 GUID，状态未知。".to_owned()
                        );
                    }
                    let access_mask = parse_sddl_file_access_mask(fields[2])?;
                    disabled |= access_mask & FILESYSTEM_FULL_CONTROL_MASK != 0;
                }
            }
            "OD" | "XD" if is_everyone_sid(fields[5]) => {
                return Err("Store 数据库包含不支持的 Everyone 对象/条件拒绝 ACE。".to_owned());
            }
            "OD" | "XD" | "A" | "OA" | "XA" | "ZA" => {}
            _ => return Err("Store 数据库 DACL 包含未知 ACE 类型。".to_owned()),
        }
    }
    Ok(disabled)
}

#[cfg(windows)]
const FILESYSTEM_FULL_CONTROL_MASK: u32 = 0x001f_01ff;

#[cfg(windows)]
fn valid_dacl_control_flags(mut flags: &str) -> bool {
    while !flags.is_empty() {
        if let Some(rest) = flags.strip_prefix("AI") {
            flags = rest;
        } else if let Some(rest) = flags.strip_prefix("AR") {
            flags = rest;
        } else if let Some(rest) = flags.strip_prefix('P') {
            flags = rest;
        } else {
            return false;
        }
    }
    true
}

#[cfg(windows)]
fn take_sddl_ace(input: &str) -> Result<(&str, &str), String> {
    let Some(input) = input.strip_prefix('(') else {
        return Err("Store 数据库 DACL ACE 边界无法解析。".to_owned());
    };
    let mut depth = 1usize;
    for (index, character) in input.char_indices() {
        match character {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok((&input[..index], &input[index + 1..]));
                }
            }
            _ => {}
        }
    }
    Err("Store 数据库 DACL ACE 未闭合。".to_owned())
}

#[cfg(windows)]
fn is_everyone_sid(sid: &str) -> bool {
    sid == "WD" || sid.eq_ignore_ascii_case("S-1-1-0")
}

#[cfg(windows)]
fn parse_sddl_file_access_mask(rights: &str) -> Result<u32, String> {
    if let Some(hex) = rights
        .strip_prefix("0x")
        .or_else(|| rights.strip_prefix("0X"))
    {
        return u32::from_str_radix(hex, 16)
            .map_err(|_| "Store 数据库 DACL 权限掩码无法解析。".to_owned());
    }
    if rights.is_empty() || rights.len() % 2 != 0 || !rights.is_ascii() {
        return Err("Store 数据库 DACL 权限字段无法解析。".to_owned());
    }
    let rights = rights.to_ascii_uppercase();
    let mut mask = 0u32;
    for token in rights.as_bytes().chunks_exact(2) {
        let value = match token {
            b"GA" => 0x1000_0000,
            b"GR" => 0x8000_0000,
            b"GW" => 0x4000_0000,
            b"GX" => 0x2000_0000,
            b"RC" => 0x0002_0000,
            b"SD" => 0x0001_0000,
            b"WD" => 0x0004_0000,
            b"WO" => 0x0008_0000,
            b"FA" => 0x001f_01ff,
            b"FR" => 0x0012_0089,
            b"FW" => 0x0012_0116,
            b"FX" => 0x0012_00a0,
            _ => return Err("Store 数据库 DACL 包含未支持的权限标记。".to_owned()),
        };
        mask |= value;
    }
    Ok(mask)
}

#[cfg(windows)]
fn query_optional_feature_states() -> BTreeMap<String, FeatureState> {
    crate::win11_debloat_dism::query_optional_feature_states()
}

#[cfg(any(windows, test))]
fn is_target_widget_package_name(package_name: &str) -> bool {
    WIDGET_PACKAGE_IDS
        .iter()
        .any(|expected| package_name.eq_ignore_ascii_case(expected))
}

#[cfg(test)]
mod tests {
    use super::{
        is_target_widget_package_name, parse_store_dacl_sddl_disabled, store_database_is_disabled,
        sysprep_store_database_paths_from_roots, WIDGET_PACKAGE_IDS,
    };

    #[test]
    fn widget_package_matching_uses_the_frozen_names_case_insensitively() {
        assert!(!is_target_widget_package_name("Contoso.Example"));
        assert!(is_target_widget_package_name(
            "microsoftwindows.client.webexperience"
        ));
        assert!(WIDGET_PACKAGE_IDS
            .iter()
            .all(|name| is_target_widget_package_name(name)));
        assert_eq!(WIDGET_PACKAGE_IDS.len(), 3);
    }

    #[test]
    fn store_sddl_detects_only_matching_everyone_deny_masks() {
        assert_eq!(
            parse_store_dacl_sddl_disabled("D:AI(D;;FA;;;WD)(A;OICI;FA;;;SY)"),
            Ok(true)
        );
        assert_eq!(
            parse_store_dacl_sddl_disabled("D:(D;;0x00020000;;;S-1-1-0)"),
            Ok(true)
        );
        assert_eq!(
            parse_store_dacl_sddl_disabled("D:(D;;0X00020000;;;S-1-1-0)"),
            Ok(true)
        );
        assert_eq!(parse_store_dacl_sddl_disabled("D:(D;;FR;;;WD)"), Ok(true));
        assert_eq!(
            parse_store_dacl_sddl_disabled("D:(D;;FA;;;BA)(A;;FA;;;WD)"),
            Ok(false)
        );
        assert_eq!(parse_store_dacl_sddl_disabled("D:(D;;GA;;;WD)"), Ok(false));
        assert_eq!(parse_store_dacl_sddl_disabled("D:"), Ok(false));
        assert_eq!(
            parse_store_dacl_sddl_disabled("D:NO_ACCESS_CONTROL"),
            Ok(false)
        );
    }

    #[test]
    fn unsupported_everyone_deny_shapes_fail_closed() {
        assert!(parse_store_dacl_sddl_disabled("D:(OD;;FA;{guid};;WD)").is_err());
        assert!(parse_store_dacl_sddl_disabled("D:(XD;;FA;;;WD;(member_of {sid}))").is_err());
        assert!(parse_store_dacl_sddl_disabled("D:(D;;KA;;;WD)").is_err());
        assert!(parse_store_dacl_sddl_disabled("D:(D;;FA;;;WD").is_err());
        assert!(parse_store_dacl_sddl_disabled("S:(D;;FA;;;WD)").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn sysprep_store_paths_use_first_existing_root_and_include_default_profile() {
        use std::{fs, path::PathBuf, time::SystemTime};

        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        let fixture = std::env::temp_dir().join(format!(
            "antidefender-sysprep-store-paths-{}-{nonce}",
            std::process::id()
        ));
        let first_root = fixture.join("first").join("Users");
        let second_root = fixture.join("second").join("Users");
        let user_packages = first_root.join("UserA").join(r"AppData\Local\Packages");
        let second_user_packages = second_root.join("UserB").join(r"AppData\Local\Packages");
        let default_profile = first_root.join("Default");
        fs::create_dir_all(&user_packages).expect("create first user packages directory");
        fs::create_dir_all(&second_user_packages).expect("create second user packages directory");
        fs::create_dir_all(&default_profile).expect("create default profile directory");

        let first_paths = sysprep_store_database_paths_from_roots(&[
            first_root.clone(),
            first_root.clone(),
            second_root.clone(),
        ])
        .expect("enumerate first existing profile root");
        let expected_user_path =
            user_packages.join(r"Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db");
        let expected_default_path = default_profile.join(
            r"AppData\Local\Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db",
        );
        assert_eq!(first_paths, vec![expected_user_path, expected_default_path]);
        assert_eq!(store_database_is_disabled(&first_paths[0]), Ok(false));

        let missing_root = fixture.join("missing").join("Users");
        let fallback_paths = sysprep_store_database_paths_from_roots(&[
            PathBuf::from(missing_root),
            second_root.clone(),
        ])
        .expect("fall back to next existing profile root");
        assert_eq!(
            fallback_paths,
            vec![second_user_packages
                .join(r"Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db")]
        );

        fs::remove_dir_all(&fixture).expect("remove isolated profile fixture");
    }
}

#[cfg(test)]
mod registry_state_tests {
    use super::is_win11_debloat_registry_feature_applied;
    use crate::Win11DebloatResources;
    use app_core::win11_debloat::{
        Win11DebloatAppCatalog, Win11DebloatCatalog, Win11DebloatCategory,
        Win11DebloatDefaultSettings, Win11DebloatFeature,
    };
    use std::collections::BTreeMap;

    fn resources() -> Win11DebloatResources {
        let catalog = Win11DebloatCatalog {
            version: "1".to_owned(),
            categories: vec![Win11DebloatCategory {
                id: "General".to_owned(),
                name: "General".to_owned(),
                icon: String::new(),
            }],
            ui_groups: Vec::new(),
            features: vec![
                Win11DebloatFeature {
                    id: "EnableDarkMode".to_owned(),
                    label: "Dark mode".to_owned(),
                    tooltip: String::new(),
                    category: "General".to_owned(),
                    registry_key: Some("Enable_Dark_Mode.reg".to_owned()),
                    apply_text: "Applying".to_owned(),
                    undo_label: None,
                    apply_undo_text: None,
                    registry_undo_key: None,
                    requires_reboot: false,
                    min_version: None,
                    max_version: None,
                    disable_when_applied: false,
                    priority: None,
                },
                Win11DebloatFeature {
                    id: "CreateRestorePoint".to_owned(),
                    label: "Restore point".to_owned(),
                    tooltip: String::new(),
                    category: "General".to_owned(),
                    registry_key: None,
                    apply_text: "Creating".to_owned(),
                    undo_label: None,
                    apply_undo_text: None,
                    registry_undo_key: None,
                    requires_reboot: false,
                    min_version: None,
                    max_version: None,
                    disable_when_applied: false,
                    priority: None,
                },
            ],
        };
        Win11DebloatResources {
            catalog,
            apps: Win11DebloatAppCatalog {
                version: "1".to_owned(),
                apps: Vec::new(),
                presets: Vec::new(),
            },
            defaults: Win11DebloatDefaultSettings {
                version: "1".to_owned(),
                settings: BTreeMap::new(),
            },
            registry_files: BTreeMap::new(),
        }
    }

    #[test]
    fn unknown_and_non_registry_features_do_not_access_the_registry() {
        let resources = resources();
        assert!(!is_win11_debloat_registry_feature_applied("Unknown", &resources).unwrap());
        assert!(
            !is_win11_debloat_registry_feature_applied("CreateRestorePoint", &resources).unwrap()
        );
        assert!(!is_win11_debloat_registry_feature_applied("EnableDarkMode", &resources).unwrap());
    }
}
