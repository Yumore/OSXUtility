use app_core::{
    error::AppError,
    operation_id::OperationId,
    win11_debloat_backup::{
        build_win11_debloat_restore_rollback_capture_plan,
        validate_win11_debloat_backup_feature_allowlist, validate_win11_debloat_registry_backup,
        Win11DebloatRegistryBackup, Win11DebloatRegistryKeySnapshot,
    },
    win11_debloat_telemetry_tasks::{
        plan_win11_debloat_telemetry_task_restore, validate_win11_debloat_telemetry_task_snapshot,
    },
};

use crate::{capture_win11_debloat_registry_snapshots, Win11DebloatResources};

const MAX_RESTORE_REGISTRY_VALUE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Win11DebloatRegistryRestoreDiff {
    pub registry_keys_to_create: usize,
    pub registry_keys_to_delete: usize,
    pub values_to_set: usize,
    pub values_to_delete: usize,
    pub values_already_matching: usize,
    pub telemetry_task_snapshot_available: bool,
    pub telemetry_tasks_to_enable: usize,
    pub changes: Vec<Win11DebloatRegistryRestoreChange>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Win11DebloatRegistryRestoreOutcome {
    pub telemetry_tasks_applicable: bool,
    pub telemetry_task_snapshot_available: bool,
    pub telemetry_tasks_restored: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatRegistryRestoreChange {
    pub path: String,
    pub item: String,
    pub action: String,
}

const MAX_RESTORE_DIFF_DETAILS: usize = 200;

impl Win11DebloatRegistryRestoreDiff {
    pub fn total_changes(&self) -> usize {
        self.registry_keys_to_create
            + self.registry_keys_to_delete
            + self.values_to_set
            + self.values_to_delete
    }
}

#[cfg(windows)]
pub fn restore_win11_debloat_registry_backup(
    backup: &Win11DebloatRegistryBackup,
    resources: &Win11DebloatResources,
) -> Result<Win11DebloatRegistryRestoreOutcome, AppError> {
    validate_win11_debloat_registry_backup(backup)?;
    validate_win11_debloat_backup_feature_allowlist(
        backup,
        &resources.catalog,
        &resources.registry_files,
    )?;
    let telemetry_snapshot = backup
        .selected_features
        .iter()
        .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"))
        .then_some(backup.telemetry_task_states.as_deref())
        .flatten();
    if let Some(original) = telemetry_snapshot {
        validate_win11_debloat_telemetry_task_snapshot(original)?;
        // Preflight task reads before touching the registry. Re-read after the
        // registry transaction to build the actual restore plan.
        crate::capture_win11_debloat_telemetry_task_states()?;
    }
    let mut hive = resolve_restore_hive(&backup.target)?;
    let transaction = (|| {
        let snapshots = match &hive {
            Some(context) => remap_default_hive_paths(&backup.registry_keys, &context.mount_name)?,
            None => backup.registry_keys.clone(),
        };
        validate_snapshots_before_restore(&snapshots, 0)?;
        restore_transaction(&snapshots)
    })();
    if let Err(error) = transaction {
        let unload = hive
            .take()
            .filter(|context| context.unload_when_done)
            .map(|context| unload_restore_hive(&context.mount_name));
        return match unload {
            None | Some(Ok(())) => Err(error),
            Some(Err(unload_error)) => Err(AppError::new(format!(
                "Win11Debloat 注册表还原失败：{error}；且无法卸载临时用户配置单元：{unload_error}"
            ))),
        };
    }

    let task_restore = if let Some(original) = telemetry_snapshot {
        match crate::capture_win11_debloat_telemetry_task_states() {
            Ok(current) => crate::restore_win11_debloat_telemetry_task_states(original, &current),
            Err(error) => Err(AppError::new(format!(
                "注册表已还原，但遥测任务状态复查失败；未执行任务恢复：{error}"
            ))),
        }
    } else {
        Ok(0)
    };
    let unload = hive
        .take()
        .filter(|context| context.unload_when_done)
        .map(|context| unload_restore_hive(&context.mount_name));
    let telemetry_tasks_restored = match (task_restore, unload) {
        (Ok(restored), None) | (Ok(restored), Some(Ok(()))) => restored,
        (Ok(_), Some(Err(unload_error))) => {
            return Err(AppError::new(format!(
                "注册表和计划任务还原已执行，但无法卸载临时用户配置单元：{unload_error}"
            )));
        }
        (Err(task_error), None) | (Err(task_error), Some(Ok(()))) => return Err(task_error),
        (Err(task_error), Some(Err(unload_error))) => {
            return Err(AppError::new(format!(
                "{task_error}；且无法卸载临时用户配置单元：{unload_error}"
            )));
        }
    };
    Ok(Win11DebloatRegistryRestoreOutcome {
        telemetry_tasks_applicable: backup
            .selected_features
            .iter()
            .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry")),
        telemetry_task_snapshot_available: telemetry_snapshot.is_some(),
        telemetry_tasks_restored,
    })
}

#[cfg(windows)]
pub fn preview_win11_debloat_registry_restore(
    backup: &Win11DebloatRegistryBackup,
    resources: &Win11DebloatResources,
) -> Result<Win11DebloatRegistryRestoreDiff, AppError> {
    validate_win11_debloat_registry_backup(backup)?;
    validate_win11_debloat_backup_feature_allowlist(
        backup,
        &resources.catalog,
        &resources.registry_files,
    )?;
    let telemetry_snapshot = backup
        .selected_features
        .iter()
        .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"))
        .then_some(backup.telemetry_task_states.as_deref())
        .flatten();
    let current_telemetry_snapshot = if let Some(original) = telemetry_snapshot {
        validate_win11_debloat_telemetry_task_snapshot(original)?;
        Some(crate::capture_win11_debloat_telemetry_task_states()?)
    } else {
        None
    };
    let mut hive = resolve_restore_hive(&backup.target)?;
    let preview = (|| {
        let snapshots = match &hive {
            Some(context) => remap_default_hive_paths(&backup.registry_keys, &context.mount_name)?,
            None => backup.registry_keys.clone(),
        };
        validate_snapshots_before_restore(&snapshots, 0)?;
        let capture_plan = build_win11_debloat_restore_rollback_capture_plan(&snapshots);
        let current = capture_win11_debloat_registry_snapshots(&capture_plan)?;
        let mut diff = compare_restore_snapshots(&snapshots, &current);
        diff.telemetry_task_snapshot_available = telemetry_snapshot.is_some();
        if let (Some(original), Some(telemetry_current)) =
            (telemetry_snapshot, current_telemetry_snapshot.as_deref())
        {
            diff.telemetry_tasks_to_enable =
                plan_win11_debloat_telemetry_task_restore(original, telemetry_current)?.len();
        }
        Ok(diff)
    })();
    let unload = hive
        .take()
        .filter(|context| context.unload_when_done)
        .map(|context| unload_restore_hive(&context.mount_name));
    match (preview, unload) {
        (Ok(diff), None) | (Ok(diff), Some(Ok(()))) => Ok(diff),
        (Ok(_), Some(Err(error))) => Err(AppError::new(format!(
            "还原差异检查已完成，但无法卸载临时用户配置单元：{error}"
        ))),
        (Err(error), None) | (Err(error), Some(Ok(()))) => Err(error),
        (Err(error), Some(Err(unload_error))) => Err(AppError::new(format!(
            "还原差异检查失败：{error}；且无法卸载临时用户配置单元：{unload_error}"
        ))),
    }
}

#[cfg(not(windows))]
pub fn preview_win11_debloat_registry_restore(
    _backup: &Win11DebloatRegistryBackup,
    _resources: &Win11DebloatResources,
) -> Result<Win11DebloatRegistryRestoreDiff, AppError> {
    Err(AppError::new(
        "Win11Debloat 注册表还原预览目前仅支持 Windows。",
    ))
}

fn compare_restore_snapshots(
    desired: &[Win11DebloatRegistryKeySnapshot],
    current: &[Win11DebloatRegistryKeySnapshot],
) -> Win11DebloatRegistryRestoreDiff {
    fn index_snapshots<'a>(
        snapshots: &'a [Win11DebloatRegistryKeySnapshot],
        index: &mut std::collections::HashMap<String, &'a Win11DebloatRegistryKeySnapshot>,
    ) {
        for snapshot in snapshots {
            index.insert(snapshot.path.to_lowercase(), snapshot);
            index_snapshots(&snapshot.sub_keys, index);
        }
    }

    let mut current_index = std::collections::HashMap::new();
    index_snapshots(current, &mut current_index);
    let mut diff = Win11DebloatRegistryRestoreDiff::default();
    fn compare_key(
        desired: &Win11DebloatRegistryKeySnapshot,
        current_index: &std::collections::HashMap<String, &Win11DebloatRegistryKeySnapshot>,
        diff: &mut Win11DebloatRegistryRestoreDiff,
    ) {
        let current = current_index.get(&desired.path.to_lowercase()).copied();
        let current_exists = current.is_some_and(|snapshot| snapshot.exists);
        match (desired.exists, current_exists) {
            (true, false) => {
                diff.registry_keys_to_create += 1;
                push_restore_diff_detail(diff, &desired.path, "(键)", "创建键");
            }
            (false, true) => {
                diff.registry_keys_to_delete += 1;
                push_restore_diff_detail(diff, &desired.path, "(键)", "删除键及其子树");
            }
            _ => {}
        }
        for value in &desired.values {
            let current_value = current
                .into_iter()
                .flat_map(|snapshot| snapshot.values.iter())
                .find(|candidate| candidate.name.eq_ignore_ascii_case(&value.name));
            match (value.exists, current_value) {
                (true, Some(current_value))
                    if current_value.exists
                        && current_value.kind.as_deref().is_some_and(|kind| {
                            value
                                .kind
                                .as_deref()
                                .is_some_and(|desired_kind| desired_kind.eq_ignore_ascii_case(kind))
                        })
                        && current_value.data == value.data =>
                {
                    diff.values_already_matching += 1;
                }
                (true, _) => {
                    diff.values_to_set += 1;
                    push_restore_diff_detail(diff, &desired.path, &value.name, "写入值");
                }
                (false, Some(current_value)) if current_value.exists => {
                    diff.values_to_delete += 1;
                    push_restore_diff_detail(diff, &desired.path, &value.name, "删除值");
                }
                (false, _) => {}
            }
        }
        for child in &desired.sub_keys {
            compare_key(child, current_index, diff);
        }
    }
    for snapshot in desired {
        compare_key(snapshot, &current_index, &mut diff);
    }
    diff
}

fn push_restore_diff_detail(
    diff: &mut Win11DebloatRegistryRestoreDiff,
    path: &str,
    item: &str,
    action: &str,
) {
    if diff.changes.len() < MAX_RESTORE_DIFF_DETAILS {
        diff.changes.push(Win11DebloatRegistryRestoreChange {
            path: path.to_owned(),
            item: item.to_owned(),
            action: action.to_owned(),
        });
    }
}

fn restore_transaction(snapshots: &[Win11DebloatRegistryKeySnapshot]) -> Result<(), AppError> {
    let rollback_plan = build_win11_debloat_restore_rollback_capture_plan(snapshots);
    let rollback_snapshots = capture_win11_debloat_registry_snapshots(&rollback_plan)?;
    match restore_snapshots(snapshots) {
        Ok(()) => Ok(()),
        Err(restore_error) => match restore_snapshots(&rollback_snapshots) {
            Ok(()) => Err(AppError::new(format!(
                "Win11Debloat 注册表还原失败；已恢复操作前状态：{restore_error}"
            ))),
            Err(rollback_error) => Err(AppError::new(format!(
                "Win11Debloat 注册表还原失败，且自动回滚未能完全完成。还原错误：{restore_error}；回滚错误：{rollback_error}"
            ))),
        },
    }
}

#[cfg(not(windows))]
pub fn restore_win11_debloat_registry_backup(
    _backup: &Win11DebloatRegistryBackup,
    _resources: &Win11DebloatResources,
) -> Result<Win11DebloatRegistryRestoreOutcome, AppError> {
    Err(AppError::new("Win11Debloat 注册表还原目前仅支持 Windows。"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RestoreHiveContext {
    mount_name: String,
    unload_when_done: bool,
}

#[cfg(windows)]
fn resolve_restore_hive(target: &str) -> Result<Option<RestoreHiveContext>, AppError> {
    if let Some(target_user) = target.strip_prefix("CurrentUser:") {
        let current_user = std::env::var("USERNAME")
            .map_err(|_| AppError::new("无法确认当前 Windows 用户，已拒绝还原注册表备份。"))?;
        if !current_user_target_matches(target_user, &current_user) {
            return Err(AppError::new(format!(
                "备份属于用户“{target_user}”，当前登录用户为“{current_user}”；已拒绝跨用户还原。"
            )));
        }
        return Ok(None);
    }

    let (target_user, default_profile) = if target == "DefaultUserProfile" {
        ("Default".to_owned(), true)
    } else if let Some(user) = target.strip_prefix("User:") {
        let user = normalize_user_name(user);
        if user.is_empty() {
            return Err(AppError::new("Win11Debloat 备份的目标用户名为空。"));
        }
        (user.clone(), user.eq_ignore_ascii_case("Default"))
    } else {
        return Err(AppError::new("Win11Debloat 注册表备份目标不受支持。"));
    };

    if default_profile {
        let hive_file = find_default_profile_hive()?;
        let mount_name = if is_registry_hive_loaded("Default")? {
            "Default".to_owned()
        } else {
            let temporary_mount = temporary_hive_mount_name();
            load_user_hive(&temporary_mount, &hive_file)?;
            temporary_mount
        };
        return Ok(Some(RestoreHiveContext {
            unload_when_done: mount_name.starts_with("AntiDefenderRestore-"),
            mount_name,
        }));
    }

    let sid = resolve_account_sid(&target_user)?;
    let hive_file = find_user_profile_hive(&sid, &target_user)?;
    if is_registry_hive_loaded(&sid)? {
        return Ok(Some(RestoreHiveContext {
            mount_name: sid,
            unload_when_done: false,
        }));
    }
    let temporary_mount = temporary_hive_mount_name();
    load_user_hive(&temporary_mount, &hive_file)?;
    Ok(Some(RestoreHiveContext {
        mount_name: temporary_mount,
        unload_when_done: true,
    }))
}

fn normalize_user_name(user: &str) -> String {
    user.chars()
        .filter(|character| !matches!(*character, '\u{200b}'..='\u{200d}' | '\u{feff}'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn temporary_hive_mount_name() -> String {
    format!("AntiDefenderRestore-{}", OperationId::new())
}

#[cfg(windows)]
fn is_registry_hive_loaded(mount_name: &str) -> Result<bool, AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_USERS, KEY_READ},
    };
    let mount = mount_name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_USERS,
            PCWSTR::from_raw(mount.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    match status.0 {
        0 => {
            let _ = unsafe { RegCloseKey(key) };
            Ok(true)
        }
        2 => Ok(false),
        code => Err(registry_error("检查用户配置单元状态失败", mount_name, code)),
    }
}

#[cfg(windows)]
fn load_user_hive(mount_name: &str, hive_file: &std::path::Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegLoadKeyW, HKEY_USERS},
    };
    let _privileges = RegistryHivePrivileges::enable()?;
    let mount = mount_name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let file = hive_file
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let status = unsafe {
        RegLoadKeyW(
            HKEY_USERS,
            PCWSTR::from_raw(mount.as_ptr()),
            PCWSTR::from_raw(file.as_ptr()),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "加载目标用户注册表配置单元失败：{} -> {}（Win32 {}）；请确认管理员权限与配置单元文件访问权限。",
            hive_file.display(),
            mount_name,
            status.0
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn unload_restore_hive(mount_name: &str) -> Result<(), AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegUnLoadKeyW, HKEY_USERS},
    };
    let _privileges = RegistryHivePrivileges::enable()?;
    let mount = mount_name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let status = unsafe { RegUnLoadKeyW(HKEY_USERS, PCWSTR::from_raw(mount.as_ptr())) };
    if status.0 != 0 {
        return Err(registry_error(
            "卸载临时用户配置单元失败",
            mount_name,
            status.0,
        ));
    }
    Ok(())
}

#[cfg(windows)]
struct RegistryHivePrivileges {
    token: windows::Win32::Foundation::HANDLE,
    previous_states: Vec<windows::Win32::Security::TOKEN_PRIVILEGES>,
}

#[cfg(windows)]
impl RegistryHivePrivileges {
    fn enable() -> Result<Self, AppError> {
        use windows::{
            core::PCWSTR,
            Win32::{
                Foundation::{
                    GetLastError, SetLastError, ERROR_NOT_ALL_ASSIGNED, ERROR_SUCCESS, FALSE,
                    HANDLE, LUID,
                },
                Security::{
                    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES,
                    SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
                },
                System::Threading::{GetCurrentProcess, OpenProcessToken},
            },
        };

        let mut token = HANDLE::default();
        let access = TOKEN_QUERY | TOKEN_ADJUST_PRIVILEGES;
        let opened = unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut token) };
        if !opened.as_bool() {
            return Err(AppError::new(format!(
                "打开当前进程令牌失败，无法加载/卸载用户配置单元（Win32 {}）。",
                unsafe { GetLastError() }.0
            )));
        }

        let mut privileges = Self {
            token,
            previous_states: Vec::with_capacity(2),
        };
        for name in ["SeRestorePrivilege", "SeBackupPrivilege"] {
            let name_wide = name.encode_utf16().chain([0]).collect::<Vec<_>>();
            let mut luid = LUID::default();
            if !unsafe {
                LookupPrivilegeValueW(
                    PCWSTR::null(),
                    PCWSTR::from_raw(name_wide.as_ptr()),
                    &mut luid,
                )
            }
            .as_bool()
            {
                return Err(AppError::new(format!(
                    "解析 Windows 权限 {name} 失败（Win32 {}）。",
                    unsafe { GetLastError() }.0
                )));
            }

            let requested = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES {
                    Luid: luid,
                    Attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            let mut previous = TOKEN_PRIVILEGES::default();
            let mut returned = 0u32;
            unsafe { SetLastError(ERROR_SUCCESS) };
            let adjusted = unsafe {
                AdjustTokenPrivileges(
                    privileges.token,
                    FALSE,
                    Some(&requested),
                    std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                    Some(&mut previous),
                    Some(&mut returned),
                )
            };
            if !adjusted.as_bool() {
                return Err(AppError::new(format!(
                    "启用 Windows 权限 {name} 失败（Win32 {}）。",
                    unsafe { GetLastError() }.0
                )));
            }
            privileges.previous_states.push(previous);
            let error = unsafe { GetLastError() };
            if error == ERROR_NOT_ALL_ASSIGNED {
                return Err(AppError::new(format!(
                    "当前令牌未授予 {name}，无法加载/卸载用户配置单元。"
                )));
            }
        }
        Ok(privileges)
    }
}

#[cfg(windows)]
impl Drop for RegistryHivePrivileges {
    fn drop(&mut self) {
        use windows::Win32::{
            Foundation::{CloseHandle, FALSE},
            Security::{AdjustTokenPrivileges, TOKEN_PRIVILEGES},
        };
        for previous in self.previous_states.iter().rev() {
            let _ = unsafe {
                AdjustTokenPrivileges(
                    self.token,
                    FALSE,
                    Some(previous),
                    std::mem::size_of::<TOKEN_PRIVILEGES>() as u32,
                    None,
                    None,
                )
            };
        }
        let _ = unsafe { CloseHandle(self.token) };
    }
}

#[cfg(windows)]
fn resolve_account_sid(user_name: &str) -> Result<String, AppError> {
    use windows::{
        core::{PCWSTR, PWSTR},
        Win32::{
            Foundation::{GetLastError, ERROR_INSUFFICIENT_BUFFER, HLOCAL},
            Security::{LookupAccountNameW, SID_NAME_USE},
        },
    };
    if is_valid_sid_string(user_name) {
        return Ok(user_name.to_owned());
    }
    let account = user_name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut sid_bytes = 0u32;
    let mut domain_chars = 0u32;
    let mut account_type = SID_NAME_USE::default();
    let first_result = unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR::from_raw(account.as_ptr()),
            windows::Win32::Foundation::PSID::default(),
            &mut sid_bytes,
            PWSTR::null(),
            &mut domain_chars,
            &mut account_type,
        )
    };
    if first_result.as_bool() || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER {
        return Err(AppError::new(format!(
            "无法解析 Win11Debloat 目标用户 SID：{user_name}。"
        )));
    }
    if sid_bytes == 0 || sid_bytes > 4096 || domain_chars > 32_768 {
        return Err(AppError::new("目标用户 SID 或域名称长度超出限制。"));
    }
    let mut sid = vec![0u8; sid_bytes as usize];
    let mut domain = vec![0u16; domain_chars as usize];
    let resolved = unsafe {
        LookupAccountNameW(
            PCWSTR::null(),
            PCWSTR::from_raw(account.as_ptr()),
            windows::Win32::Foundation::PSID(sid.as_mut_ptr().cast()),
            &mut sid_bytes,
            PWSTR::from_raw(domain.as_mut_ptr()),
            &mut domain_chars,
            &mut account_type,
        )
    };
    if !resolved.as_bool() {
        return Err(AppError::new(format!(
            "解析 Win11Debloat 目标用户 SID 失败：{user_name}（Win32 {}）。",
            unsafe { GetLastError() }.0
        )));
    }
    let mut sid_string = PWSTR::null();
    let converted = unsafe {
        windows::Win32::Security::Authorization::ConvertSidToStringSidW(
            windows::Win32::Foundation::PSID(sid.as_mut_ptr().cast()),
            &mut sid_string,
        )
    };
    if !converted.as_bool() || sid_string.is_null() {
        return Err(AppError::new(format!(
            "将目标用户 SID 转为文本失败：{user_name}（Win32 {}）。",
            unsafe { GetLastError() }.0
        )));
    }
    let sid_text = unsafe { sid_string.to_string() }
        .map_err(|error| AppError::new(format!("读取目标用户 SID 失败：{error}")));
    let _ = unsafe { windows::Win32::System::Memory::LocalFree(HLOCAL(sid_string.0 as isize)) };
    sid_text
}

#[cfg(windows)]
fn is_valid_sid_string(value: &str) -> bool {
    let mut parts = value.split('-');
    if parts.next() != Some("S")
        || parts
            .next()
            .and_then(|part| part.parse::<u8>().ok())
            .is_none()
    {
        return false;
    }
    let Some(authority) = parts.next() else {
        return false;
    };
    if authority.parse::<u64>().is_err() {
        return false;
    }
    let sub_authorities = parts.collect::<Vec<_>>();
    !sub_authorities.is_empty()
        && sub_authorities.len() <= 15
        && sub_authorities
            .iter()
            .all(|part| !part.is_empty() && part.parse::<u32>().is_ok())
}

#[cfg(windows)]
fn find_user_profile_hive(sid: &str, user_name: &str) -> Result<std::path::PathBuf, AppError> {
    let profile = read_profile_image_path(sid)?.or_else(|| fallback_profile_path(user_name));
    let profile = profile.ok_or_else(|| {
        AppError::new(format!(
            "无法找到 Win11Debloat 目标用户配置文件：{user_name}。"
        ))
    })?;
    validate_nt_user_hive(profile)
}

#[cfg(windows)]
fn find_default_profile_hive() -> Result<std::path::PathBuf, AppError> {
    let mut candidates = Vec::new();
    if let Some(system_drive) = std::env::var_os("SystemDrive") {
        candidates.push(
            std::path::PathBuf::from(system_drive)
                .join("Users")
                .join("Default"),
        );
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        if let Some(parent) = std::path::Path::new(&user_profile).parent() {
            candidates.push(parent.join("Default"));
        }
    }
    candidates
        .into_iter()
        .map(validate_nt_user_hive)
        .find_map(Result::ok)
        .ok_or_else(|| AppError::new("找不到 Default 用户配置文件中的 NTUSER.DAT。"))
}

#[cfg(windows)]
fn fallback_profile_path(user_name: &str) -> Option<std::path::PathBuf> {
    let leaf = user_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(user_name)
        .split('@')
        .next()
        .unwrap_or(user_name);
    let roots = [
        std::env::var_os("SystemDrive")
            .map(std::path::PathBuf::from)
            .map(|drive| drive.join("Users")),
        std::env::var_os("USERPROFILE").and_then(|profile| {
            std::path::Path::new(&profile)
                .parent()
                .map(std::path::Path::to_path_buf)
        }),
    ];
    roots
        .into_iter()
        .flatten()
        .map(|root| root.join(leaf))
        .find(|profile| profile.join("NTUSER.DAT").is_file())
}

#[cfg(windows)]
fn validate_nt_user_hive(profile: std::path::PathBuf) -> Result<std::path::PathBuf, AppError> {
    if !profile.is_absolute() || !profile.is_dir() {
        return Err(AppError::new(format!(
            "用户配置文件目录不存在或路径无效：{}。",
            profile.display()
        )));
    }
    let hive = profile.join("NTUSER.DAT");
    if !hive.is_file() {
        return Err(AppError::new(format!(
            "用户配置单元文件不存在：{}。",
            hive.display()
        )));
    }
    Ok(hive)
}

#[cfg(windows)]
fn read_profile_image_path(sid: &str) -> Result<Option<std::path::PathBuf>, AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
            REG_EXPAND_SZ, REG_SZ,
        },
    };
    let subkey = format!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\ProfileList\\{sid}");
    let wide_subkey = subkey.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut key = HKEY::default();
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(wide_subkey.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if open.0 == 2 {
        return Ok(None);
    }
    if open.0 != 0 {
        return Err(registry_error(
            "读取用户配置文件注册表项失败",
            &subkey,
            open.0,
        ));
    }
    let value_name = "ProfileImagePath\0".encode_utf16().collect::<Vec<_>>();
    let mut kind = windows::Win32::System::Registry::REG_VALUE_TYPE::default();
    let mut byte_count = 0u32;
    let query = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(value_name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut byte_count),
        )
    };
    let result = if query.0 == 2 {
        Ok(None)
    } else if query.0 != 0 {
        Err(registry_error(
            "读取用户配置文件路径长度失败",
            &subkey,
            query.0,
        ))
    } else if byte_count > 32_768 || byte_count % 2 != 0 {
        Err(AppError::new("ProfileImagePath 注册表数据长度无效。"))
    } else {
        let mut bytes = vec![0u8; byte_count as usize];
        let read = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR::from_raw(value_name.as_ptr()),
                None,
                Some(&mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&mut byte_count),
            )
        };
        if read.0 != 0 || byte_count as usize > bytes.len() {
            Err(registry_error("读取用户配置文件路径失败", &subkey, read.0))
        } else if kind != REG_SZ && kind != REG_EXPAND_SZ {
            Err(AppError::new("ProfileImagePath 类型不是字符串。"))
        } else {
            let units = bytes[..byte_count as usize]
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .take_while(|unit| *unit != 0)
                .collect::<Vec<_>>();
            match String::from_utf16(&units) {
                Ok(value) if !value.trim().is_empty() => {
                    let value = expand_environment_variables(&value)?;
                    Ok(Some(std::path::PathBuf::from(value)))
                }
                _ => Err(AppError::new(
                    "ProfileImagePath 内容为空或不是有效 UTF-16。",
                )),
            }
        }
    };
    let _ = unsafe { RegCloseKey(key) };
    result
}

#[cfg(windows)]
fn expand_environment_variables(value: &str) -> Result<String, AppError> {
    use windows::{core::PCWSTR, Win32::System::Environment::ExpandEnvironmentStringsW};
    let source = value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let required = unsafe { ExpandEnvironmentStringsW(PCWSTR::from_raw(source.as_ptr()), None) };
    if required == 0 || required > 32_768 {
        return Err(AppError::new("展开用户配置文件环境变量失败或结果过长。"));
    }
    let mut expanded = vec![0u16; required as usize];
    let written = unsafe {
        ExpandEnvironmentStringsW(PCWSTR::from_raw(source.as_ptr()), Some(&mut expanded))
    };
    if written == 0 || written > required {
        return Err(AppError::new("展开用户配置文件环境变量失败。"));
    }
    String::from_utf16(&expanded[..written as usize - 1])
        .map_err(|_| AppError::new("展开后的用户配置文件路径不是有效 UTF-16。"))
}

#[cfg(windows)]
fn remap_default_hive_paths(
    snapshots: &[Win11DebloatRegistryKeySnapshot],
    mount_name: &str,
) -> Result<Vec<Win11DebloatRegistryKeySnapshot>, AppError> {
    fn remap(
        snapshot: &mut Win11DebloatRegistryKeySnapshot,
        mount_name: &str,
    ) -> Result<(), AppError> {
        const PREFIX: &str = "HKEY_USERS\\Default";
        if snapshot.path.len() >= PREFIX.len()
            && snapshot.path[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)
            && snapshot
                .path
                .as_bytes()
                .get(PREFIX.len())
                .is_some_and(|separator| *separator == b'\\')
        {
            snapshot.path = format!(
                "HKEY_USERS\\{}{}",
                mount_name,
                &snapshot.path[PREFIX.len()..]
            );
        }
        for child in &mut snapshot.sub_keys {
            remap(child, mount_name)?;
        }
        Ok(())
    }
    let mut mapped = snapshots.to_vec();
    for snapshot in &mut mapped {
        remap(snapshot, mount_name)?;
    }
    Ok(mapped)
}

fn current_user_target_matches(target_user: &str, current_user: &str) -> bool {
    !target_user.trim().is_empty() && target_user.eq_ignore_ascii_case(current_user)
}

fn validate_snapshots_before_restore(
    snapshots: &[Win11DebloatRegistryKeySnapshot],
    depth: usize,
) -> Result<(), AppError> {
    if depth > 64 {
        return Err(AppError::new("Win11Debloat 注册表还原超过递归层级限制。"));
    }
    for snapshot in snapshots {
        if snapshot.path.len() > 2048
            || snapshot.path.contains('\0')
            || snapshot.path.contains('/')
            || snapshot.path.chars().any(char::is_control)
        {
            return Err(AppError::new("Win11Debloat 注册表还原路径无效。"));
        }
        snapshot
            .path
            .split_once('\\')
            .filter(|(hive, subkey)| {
                matches!(
                    hive.to_ascii_uppercase().as_str(),
                    "HKEY_LOCAL_MACHINE" | "HKEY_CURRENT_USER" | "HKEY_CLASSES_ROOT" | "HKEY_USERS"
                ) && !subkey.is_empty()
                    && !subkey
                        .split('\\')
                        .any(|part| part.is_empty() || part == "." || part == "..")
            })
            .ok_or_else(|| AppError::new("Win11Debloat 注册表还原路径不受支持。"))?;
        for value in &snapshot.values {
            if value.name.contains('\0') {
                return Err(AppError::new("Win11Debloat 注册表值名称无效。"));
            }
            if value.exists {
                #[cfg(windows)]
                encode_registry_value(value)?;
            } else if value.kind.is_some() || value.data.is_some() {
                return Err(AppError::new(
                    "不存在的 Win11Debloat 注册表值不能包含类型或数据。",
                ));
            }
        }
        validate_snapshots_before_restore(&snapshot.sub_keys, depth + 1)?;
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn restore_snapshots(
    snapshots: &[Win11DebloatRegistryKeySnapshot],
) -> Result<(), AppError> {
    for snapshot in snapshots {
        restore_key_snapshot(snapshot)?;
    }
    Ok(())
}

#[cfg(windows)]
pub fn restore_ccleaner_registry_snapshot(
    snapshot: &Win11DebloatRegistryKeySnapshot,
) -> Result<(), AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{
            RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        },
    };
    if !crate::win11_debloat_registry::is_safe_ccleaner_registry_target(
        &snapshot
            .path
            .replace("HKEY_LOCAL_MACHINE\\", "HKLM\\")
            .replace("HKEY_CURRENT_USER\\", "HKCU\\"),
    ) {
        return Err(AppError::new(
            "注册表快照目标不在 C Cleaner Plus 允许范围内。",
        ));
    }
    let mut nodes = 0;
    validate_ccleaner_snapshot_tree(snapshot, &snapshot.path, 0, &mut nodes)?;
    let (hive, subkey) = snapshot
        .path
        .split_once('\\')
        .ok_or_else(|| AppError::new("注册表快照路径无效。"))?;
    let root = if hive.eq_ignore_ascii_case("HKEY_LOCAL_MACHINE") {
        HKEY_LOCAL_MACHINE
    } else if hive.eq_ignore_ascii_case("HKEY_CURRENT_USER") {
        HKEY_CURRENT_USER
    } else {
        return Err(AppError::new("注册表快照根键无效。"));
    };
    let wide = subkey.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut existing = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            KEY_READ,
            &mut existing,
        )
    };
    if status.0 == 0 {
        let _ = unsafe { RegCloseKey(existing) };
        return Err(AppError::new("还原目标注册表键已存在，拒绝覆盖。"));
    }
    if status.0 != 2 && status.0 != 3 {
        return Err(AppError::new(format!(
            "检查注册表还原目标失败（Windows 错误 {}）。",
            status.0
        )));
    }
    restore_snapshots(std::slice::from_ref(snapshot))
}

#[cfg(windows)]
pub(crate) fn restore_ccleaner_service_registry_snapshot(
    snapshot: &Win11DebloatRegistryKeySnapshot,
    service_name: &str,
) -> Result<(), AppError> {
    let expected_target = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{service_name}");
    if !crate::ccleaner_uninstall_service::is_safe_ccleaner_service_target(
        &expected_target,
        service_name,
    ) || snapshot.path != expected_target.replace("HKLM\\", "HKEY_LOCAL_MACHINE\\")
    {
        return Err(AppError::new("服务注册表快照路径与服务名称不匹配。"));
    }
    let mut nodes = 0;
    validate_ccleaner_snapshot_tree(snapshot, &snapshot.path, 0, &mut nodes)?;
    restore_snapshots(std::slice::from_ref(snapshot))
}

#[cfg(windows)]
pub(crate) fn restore_ccleaner_association_snapshots(
    snapshots: &[Win11DebloatRegistryKeySnapshot],
) -> Result<(), AppError> {
    let allowed = crate::ccleaner_default_associations::association_snapshot_paths();
    let mut seen = std::collections::HashSet::new();
    if snapshots.len() != allowed.len()
        || snapshots.iter().any(|snapshot| {
            !allowed
                .iter()
                .any(|path| snapshot.path.eq_ignore_ascii_case(path))
                || !seen.insert(snapshot.path.to_ascii_lowercase())
        })
        || allowed
            .iter()
            .any(|path| !seen.contains(&path.to_ascii_lowercase()))
    {
        return Err(AppError::new("默认关联快照超出固定注册表路径范围。"));
    }
    for snapshot in snapshots {
        validate_snapshots_before_restore(std::slice::from_ref(snapshot), 0)?;
    }
    restore_transaction(snapshots)
}

#[cfg(windows)]
pub fn delete_ccleaner_registry_target(
    path: &str,
    expected_snapshot: &str,
) -> Result<(), AppError> {
    if !crate::win11_debloat_registry::is_safe_ccleaner_registry_target(path) {
        return Err(AppError::new("注册表目标不在 C Cleaner Plus 允许范围内。"));
    }
    if expected_snapshot.is_empty() {
        return Err(AppError::new("缺少注册表候选快照，拒绝删除。"));
    }
    let snapshot = crate::capture_ccleaner_registry_snapshot(path)?;
    let bytes = serde_json::to_vec(&snapshot)
        .map_err(|error| AppError::new(format!("序列化注册表残留快照失败：{error}")))?;
    let current_snapshot = crate::sha256::sha256_bytes(&bytes)?;
    if current_snapshot != expected_snapshot {
        return Err(AppError::new("注册表残留在扫描后发生变化，请重新扫描。"));
    }
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    };
    let (hive, key) = path
        .split_once('\\')
        .ok_or_else(|| AppError::new("C Cleaner Plus 注册表路径无效。"))?;
    let root = if hive.eq_ignore_ascii_case("HKLM") {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    let wide = key.encode_utf16().chain([0]).collect::<Vec<_>>();
    let status = unsafe { RegDeleteTreeW(root, PCWSTR::from_raw(wide.as_ptr())) };
    if status.0 == 0 || status.0 == 2 {
        Ok(())
    } else {
        Err(AppError::new(format!(
            "删除注册表残留失败 {path}（Windows 错误 {}）。",
            status.0
        )))
    }
}

#[cfg(not(windows))]
pub fn restore_ccleaner_registry_snapshot(
    _snapshot: &Win11DebloatRegistryKeySnapshot,
) -> Result<(), AppError> {
    Err(AppError::new("C Cleaner Plus 注册表还原仅支持 Windows。"))
}

#[cfg(not(windows))]
pub fn delete_ccleaner_registry_target(
    _path: &str,
    _expected_snapshot: &str,
) -> Result<(), AppError> {
    Err(AppError::new("C Cleaner Plus 注册表处置仅支持 Windows。"))
}

#[cfg(windows)]
fn validate_ccleaner_snapshot_tree(
    snapshot: &Win11DebloatRegistryKeySnapshot,
    expected_path: &str,
    depth: usize,
    nodes: &mut usize,
) -> Result<(), AppError> {
    use app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES;
    *nodes = nodes.saturating_add(1);
    if *nodes > 50_000
        || depth > 64
        || snapshot.path != expected_path
        || !snapshot.exists
        || snapshot.path.len() > 2048
        || snapshot.values.len() > 50_000
        || snapshot.sub_keys.len() > 50_000
    {
        return Err(AppError::new(
            "C Cleaner Plus 注册表快照结构无效或超出限制。",
        ));
    }
    let mut child_names = std::collections::HashSet::new();
    for child in &snapshot.sub_keys {
        let name = child
            .path
            .strip_prefix(&format!("{}\\", snapshot.path))
            .filter(|name| !name.contains('\\') && !name.is_empty())
            .ok_or_else(|| AppError::new("C Cleaner Plus 注册表快照包含越界子键。"))?;
        if !child_names.insert(name.to_ascii_lowercase()) {
            return Err(AppError::new("C Cleaner Plus 注册表快照包含重复子键。"));
        }
        validate_ccleaner_snapshot_tree(child, &child.path, depth + 1, nodes)?;
    }
    let encoded = serde_json::to_vec(snapshot)
        .map_err(|error| AppError::new(format!("校验注册表快照失败：{error}")))?;
    if encoded.len() > MAX_WIN11_DEBLOAT_BACKUP_BYTES {
        return Err(AppError::new("C Cleaner Plus 注册表快照超过 32 MiB 限制。"));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn restore_snapshots(
    _snapshots: &[Win11DebloatRegistryKeySnapshot],
) -> Result<(), AppError> {
    Err(AppError::new("Win11Debloat 注册表还原目前仅支持 Windows。"))
}

#[cfg(windows)]
fn restore_key_snapshot(snapshot: &Win11DebloatRegistryKeySnapshot) -> Result<(), AppError> {
    use windows::{
        core::PCWSTR,
        Win32::System::Registry::{
            RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW,
            RegSetValueExW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
            HKEY_USERS, KEY_WRITE, REG_OPEN_CREATE_OPTIONS,
        },
    };

    let (hive_name, subkey_path) = snapshot
        .path
        .split_once('\\')
        .ok_or_else(|| AppError::new("Win11Debloat 注册表还原路径无效。"))?;
    let hive = match hive_name.to_ascii_uppercase().as_str() {
        "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        "HKEY_USERS" => HKEY_USERS,
        _ => return Err(AppError::new("Win11Debloat 注册表根键不受支持。")),
    };
    let wide_subkey = subkey_path.encode_utf16().chain([0]).collect::<Vec<_>>();
    if !snapshot.exists {
        let delete_tree = unsafe { RegDeleteTreeW(hive, PCWSTR::from_raw(wide_subkey.as_ptr())) };
        if delete_tree.0 != 0 && delete_tree.0 != 2 {
            return Err(registry_error(
                "删除注册表键树失败",
                &snapshot.path,
                delete_tree.0,
            ));
        }
        let delete_key = unsafe { RegDeleteKeyW(hive, PCWSTR::from_raw(wide_subkey.as_ptr())) };
        if delete_key.0 != 0 && delete_key.0 != 2 {
            return Err(registry_error(
                "删除注册表键失败",
                &snapshot.path,
                delete_key.0,
            ));
        }
        return Ok(());
    }

    let mut key = HKEY::default();
    let create = unsafe {
        RegCreateKeyExW(
            hive,
            PCWSTR::from_raw(wide_subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPEN_CREATE_OPTIONS(0),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if create.0 != 0 {
        return Err(registry_error(
            "创建或打开注册表键失败",
            &snapshot.path,
            create.0,
        ));
    }
    let result = (|| {
        for value in &snapshot.values {
            let wide_name = value.name.encode_utf16().chain([0]).collect::<Vec<_>>();
            if !value.exists {
                let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(wide_name.as_ptr())) };
                if status.0 != 0 && status.0 != 2 {
                    return Err(registry_error(
                        "删除注册表值失败",
                        &format!("{}\\{}", snapshot.path, value.name),
                        status.0,
                    ));
                }
                continue;
            }
            let (kind, bytes) = encode_registry_value(value)?;
            let status = unsafe {
                RegSetValueExW(
                    key,
                    PCWSTR::from_raw(wide_name.as_ptr()),
                    0,
                    kind,
                    Some(&bytes),
                )
            };
            if status.0 != 0 {
                return Err(registry_error(
                    "写入注册表值失败",
                    &format!("{}\\{}", snapshot.path, value.name),
                    status.0,
                ));
            }
        }
        Ok(())
    })();
    let _ = unsafe { RegCloseKey(key) };
    result?;

    for child in &snapshot.sub_keys {
        restore_key_snapshot(child)?;
    }
    Ok(())
}

fn encode_registry_value(
    value: &app_core::win11_debloat_backup::Win11DebloatRegistryValueSnapshot,
) -> Result<(windows::Win32::System::Registry::REG_VALUE_TYPE, Vec<u8>), AppError> {
    use windows::Win32::System::Registry::{
        REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ,
    };
    let kind = value
        .kind
        .as_deref()
        .ok_or_else(|| AppError::new("Win11Debloat 注册表值缺少类型。"))?;
    let data = value
        .data
        .as_ref()
        .ok_or_else(|| AppError::new("Win11Debloat 注册表值缺少数据。"))?;
    let (kind, bytes) = match kind.to_ascii_lowercase().as_str() {
        "string" => (REG_SZ, encode_wide_string(data)?),
        "expandstring" => (REG_EXPAND_SZ, encode_wide_string(data)?),
        "binary" => (
            REG_BINARY,
            data.as_array()
                .ok_or_else(|| AppError::new("Win11Debloat 二进制注册表值格式无效。"))?
                .iter()
                .map(|byte| {
                    byte.as_u64()
                        .filter(|byte| *byte <= u8::MAX as u64)
                        .map(|byte| byte as u8)
                        .ok_or_else(|| AppError::new("Win11Debloat 二进制注册表值超出范围。"))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        "dword" => (
            REG_DWORD,
            data.as_u64()
                .filter(|number| *number <= u32::MAX as u64)
                .ok_or_else(|| AppError::new("Win11Debloat DWORD 注册表值超出范围。"))?
                .to_le_bytes()[..4]
                .to_vec(),
        ),
        "qword" => (
            REG_QWORD,
            data.as_u64()
                .ok_or_else(|| AppError::new("Win11Debloat QWORD 注册表值超出范围。"))?
                .to_le_bytes()
                .to_vec(),
        ),
        "multistring" => {
            let strings = data
                .as_array()
                .ok_or_else(|| AppError::new("Win11Debloat 多字符串注册表值格式无效。"))?;
            let mut units = Vec::new();
            for item in strings {
                let string = item.as_str().ok_or_else(|| {
                    AppError::new("Win11Debloat 多字符串注册表值包含非字符串数据。")
                })?;
                if string.contains('\0') {
                    return Err(AppError::new(
                        "Win11Debloat 多字符串注册表值包含无效的空字符。",
                    ));
                }
                units.extend(string.encode_utf16());
                units.push(0);
            }
            units.push(0);
            let bytes = units
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            (REG_MULTI_SZ, bytes)
        }
        _ => return Err(AppError::new("Win11Debloat 注册表值类型不受支持。")),
    };
    if bytes.len() > MAX_RESTORE_REGISTRY_VALUE_BYTES {
        return Err(AppError::new("Win11Debloat 注册表值超过 1 MiB 还原限制。"));
    }
    Ok((kind, bytes))
}

#[cfg(windows)]
fn encode_wide_string(data: &serde_json::Value) -> Result<Vec<u8>, AppError> {
    let string = data
        .as_str()
        .ok_or_else(|| AppError::new("Win11Debloat 字符串注册表值格式无效。"))?;
    if string.contains('\0') {
        return Err(AppError::new(
            "Win11Debloat 字符串注册表值包含无效的空字符。",
        ));
    }
    let mut units = string.encode_utf16().collect::<Vec<_>>();
    units.push(0);
    Ok(units.into_iter().flat_map(u16::to_le_bytes).collect())
}

#[cfg(windows)]
fn registry_error(action: &str, path: &str, code: u32) -> AppError {
    AppError::new(format!("Win11Debloat {action}：{path}（Win32 {code}）。"))
}

#[cfg(test)]
mod tests {
    use super::{
        compare_restore_snapshots, current_user_target_matches, encode_registry_value,
        is_valid_sid_string, normalize_user_name, remap_default_hive_paths,
        validate_snapshots_before_restore,
    };
    use app_core::win11_debloat_backup::{
        Win11DebloatRegistryKeySnapshot, Win11DebloatRegistryValueSnapshot,
    };

    #[test]
    fn restore_preflight_rejects_unsupported_hives_and_malformed_value_data() {
        let unsupported_hive = Win11DebloatRegistryKeySnapshot {
            path: "HKEY_CURRENT_CONFIG\\Software\\Example".to_owned(),
            exists: true,
            values: Vec::new(),
            sub_keys: Vec::new(),
        };
        assert!(validate_snapshots_before_restore(&[unsupported_hive], 0).is_err());

        let malformed_value = Win11DebloatRegistryKeySnapshot {
            path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            exists: true,
            values: vec![Win11DebloatRegistryValueSnapshot {
                name: "Count".to_owned(),
                exists: true,
                kind: Some("DWord".to_owned()),
                data: Some(serde_json::json!(u64::MAX)),
            }],
            sub_keys: Vec::new(),
        };
        assert!(validate_snapshots_before_restore(&[malformed_value], 0).is_err());
    }

    #[test]
    fn restore_target_must_match_the_logged_in_user_case_insensitively() {
        assert!(current_user_target_matches("Alice", "alice"));
        assert!(!current_user_target_matches("Alice", "Bob"));
        assert!(!current_user_target_matches(" ", "Alice"));
    }

    #[test]
    fn user_target_normalization_and_sid_validation_match_windows_identity_inputs() {
        assert_eq!(
            normalize_user_name("  DOMAIN\\  Alice\u{200b} Smith  "),
            "DOMAIN\\ Alice Smith"
        );
        assert!(is_valid_sid_string("S-1-5-21-100-200-300-1001"));
        assert!(!is_valid_sid_string("S-1-5-21-not-a-number"));
        assert!(!is_valid_sid_string("S-1-5"));
    }

    #[test]
    fn remaps_only_the_default_hive_alias_and_preserves_other_registry_roots() {
        let snapshots = vec![Win11DebloatRegistryKeySnapshot {
            path: "HKEY_USERS\\Default\\Software\\Example".to_owned(),
            exists: true,
            values: Vec::new(),
            sub_keys: vec![Win11DebloatRegistryKeySnapshot {
                path: "HKEY_USERS\\Default\\Software\\Example\\Child".to_owned(),
                exists: true,
                values: Vec::new(),
                sub_keys: Vec::new(),
            }],
        }];
        let mapped = remap_default_hive_paths(&snapshots, "AntiDefenderRestore-1")
            .expect("map default hive alias");
        assert_eq!(
            mapped[0].path,
            "HKEY_USERS\\AntiDefenderRestore-1\\Software\\Example"
        );
        assert_eq!(
            mapped[0].sub_keys[0].path,
            "HKEY_USERS\\AntiDefenderRestore-1\\Software\\Example\\Child"
        );
    }

    #[test]
    fn restore_diff_counts_key_changes_and_only_touched_value_differences() {
        let desired = vec![Win11DebloatRegistryKeySnapshot {
            path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            exists: true,
            values: vec![
                Win11DebloatRegistryValueSnapshot {
                    name: "Same".to_owned(),
                    exists: true,
                    kind: Some("DWord".to_owned()),
                    data: Some(serde_json::json!(1)),
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Change".to_owned(),
                    exists: true,
                    kind: Some("DWord".to_owned()),
                    data: Some(serde_json::json!(2)),
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Remove".to_owned(),
                    exists: false,
                    kind: None,
                    data: None,
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Create".to_owned(),
                    exists: true,
                    kind: Some("String".to_owned()),
                    data: Some(serde_json::json!("value")),
                },
            ],
            sub_keys: vec![Win11DebloatRegistryKeySnapshot {
                path: "HKEY_CURRENT_USER\\Software\\Example\\DeleteMe".to_owned(),
                exists: false,
                values: Vec::new(),
                sub_keys: Vec::new(),
            }],
        }];
        let current = vec![Win11DebloatRegistryKeySnapshot {
            path: "HKEY_CURRENT_USER\\Software\\Example".to_owned(),
            exists: true,
            values: vec![
                Win11DebloatRegistryValueSnapshot {
                    name: "same".to_owned(),
                    exists: true,
                    kind: Some("dword".to_owned()),
                    data: Some(serde_json::json!(1)),
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Change".to_owned(),
                    exists: true,
                    kind: Some("DWord".to_owned()),
                    data: Some(serde_json::json!(3)),
                },
                Win11DebloatRegistryValueSnapshot {
                    name: "Remove".to_owned(),
                    exists: true,
                    kind: Some("String".to_owned()),
                    data: Some(serde_json::json!("old")),
                },
            ],
            sub_keys: vec![Win11DebloatRegistryKeySnapshot {
                path: "HKEY_CURRENT_USER\\Software\\Example\\DeleteMe".to_owned(),
                exists: true,
                values: Vec::new(),
                sub_keys: Vec::new(),
            }],
        }];
        let diff = compare_restore_snapshots(&desired, &current);
        assert_eq!(diff.registry_keys_to_create, 0);
        assert_eq!(diff.registry_keys_to_delete, 1);
        assert_eq!(diff.values_to_set, 2);
        assert_eq!(diff.values_to_delete, 1);
        assert_eq!(diff.values_already_matching, 1);
    }

    #[test]
    fn registry_value_encoder_preserves_supported_legacy_types_case_insensitively() {
        let cases = [
            (
                "sTrInG",
                serde_json::json!("text"),
                1,
                vec![b't', 0, b'e', 0, b'x', 0, b't', 0, 0, 0],
            ),
            (
                "ExpandString",
                serde_json::json!("%TEMP%"),
                2,
                vec![b'%', 0, b'T', 0, b'E', 0, b'M', 0, b'P', 0, b'%', 0, 0, 0],
            ),
            (
                "DWORD",
                serde_json::json!(42),
                4,
                42u32.to_le_bytes().to_vec(),
            ),
            (
                "QWord",
                serde_json::json!(42),
                11,
                42u64.to_le_bytes().to_vec(),
            ),
            ("Binary", serde_json::json!([0, 255]), 3, vec![0, 255]),
            (
                "MultiString",
                serde_json::json!(["a", "b"]),
                7,
                vec![b'a', 0, 0, 0, b'b', 0, 0, 0, 0, 0],
            ),
        ];
        for (kind_name, data, expected_kind, expected_bytes) in cases {
            let value = Win11DebloatRegistryValueSnapshot {
                name: "Value".to_owned(),
                exists: true,
                kind: Some(kind_name.to_owned()),
                data: Some(data),
            };
            let (kind, bytes) = encode_registry_value(&value).expect("encode registry value");
            assert_eq!(kind.0, expected_kind);
            assert_eq!(bytes, expected_bytes);
        }
    }

    #[test]
    fn registry_value_encoder_rejects_embedded_terminators() {
        let string = Win11DebloatRegistryValueSnapshot {
            name: "Value".to_owned(),
            exists: true,
            kind: Some("String".to_owned()),
            data: Some(serde_json::json!("before\0after")),
        };
        assert!(encode_registry_value(&string).is_err());

        let multi_string = Win11DebloatRegistryValueSnapshot {
            name: "Value".to_owned(),
            exists: true,
            kind: Some("MultiString".to_owned()),
            data: Some(serde_json::json!(["before\0after"])),
        };
        assert!(encode_registry_value(&multi_string).is_err());
    }
}
