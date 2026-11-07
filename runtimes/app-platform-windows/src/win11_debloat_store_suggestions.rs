use app_core::error::AppError;
use std::path::{Path, PathBuf};

pub const WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION: &str =
    "APPLY-WIN11-DEBLOAT-STORE-SUGGESTIONS";
pub const WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION: &str =
    "RESTORE-WIN11-DEBLOAT-STORE-SUGGESTIONS";
const STATE_FILENAME: &str = "store-search-suggestions-state.json";
const MAX_STATE_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug)]
struct StoreSuggestionsState {
    version: u32,
    phase: StoreSuggestionsPhase,
    computer_name: String,
    target: String,
    original_file_existed: bool,
    original_dacl_sddl: String,
    applied_dacl_sddl: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreSuggestionsPhase {
    Prepared,
    Applied,
}

pub fn apply_win11_debloat_store_suggestions(
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<PathBuf, AppError> {
    require_confirmation(
        confirmed,
        confirmation_phrase,
        WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
        "应用",
    )?;
    let local_app_data = local_app_data()?;
    let target = store_database_path(&local_app_data);
    let state_path = state_path(&local_app_data);
    validate_no_reparse_ancestors(&local_app_data, &target)?;
    validate_state_parent(&local_app_data, &state_path, true)?;
    if state_path.exists() {
        return Err(AppError::new(
            "检测到已有 Store 搜索建议状态备份；请先还原后再应用。",
        ));
    }

    let computer_name = current_computer_name()?;
    let original_file_existed = target.exists();
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| AppError::new(format!("创建 Store 数据库目录失败：{error}")))?;
    }
    validate_no_reparse_ancestors(&local_app_data, &target)?;
    if target.exists() && !target.is_file() {
        return Err(AppError::new(
            "Store 数据库目标不是普通文件，拒绝修改 ACL。",
        ));
    }
    if !original_file_existed {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|error| AppError::new(format!("创建 Store 数据库占位文件失败：{error}")))?;
    }

    let original_dacl_sddl = match read_file_dacl_sddl(&target) {
        Ok(value) => value,
        Err(error) => {
            let cleanup = rollback_created_store_file(&target, original_file_existed);
            return Err(merge_cleanup_error(error, cleanup, "Store 占位文件"));
        }
    };
    let mut state = StoreSuggestionsState {
        version: 1,
        phase: StoreSuggestionsPhase::Prepared,
        computer_name,
        target: target.to_string_lossy().into_owned(),
        original_file_existed,
        original_dacl_sddl: original_dacl_sddl.clone(),
        applied_dacl_sddl: original_dacl_sddl.clone(),
    };
    if let Err(error) = persist_state(&state_path, &state) {
        let cleanup = rollback_created_store_file(&target, original_file_existed);
        return Err(merge_cleanup_error(error, cleanup, "Store 状态备份"));
    }
    if let Err(error) = add_everyone_deny_full_control(&target) {
        let rollback = restore_original_dacl_and_file(
            &target,
            &state.original_dacl_sddl,
            original_file_existed,
        );
        if rollback.is_ok() {
            let _ = std::fs::remove_file(&state_path);
        }
        return Err(merge_cleanup_error(error, rollback, "Store ACL"));
    }
    state.phase = StoreSuggestionsPhase::Applied;
    state.applied_dacl_sddl = match read_file_dacl_sddl(&target) {
        Ok(value) => value,
        Err(error) => {
            let rollback = restore_original_dacl_and_file(
                &target,
                &state.original_dacl_sddl,
                original_file_existed,
            );
            if rollback.is_ok() {
                let _ = std::fs::remove_file(&state_path);
            }
            return Err(merge_cleanup_error(error, rollback, "Store ACL"));
        }
    };
    if let Err(error) = persist_state(&state_path, &state) {
        let rollback = restore_original_dacl_and_file(
            &target,
            &state.original_dacl_sddl,
            original_file_existed,
        );
        if rollback.is_ok() {
            let _ = std::fs::remove_file(&state_path);
        }
        return Err(merge_cleanup_error(error, rollback, "Store ACL"));
    }
    Ok(state_path)
}

pub fn restore_win11_debloat_store_suggestions(
    confirmed: bool,
    confirmation_phrase: &str,
) -> Result<(), AppError> {
    require_confirmation(
        confirmed,
        confirmation_phrase,
        WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
        "还原",
    )?;
    let local_app_data = local_app_data()?;
    let target = store_database_path(&local_app_data);
    let state_path = state_path(&local_app_data);
    validate_state_parent(&local_app_data, &state_path, false)?;
    validate_no_reparse_ancestors(&local_app_data, &target)?;
    let state = read_state(&state_path)?;
    validate_state(&state, &target)?;
    if state.phase == StoreSuggestionsPhase::Prepared {
        if !target.exists() && state.original_file_existed {
            return Err(AppError::new(format!(
                "Store 数据库在 ACL 应用期间消失；原始 ACL 备份仍保存在 {}，未清理状态文件。",
                state_path.display()
            )));
        }
        if target.exists() && read_file_dacl_sddl(&target)? != state.original_dacl_sddl {
            return Err(AppError::new(format!(
                "检测到应用 Store ACL 时进程可能中断；原始 ACL 备份仍保存在 {}。当前 ACL 与备份不一致，拒绝覆盖，请先检查该文件 ACL。",
                state_path.display()
            )));
        }
        if !state.original_file_existed {
            remove_empty_placeholder(&target)?;
        }
        std::fs::remove_file(&state_path)
            .map_err(|error| AppError::new(format!("删除未完成的 Store 状态备份失败：{error}")))?;
        return Ok(());
    }
    if !target.exists() && !state.original_file_existed {
        std::fs::remove_file(&state_path)
            .map_err(|error| AppError::new(format!("删除已完成的状态备份失败：{error}")))?;
        return Ok(());
    }
    if !target.is_file() {
        return Err(AppError::new(
            "Store 数据库已不存在；未删除状态备份，也未尝试重建数据库。",
        ));
    }
    let current_dacl_sddl = read_file_dacl_sddl(&target)?;
    if current_dacl_sddl != state.applied_dacl_sddl {
        return Err(AppError::new(
            "Store 数据库 ACL 在应用后已被外部修改；为避免覆盖其他程序的权限更改，拒绝还原。",
        ));
    }
    if !state.original_file_existed
        && std::fs::metadata(&target)
            .map_err(|error| AppError::new(format!("读取 Store 数据库失败：{error}")))?
            .len()
            != 0
    {
        return Err(AppError::new(
            "原数据库不存在，但占位文件现已包含数据；为避免删除新增数据，拒绝删除该文件。请先备份或移走文件后重试。",
        ));
    }
    set_file_dacl_sddl(&target, &state.original_dacl_sddl)?;
    let mut restored_state = state;
    restored_state.applied_dacl_sddl = restored_state.original_dacl_sddl.clone();
    persist_state(&state_path, &restored_state)?;
    if !restored_state.original_file_existed {
        std::fs::remove_file(&target)
            .map_err(|error| AppError::new(format!("删除 Rust 创建的空占位文件失败：{error}")))?;
        if let Some(parent) = target.parent() {
            let _ = std::fs::remove_dir(parent);
        }
    }
    std::fs::remove_file(&state_path)
        .map_err(|error| AppError::new(format!("删除已完成的状态备份失败：{error}")))?;
    Ok(())
}

fn merge_cleanup_error(error: AppError, cleanup: Result<(), AppError>, label: &str) -> AppError {
    match cleanup {
        Ok(()) => error,
        Err(cleanup_error) => {
            AppError::new(format!("{error}；{label}回滚/清理也失败：{cleanup_error}"))
        }
    }
}

pub fn inspect_win11_debloat_store_suggestions_state() -> Result<Option<PathBuf>, AppError> {
    let local_app_data = local_app_data()?;
    let state_path = state_path(&local_app_data);
    validate_state_parent(&local_app_data, &state_path, false)?;
    if !state_path.exists() {
        return Ok(None);
    }
    let state = read_state(&state_path)?;
    validate_state(&state, &store_database_path(&local_app_data))?;
    Ok(Some(state_path))
}

fn require_confirmation(
    confirmed: bool,
    actual: &str,
    expected: &str,
    action: &str,
) -> Result<(), AppError> {
    if !confirmed || actual != expected {
        return Err(AppError::new(format!(
            "{action} Store 搜索建议设置需要勾选确认并输入完整确认短语。"
        )));
    }
    Ok(())
}

fn local_app_data() -> Result<PathBuf, AppError> {
    let value = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法定位当前用户 Store 数据库。"))?;
    let path = PathBuf::from(value);
    if !path.is_absolute() || path.as_os_str().is_empty() {
        return Err(AppError::new("LOCALAPPDATA 必须是当前用户的绝对路径。"));
    }
    Ok(path)
}

fn current_computer_name() -> Result<String, AppError> {
    let name = std::env::var("COMPUTERNAME")
        .map_err(|_| AppError::new("未设置 COMPUTERNAME，拒绝创建 Store ACL 状态备份。"))?;
    if name.trim().is_empty() {
        return Err(AppError::new(
            "COMPUTERNAME 为空，拒绝创建 Store ACL 状态备份。",
        ));
    }
    Ok(name)
}

fn store_database_path(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("Packages")
        .join("Microsoft.WindowsStore_8wekyb3d8bbwe")
        .join("LocalState")
        .join("store.db")
}

fn state_path(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("AntiDefender")
        .join("Win11Debloat")
        .join(STATE_FILENAME)
}

fn validate_no_reparse_ancestors(local_app_data: &Path, target: &Path) -> Result<(), AppError> {
    let normalized_local = std::path::absolute(local_app_data)
        .map_err(|error| AppError::new(format!("规范化 LOCALAPPDATA 失败：{error}")))?;
    let normalized_target = std::path::absolute(target)
        .map_err(|error| AppError::new(format!("规范化 Store 数据库路径失败：{error}")))?;
    if !normalized_target.starts_with(&normalized_local) {
        return Err(AppError::new(
            "Store 数据库路径不在当前用户 LOCALAPPDATA 内。",
        ));
    }
    validate_path_component(&normalized_local)?;
    let mut current = normalized_local.clone();
    for component in normalized_target
        .strip_prefix(&normalized_local)
        .map_err(|_| AppError::new("Store 数据库路径不在当前用户目录内。"))?
        .components()
    {
        current.push(component);
        validate_path_component(&current)?;
    }
    Ok(())
}

fn validate_path_component(path: &Path) -> Result<(), AppError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!(
                "检查 Store 操作路径失败 {}：{error}",
                path.display()
            )));
        }
    };
    let mut is_reparse = metadata.file_type().is_symlink();
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        is_reparse |= metadata.file_attributes() & 0x400 != 0;
    }
    if is_reparse {
        return Err(AppError::new(format!(
            "Store 操作路径包含重解析点，拒绝操作：{}",
            path.display()
        )));
    }
    Ok(())
}

fn validate_state_parent(
    local_app_data: &Path,
    state_path: &Path,
    create: bool,
) -> Result<(), AppError> {
    let state_parent = state_path
        .parent()
        .ok_or_else(|| AppError::new("Store 状态备份目录无效。"))?;
    validate_no_reparse_ancestors(local_app_data, state_path)?;
    if create {
        std::fs::create_dir_all(state_parent)
            .map_err(|error| AppError::new(format!("创建 Store 状态备份目录失败：{error}")))?;
        validate_no_reparse_ancestors(local_app_data, state_path)?;
    }
    Ok(())
}

fn read_state(path: &Path) -> Result<StoreSuggestionsState, AppError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取 Store 状态备份失败：{error}")))?;
    if !metadata.is_file() || metadata.len() > MAX_STATE_BYTES {
        return Err(AppError::new("Store 状态备份必须是 1 MiB 内的普通文件。"));
    }
    let content = std::fs::read(path)
        .map_err(|error| AppError::new(format!("读取 Store 状态备份失败：{error}")))?;
    let value: serde_json::Value = serde_json::from_slice(&content)
        .map_err(|error| AppError::new(format!("Store 状态备份格式无效：{error}")))?;
    Ok(StoreSuggestionsState {
        version: value["Version"]
            .as_u64()
            .and_then(|version| u32::try_from(version).ok())
            .ok_or_else(|| AppError::new("Store 状态备份缺少有效版本号。"))?,
        computer_name: value["ComputerName"]
            .as_str()
            .ok_or_else(|| AppError::new("Store 状态备份缺少计算机名。"))?
            .to_owned(),
        target: value["Target"]
            .as_str()
            .ok_or_else(|| AppError::new("Store 状态备份缺少目标路径。"))?
            .to_owned(),
        original_file_existed: value["OriginalFileExisted"]
            .as_bool()
            .ok_or_else(|| AppError::new("Store 状态备份缺少原文件状态。"))?,
        phase: match value["Phase"].as_str() {
            Some("Prepared") => StoreSuggestionsPhase::Prepared,
            Some("Applied") => StoreSuggestionsPhase::Applied,
            _ => return Err(AppError::new("Store 状态备份缺少有效阶段。")),
        },
        original_dacl_sddl: value["OriginalDaclSddl"]
            .as_str()
            .ok_or_else(|| AppError::new("Store 状态备份缺少原始 ACL。"))?
            .to_owned(),
        applied_dacl_sddl: value["AppliedDaclSddl"]
            .as_str()
            .ok_or_else(|| AppError::new("Store 状态备份缺少应用后的 ACL。"))?
            .to_owned(),
    })
}

fn validate_state(state: &StoreSuggestionsState, expected_target: &Path) -> Result<(), AppError> {
    let expected_target = std::path::absolute(expected_target)
        .map_err(|error| AppError::new(format!("规范化 Store 数据库路径失败：{error}")))?;
    let stored_target = std::path::absolute(&state.target)
        .map_err(|error| AppError::new(format!("规范化状态备份目标失败：{error}")))?;
    if state.version != 1
        || !stored_target
            .to_string_lossy()
            .eq_ignore_ascii_case(&expected_target.to_string_lossy())
        || state.original_dacl_sddl.len() > 64 * 1024
        || state.applied_dacl_sddl.len() > 64 * 1024
        || !state.original_dacl_sddl.starts_with("D:")
        || !state.applied_dacl_sddl.starts_with("D:")
    {
        return Err(AppError::new(
            "Store 状态备份版本、目标或 ACL 内容不受支持。",
        ));
    }
    let computer_name = current_computer_name()?;
    if !state.computer_name.eq_ignore_ascii_case(&computer_name) {
        return Err(AppError::new("Store 状态备份来自其他计算机，拒绝还原。"));
    }
    Ok(())
}

fn persist_state(path: &Path, state: &StoreSuggestionsState) -> Result<(), AppError> {
    let content = serde_json::to_vec_pretty(&serde_json::json!({
        "Version": state.version,
        "Phase": match state.phase {
            StoreSuggestionsPhase::Prepared => "Prepared",
            StoreSuggestionsPhase::Applied => "Applied",
        },
        "ComputerName": state.computer_name,
        "Target": state.target,
        "OriginalFileExisted": state.original_file_existed,
        "OriginalDaclSddl": state.original_dacl_sddl,
        "AppliedDaclSddl": state.applied_dacl_sddl,
    }))
    .map_err(|error| AppError::new(format!("序列化 Store 状态备份失败：{error}")))?;
    if content.len() as u64 > MAX_STATE_BYTES {
        return Err(AppError::new("Store 状态备份超过 1 MiB 限制。"));
    }
    let temporary_path = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary_path)
        .map_err(|error| AppError::new(format!("创建 Store 状态临时文件失败：{error}")))?;
    use std::io::Write;
    if let Err(error) = file.write_all(&content).and_then(|()| file.sync_all()) {
        let _ = std::fs::remove_file(&temporary_path);
        return Err(AppError::new(format!("写入 Store 状态备份失败：{error}")));
    }
    drop(file);
    std::fs::rename(&temporary_path, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary_path);
        AppError::new(format!("保存 Store 状态备份失败：{error}"))
    })
}

fn rollback_created_store_file(target: &Path, original_file_existed: bool) -> Result<(), AppError> {
    if !original_file_existed {
        match std::fs::metadata(target) {
            Ok(metadata) if metadata.len() == 0 => {
                std::fs::remove_file(target).map_err(|error| {
                    AppError::new(format!("删除 Rust 创建的空 Store 占位文件失败：{error}"))
                })?
            }
            Ok(_) => {
                return Err(AppError::new(
                    "Rust 创建的 Store 占位文件现已包含数据；拒绝删除新增数据。",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(AppError::new(format!("检查 Store 占位文件失败：{error}"))),
        }
    }
    Ok(())
}

fn restore_original_dacl_and_file(
    target: &Path,
    original_sddl: &str,
    original_file_existed: bool,
) -> Result<(), AppError> {
    if target.exists() {
        set_file_dacl_sddl(target, original_sddl)?;
    }
    rollback_created_store_file(target, original_file_existed)
}

fn remove_empty_placeholder(target: &Path) -> Result<(), AppError> {
    match std::fs::metadata(target) {
        Ok(metadata) if metadata.len() == 0 => std::fs::remove_file(target)
            .map_err(|error| AppError::new(format!("删除 Rust 创建的空占位文件失败：{error}"))),
        Ok(_) => Err(AppError::new(
            "原数据库不存在，但占位文件现已包含数据；拒绝删除新增数据。",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::new(format!("检查 Store 占位文件失败：{error}"))),
    }
}

#[cfg(windows)]
pub(crate) fn read_file_dacl_sddl(path: &Path) -> Result<String, AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HLOCAL,
            Security::Authorization::{
                ConvertSecurityDescriptorToStringSecurityDescriptorW, GetNamedSecurityInfoW,
                SE_FILE_OBJECT,
            },
            Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR},
            System::Memory::LocalFree,
        },
    };
    let path_wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut security_descriptor = PSECURITY_DESCRIPTOR::default();
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR::from_raw(path_wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            &mut security_descriptor,
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Store 数据库 ACL 失败：Win32 {}",
            status.0
        )));
    }
    let mut sddl = windows::core::PWSTR::null();
    let converted = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            security_descriptor,
            1,
            DACL_SECURITY_INFORMATION.0,
            &mut sddl,
            None,
        )
    };
    unsafe {
        let _ = LocalFree(HLOCAL(security_descriptor.0 as isize));
    }
    if !converted.as_bool() {
        return Err(AppError::new(format!(
            "格式化 Store 数据库 ACL 失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let result = unsafe { sddl.to_string() }
        .map_err(|error| AppError::new(format!("读取 Store 数据库 ACL 字符串失败：{error}")));
    unsafe {
        let _ = LocalFree(HLOCAL(sddl.0 as isize));
    }
    result
}

#[cfg(not(windows))]
fn read_file_dacl_sddl(_path: &Path) -> Result<String, AppError> {
    Err(AppError::new("Store 搜索建议 ACL 操作仅支持 Windows。"))
}

#[cfg(windows)]
fn add_everyone_deny_full_control(path: &Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::{HLOCAL, PSID},
            Security::Authorization::{
                BuildTrusteeWithSidW, GetNamedSecurityInfoW, SetEntriesInAclW,
                SetNamedSecurityInfoW, DENY_ACCESS, EXPLICIT_ACCESS_W, SE_FILE_OBJECT,
                TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP,
            },
            Security::{DACL_SECURITY_INFORMATION, NO_INHERITANCE},
            Storage::FileSystem::FILE_ALL_ACCESS,
            System::Memory::LocalFree,
        },
    };
    let path_wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut descriptor = windows::Win32::Security::PSECURITY_DESCRIPTOR::default();
    let mut dacl = std::ptr::null_mut();
    let status = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR::from_raw(path_wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取 Store 数据库 DACL 失败：Win32 {}",
            status.0
        )));
    }
    let mut everyone_sid = PSID::default();
    if !unsafe {
        windows::Win32::Security::Authorization::ConvertStringSidToSidW(
            windows::core::w!("S-1-1-0"),
            &mut everyone_sid,
        )
    }
    .as_bool()
    {
        unsafe {
            let _ = LocalFree(HLOCAL(descriptor.0 as isize));
        }
        return Err(AppError::new(format!(
            "解析 Everyone SID 失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let mut trustee = windows::Win32::Security::Authorization::TRUSTEE_W::default();
    unsafe { BuildTrusteeWithSidW(&mut trustee, everyone_sid) };
    trustee.TrusteeForm = TRUSTEE_IS_SID;
    trustee.TrusteeType = TRUSTEE_IS_WELL_KNOWN_GROUP;
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_ALL_ACCESS.0,
        grfAccessMode: DENY_ACCESS,
        grfInheritance: NO_INHERITANCE,
        Trustee: trustee,
    };
    let mut new_dacl = std::ptr::null_mut();
    let acl_status = unsafe { SetEntriesInAclW(Some(&[entry]), Some(dacl), &mut new_dacl) };
    if acl_status.0 != 0 {
        unsafe {
            let _ = LocalFree(HLOCAL(everyone_sid.0 as isize));
            let _ = LocalFree(HLOCAL(descriptor.0 as isize));
        }
        return Err(AppError::new(format!(
            "构建 Store 数据库拒绝 ACL 失败：Win32 {}",
            acl_status.0
        )));
    }
    let set_status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR::from_raw(path_wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(new_dacl),
            None,
        )
    };
    unsafe {
        let _ = LocalFree(HLOCAL(everyone_sid.0 as isize));
        let _ = LocalFree(HLOCAL(new_dacl as isize));
        let _ = LocalFree(HLOCAL(descriptor.0 as isize));
    }
    if set_status.0 != 0 {
        return Err(AppError::new(format!(
            "写入 Store 数据库 DACL 失败：Win32 {}",
            set_status.0
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn add_everyone_deny_full_control(_path: &Path) -> Result<(), AppError> {
    Err(AppError::new("Store 搜索建议 ACL 操作仅支持 Windows。"))
}

#[cfg(windows)]
fn set_file_dacl_sddl(path: &Path, sddl: &str) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::{
            Foundation::HLOCAL,
            Security::Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
                SE_FILE_OBJECT,
            },
            Security::{
                GetSecurityDescriptorDacl, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
            },
            System::Memory::LocalFree,
        },
    };
    let path_wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let sddl_wide = sddl.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    if !unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR::from_raw(sddl_wide.as_ptr()),
            1,
            &mut descriptor,
            None,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "解析已保存的 Store ACL 失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let mut dacl_present = 0i32;
    let mut dacl_defaulted = 0i32;
    let mut dacl = std::ptr::null_mut();
    if !unsafe {
        GetSecurityDescriptorDacl(
            descriptor,
            &mut dacl_present,
            &mut dacl,
            &mut dacl_defaulted,
        )
    }
    .as_bool()
        || dacl_present == 0
    {
        unsafe {
            let _ = LocalFree(HLOCAL(descriptor.0 as isize));
        }
        return Err(AppError::new("已保存的 Store ACL 不包含有效 DACL。"));
    }
    let status = unsafe {
        SetNamedSecurityInfoW(
            PCWSTR::from_raw(path_wide.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(dacl),
            None,
        )
    };
    unsafe {
        let _ = LocalFree(HLOCAL(descriptor.0 as isize));
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "还原 Store 数据库 DACL 失败：Win32 {}",
            status.0
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
fn set_file_dacl_sddl(_path: &Path, _sddl: &str) -> Result<(), AppError> {
    Err(AppError::new("Store 搜索建议 ACL 操作仅支持 Windows。"))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_win11_debloat_store_suggestions, require_confirmation,
        restore_win11_debloat_store_suggestions, state_path, store_database_path, validate_state,
        StoreSuggestionsPhase, StoreSuggestionsState,
        WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
        WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
    };
    use std::path::PathBuf;

    #[test]
    fn store_acl_actions_require_distinct_exact_confirmation_before_path_access() {
        assert!(require_confirmation(
            false,
            WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
            WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
            "应用"
        )
        .is_err());
        assert!(require_confirmation(
            true,
            "APPLY",
            WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
            "应用"
        )
        .is_err());
        assert!(require_confirmation(
            false,
            WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
            WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
            "还原"
        )
        .is_err());
        assert!(apply_win11_debloat_store_suggestions(false, "").is_err());
        assert!(restore_win11_debloat_store_suggestions(false, "").is_err());
    }

    #[test]
    fn store_suggestion_paths_are_fixed_under_local_app_data() {
        let local = PathBuf::from(r"C:\Users\Test\AppData\Local");
        assert_eq!(
            store_database_path(&local),
            local.join(r"Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db")
        );
        assert_eq!(
            state_path(&local),
            local.join(r"AntiDefender\Win11Debloat\store-search-suggestions-state.json")
        );
    }

    #[test]
    fn store_state_rejects_wrong_machine_target_and_non_dacl_strings() {
        let current_machine = std::env::var("COMPUTERNAME").unwrap_or_default();
        let state = StoreSuggestionsState {
            version: 1,
            phase: StoreSuggestionsPhase::Applied,
            computer_name: current_machine,
            target: r"C:\Users\Test\AppData\Local\Packages\Microsoft.WindowsStore_8wekyb3d8bbwe\LocalState\store.db".to_owned(),
            original_file_existed: true,
            original_dacl_sddl: "D:(A;;FA;;;OW)".to_owned(),
            applied_dacl_sddl: "D:(D;;FA;;;WD)(A;;FA;;;OW)".to_owned(),
        };
        let expected = PathBuf::from(&state.target);
        assert!(validate_state(&state, &expected).is_ok());
        let mut wrong_target = state.clone();
        wrong_target.target.push_str(".other");
        assert!(validate_state(&wrong_target, &expected).is_err());
        let mut invalid_acl = state;
        invalid_acl.original_dacl_sddl = "S:(bad)".to_owned();
        assert!(validate_state(&invalid_acl, &expected).is_err());
    }
}
