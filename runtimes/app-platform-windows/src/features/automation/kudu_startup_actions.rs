use app_core::kudu_startup::{StartupItem, StartupSource};

#[cfg(windows)]
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use std::sync::Mutex;

#[cfg(windows)]
static DISABLED_STARTUP_STORE_LOCK: Mutex<()> = Mutex::new(());

#[cfg(windows)]
#[derive(Clone, Debug, Deserialize, Serialize)]
struct DisabledStartupEntry {
    name: String,
    command: String,
    location: String,
    source: String,
    #[serde(default)]
    registry_type: u32,
    #[serde(
        default,
        rename = "missingSince",
        skip_serializing_if = "Option::is_none"
    )]
    missing_since: Option<u64>,
}

pub(super) fn set_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        set_enabled_windows(item, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = (item, enabled);
        Err("Kudu 启动项状态修改仅支持 Windows。".to_owned())
    }
}

pub(super) fn delete(item: &StartupItem) -> Result<(), String> {
    #[cfg(windows)]
    {
        delete_windows(item)
    }
    #[cfg(not(windows))]
    {
        let _ = item;
        Err("Kudu 启动项删除仅支持 Windows。".to_owned())
    }
}

#[cfg(windows)]
pub(super) fn read_disabled_store() -> Result<Vec<(String, String, String, String)>, String> {
    let _guard = DISABLED_STARTUP_STORE_LOCK
        .lock()
        .map_err(|_| "禁用启动项记录锁已损坏。".to_owned())?;
    let entries = read_disabled_entries()?;
    if entries.len() > 20_000 {
        return Err("Rust 禁用启动项记录超过 20000 项读取上限。".to_owned());
    }
    let mut output = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.name.is_empty()
            || entry.name.len() > 1024
            || entry.command.len() > 32 * 1024
            || entry.location.len() > 4096
            || entry.source.len() > 128
        {
            continue;
        }
        output.push((entry.name, entry.command, entry.location, entry.source));
    }
    Ok(output)
}

#[cfg(windows)]
pub(super) fn prune_expired_disabled_entries(live_items: &[StartupItem]) -> Result<(), String> {
    const MAX_ENTRIES: usize = 20_000;
    const MAX_BYTES: u64 = 4 * 1024 * 1024;

    let _guard = DISABLED_STARTUP_STORE_LOCK
        .lock()
        .map_err(|_| "禁用启动项记录锁已损坏。".to_owned())?;
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64;
    let mut warnings = Vec::new();

    let mut native_entries = read_disabled_entries()?;
    if native_entries.len() > MAX_ENTRIES {
        return Err(format!(
            "Rust 禁用启动项记录超过 {MAX_ENTRIES} 项清理上限。"
        ));
    }
    let mut native_changed = false;
    let mut native_kept = Vec::with_capacity(native_entries.len());
    for mut entry in native_entries.drain(..) {
        if entry.name.is_empty()
            || entry.name.len() > 1024
            || entry.command.len() > 32 * 1024
            || entry.location.len() > 4096
            || entry.source.len() > 128
        {
            native_kept.push(entry);
            continue;
        }
        let Some(source) =
            super::kudu_startup::legacy_disabled_source(&entry.source, &entry.location)
        else {
            native_kept.push(entry);
            continue;
        };
        let backed = live_items
            .iter()
            .any(|item| item.source == source && item.name.eq_ignore_ascii_case(&entry.name));
        let (missing_since, expired) =
            app_core::kudu_startup::advance_disabled_startup_missing_since(
                now_ms,
                entry.missing_since,
                backed,
                super::kudu_startup::known_missing_target(&entry.command),
            );
        if entry.missing_since != missing_since {
            entry.missing_since = missing_since;
            native_changed = true;
        }
        if expired {
            match clear_startup_approved_marker(&entry, source) {
                Ok(true) => {
                    native_changed = true;
                    continue;
                }
                Ok(false) => {}
                Err(error) => warnings.push(format!(
                    "清理 Rust 禁用启动项 {} 的 Windows 标记失败：{error}",
                    entry.name
                )),
            }
        }
        native_kept.push(entry);
    }
    if native_changed {
        write_disabled_entries(&native_kept)?;
    }

    if let Some((path, bytes)) =
        super::kudu_startup::read_legacy_disabled_file_with_path(MAX_BYTES)?
    {
        let mut value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析旧版禁用启动项文件失败：{error}"))?;
        let entries = value
            .as_array_mut()
            .ok_or_else(|| "旧版禁用启动项文件格式错误：顶层应为数组。".to_owned())?;
        if entries.len() > MAX_ENTRIES {
            return Err(format!("旧版禁用启动项记录超过 {MAX_ENTRIES} 项清理上限。"));
        }
        let original = std::mem::take(entries);
        let mut legacy_changed = false;
        let mut legacy_kept = Vec::with_capacity(original.len());
        for mut entry in original {
            let record = entry.as_object().and_then(|object| {
                Some((
                    object.get("name")?.as_str()?.to_owned(),
                    object.get("command")?.as_str()?.to_owned(),
                    object.get("location")?.as_str()?.to_owned(),
                    object.get("source")?.as_str()?.to_owned(),
                    object.get("missingSince").cloned(),
                ))
            });
            let Some((name, command, location, source_name, missing_since_value)) = record else {
                legacy_kept.push(entry);
                continue;
            };
            if name.is_empty()
                || name.len() > 1024
                || command.len() > 32 * 1024
                || location.len() > 4096
                || source_name.len() > 128
            {
                legacy_kept.push(entry);
                continue;
            }
            let Some(source) = super::kudu_startup::legacy_disabled_source(&source_name, &location)
            else {
                legacy_kept.push(entry);
                continue;
            };
            let missing_since = match missing_since_value {
                None | Some(serde_json::Value::Null) => None,
                Some(value) => match value.as_u64() {
                    Some(value) => Some(value),
                    None => {
                        warnings.push(format!(
                            "旧版禁用启动项 {name} 的 missingSince 无效，保留原记录。"
                        ));
                        legacy_kept.push(entry);
                        continue;
                    }
                },
            };
            let backed = live_items
                .iter()
                .any(|item| item.source == source && item.name.eq_ignore_ascii_case(&name));
            let (next_missing_since, expired) =
                app_core::kudu_startup::advance_disabled_startup_missing_since(
                    now_ms,
                    missing_since,
                    backed,
                    super::kudu_startup::known_missing_target(&command),
                );
            if missing_since != next_missing_since {
                legacy_changed = true;
                if let Some(next_missing_since) = next_missing_since {
                    entry["missingSince"] = serde_json::Value::from(next_missing_since);
                } else if let Some(object) = entry.as_object_mut() {
                    object.remove("missingSince");
                }
            }
            if expired {
                let marker_entry = DisabledStartupEntry {
                    name: name.clone(),
                    command: command.clone(),
                    location: location.clone(),
                    source: source_name.clone(),
                    registry_type: 0,
                    missing_since: next_missing_since,
                };
                match clear_startup_approved_marker(&marker_entry, source) {
                    Ok(true) => {
                        legacy_changed = true;
                        continue;
                    }
                    Ok(false) => {}
                    Err(error) => warnings.push(format!(
                        "清理旧版禁用启动项 {name} 的 Windows 标记失败：{error}"
                    )),
                }
            }
            legacy_kept.push(entry);
        }
        *entries = legacy_kept;
        if legacy_changed {
            write_json_file_atomically(&path, &value)?;
        }
    }

    if warnings.is_empty() {
        Ok(())
    } else {
        Err(warnings.join(" "))
    }
}

#[cfg(windows)]
fn clear_startup_approved_marker(
    entry: &DisabledStartupEntry,
    source: StartupSource,
) -> Result<bool, String> {
    let item = StartupItem {
        id: format!("{}::{}", entry.name, entry.source),
        name: entry.name.clone(),
        display_name: app_core::kudu_startup::derive_display_name(&entry.name, &entry.command),
        command: entry.command.clone(),
        location: entry.location.clone(),
        source,
        enabled: Some(false),
        publisher: app_core::kudu_startup::infer_publisher(&entry.command).to_owned(),
        impact: app_core::kudu_startup::estimate_impact(&entry.name, &entry.command),
        stale: true,
    };
    let spec = RegistrySpec::for_item(&item)?;
    if super::kudu_startup::read_approved_status(
        spec.root,
        spec.approved_view,
        spec.approved_path,
        &entry.name,
    )?
    .is_none()
    {
        return Ok(true);
    }
    delete_startup_approved(spec, &entry.name)?;
    Ok(super::kudu_startup::read_approved_status(
        spec.root,
        spec.approved_view,
        spec.approved_path,
        &entry.name,
    )?
    .is_none())
}

#[cfg(not(windows))]
pub(super) fn read_disabled_store() -> Result<Vec<(String, String, String, String)>, String> {
    Ok(Vec::new())
}

#[cfg(windows)]
fn set_enabled_windows(item: &StartupItem, enabled: bool) -> Result<(), String> {
    validate_live_item(item)?;
    if item.enabled != Some(!enabled) {
        return Err("启动项状态已变化，请重新扫描。".to_owned());
    }
    match item.source {
        StartupSource::ScheduledTask => set_scheduled_task_enabled(item, enabled),
        StartupSource::RegistryCurrentUser
        | StartupSource::RegistryLocalMachine64
        | StartupSource::RegistryLocalMachine32 => set_registry_item_enabled(item, enabled),
        StartupSource::StartupFolderUser | StartupSource::StartupFolderAllUsers => {
            Err("旧版 Kudu 不支持切换启动文件夹项目的状态；可删除该快捷方式。".to_owned())
        }
    }
}

#[cfg(windows)]
fn delete_windows(item: &StartupItem) -> Result<(), String> {
    validate_live_item(item)?;
    match item.source {
        StartupSource::ScheduledTask => delete_scheduled_task(item),
        StartupSource::RegistryCurrentUser
        | StartupSource::RegistryLocalMachine64
        | StartupSource::RegistryLocalMachine32 => delete_registry_item(item),
        StartupSource::StartupFolderUser | StartupSource::StartupFolderAllUsers => {
            delete_startup_file(item)
        }
    }
}

#[cfg(windows)]
fn validate_live_item(item: &StartupItem) -> Result<(), String> {
    let report = super::kudu_startup::scan_startup()?;
    let matches = report.items.iter().any(|current| {
        current.source == item.source
            && current.name.eq_ignore_ascii_case(&item.name)
            && current.location.eq_ignore_ascii_case(&item.location)
            && current.command == item.command
            && current.enabled == item.enabled
    });
    if matches {
        Ok(())
    } else {
        Err("启动项在扫描后已发生变化，请重新扫描再操作。".to_owned())
    }
}

#[cfg(windows)]
fn set_scheduled_task_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    let (folder_path, task_name) = split_task_path(item)?;
    let _apartment = connect_task_scheduler()?;
    let service = task_scheduler_service()?;
    let folder = unsafe { service.GetFolder(&windows::core::BSTR::from(folder_path.as_str())) }
        .map_err(|error| format!("打开计划任务目录失败：{error}"))?;
    let task = unsafe { folder.GetTask(&windows::core::BSTR::from(task_name.as_str())) }
        .map_err(|error| format!("读取计划任务失败：{error}"))?;
    let current_path = unsafe { task.Path() }
        .map_err(|error| format!("读取计划任务路径失败：{error}"))?
        .to_string();
    if !current_path.eq_ignore_ascii_case(&item.location) {
        return Err("计划任务路径已变化，请重新扫描。".to_owned());
    }
    let target = windows::Win32::Foundation::VARIANT_BOOL(if enabled { -1 } else { 0 });
    unsafe { task.SetEnabled(target) }.map_err(|error| {
        format!(
            "{}计划任务失败：{error}",
            if enabled { "启用" } else { "禁用" }
        )
    })
}

#[cfg(windows)]
fn delete_scheduled_task(item: &StartupItem) -> Result<(), String> {
    let (folder_path, task_name) = split_task_path(item)?;
    let _apartment = connect_task_scheduler()?;
    let service = task_scheduler_service()?;
    let folder = unsafe { service.GetFolder(&windows::core::BSTR::from(folder_path.as_str())) }
        .map_err(|error| format!("打开计划任务目录失败：{error}"))?;
    let task = unsafe { folder.GetTask(&windows::core::BSTR::from(task_name.as_str())) }
        .map_err(|error| format!("读取计划任务失败：{error}"))?;
    let current_path = unsafe { task.Path() }
        .map_err(|error| format!("读取计划任务路径失败：{error}"))?
        .to_string();
    if !current_path.eq_ignore_ascii_case(&item.location) {
        return Err("计划任务路径已变化，请重新扫描。".to_owned());
    }
    unsafe { folder.DeleteTask(&windows::core::BSTR::from(task_name.as_str()), 0) }
        .map_err(|error| format!("删除计划任务失败：{error}"))
}

#[cfg(windows)]
fn split_task_path(item: &StartupItem) -> Result<(String, String), String> {
    if item.location.len() > 4096
        || !item.location.starts_with('\\')
        || item.location.contains('\0')
        || item.location.contains("\\\\")
        || item.location.ends_with('\\')
    {
        return Err("计划任务路径格式无效，拒绝操作。".to_owned());
    }
    let (folder, name) = item
        .location
        .rsplit_once('\\')
        .ok_or_else(|| "计划任务路径缺少任务名称。".to_owned())?;
    if name.is_empty()
        || name.len() > 260
        || !name.eq_ignore_ascii_case(&item.name)
        || !valid_task_component(name)
        || folder
            .split('\\')
            .any(|part| !part.is_empty() && !valid_task_component(part))
        || folder.contains("\\\\")
    {
        return Err("计划任务名称与扫描结果不匹配。".to_owned());
    }
    Ok((
        if folder.is_empty() { "\\" } else { folder }.to_owned(),
        name.to_owned(),
    ))
}

#[cfg(windows)]
fn valid_task_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.len() <= 260
        && value
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, ' ' | '-' | '.' | '_' | '(' | ')'))
}

#[cfg(windows)]
fn connect_task_scheduler() -> Result<TaskSchedulerComApartment, String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化任务计划程序 COM 失败：{error}"))?;
    Ok(TaskSchedulerComApartment)
}

#[cfg(windows)]
fn task_scheduler_service() -> Result<windows::Win32::System::TaskScheduler::ITaskService, String> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("连接任务计划程序失败：{error}"))?;
    let empty = super::kudu_startup::empty_variant();
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| format!("连接本机任务计划程序失败：{error}"))?;
    Ok(service)
}

#[cfg(windows)]
struct TaskSchedulerComApartment;

#[cfg(windows)]
impl Drop for TaskSchedulerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn set_registry_item_enabled(item: &StartupItem, enabled: bool) -> Result<(), String> {
    let spec = RegistrySpec::for_item(item)?;
    let _guard = DISABLED_STARTUP_STORE_LOCK
        .lock()
        .map_err(|_| "禁用启动项记录锁已损坏。".to_owned())?;
    let mut entries = read_disabled_entries()?;
    let stored_index = entries
        .iter()
        .position(|entry| entry_matches_item(entry, item));
    let run_key = open_registry_key(spec.root, spec.run_path, spec.view, true)?
        .ok_or_else(|| "无法打开启动项注册表。".to_owned())?;
    let current = read_registry_string(run_key, &item.name)?;

    if enabled {
        let stored = stored_index
            .and_then(|index| entries.get(index))
            .cloned()
            .or(read_legacy_disabled_entry(item)?);
        let Some((command, value_type)) = stored
            .map(|entry| (entry.command, entry.registry_type))
            .or_else(|| current.clone())
        else {
            return Err("没有可恢复的启动命令记录，请先重新扫描。".to_owned());
        };
        if command != item.command {
            return Err("禁用记录中的启动命令与当前扫描结果不一致，请重新扫描。".to_owned());
        }
        if let Some((current_command, _)) = current.as_ref() {
            if current_command != &item.command {
                return Err("注册表启动命令已被修改，请重新扫描。".to_owned());
            }
        }
        write_registry_string(run_key, &item.name, &command, value_type)?;
        if let Err(error) = write_startup_approved(spec, &item.name, 2) {
            return Err(format!(
                "启动命令已恢复，但 Windows 启用标记未能更新：{error}"
            ));
        }
        entries.retain(|entry| !entry_matches_item(entry, item));
        write_disabled_entries(&entries)?;
        remove_legacy_disabled_entry(item)?;
        return Ok(());
    }

    if item.enabled != Some(true) {
        return Err("启动项当前不是已启用状态，请重新扫描。".to_owned());
    }
    let Some((command, value_type)) = current else {
        return Err("注册表启动值已不存在，请重新扫描。".to_owned());
    };
    if command != item.command {
        return Err("注册表启动命令已被修改，请重新扫描。".to_owned());
    }
    let record = disabled_entry(item, command, value_type);
    if !entries.iter().any(|entry| entry_matches_item(entry, item)) {
        entries.push(record);
        write_disabled_entries(&entries)?;
    }
    let marker_result = write_startup_approved(spec, &item.name, 3);
    let delete_result = delete_registry_value(run_key, &item.name);
    match (marker_result, delete_result) {
        (Ok(()), _) | (_, Ok(())) => Ok(()),
        (Err(marker_error), Err(delete_error)) => {
            let mut rollback = read_disabled_entries()?;
            rollback.retain(|entry| !entry_matches_item(entry, item));
            write_disabled_entries(&rollback)?;
            Err(format!(
                "禁用启动项失败；Windows 标记：{marker_error}；移除启动值：{delete_error}"
            ))
        }
    }
}

#[cfg(windows)]
fn delete_registry_item(item: &StartupItem) -> Result<(), String> {
    let spec = RegistrySpec::for_item(item)?;
    let _guard = DISABLED_STARTUP_STORE_LOCK
        .lock()
        .map_err(|_| "禁用启动项记录锁已损坏。".to_owned())?;
    let mut entries = read_disabled_entries()?;
    if let Some(key) = open_registry_key(spec.root, spec.run_path, spec.view, false)? {
        if let Some((command, _)) = read_registry_string(key, &item.name)? {
            if command != item.command {
                return Err("注册表启动命令已被修改，请重新扫描。".to_owned());
            }
            delete_registry_value(key, &item.name)?;
        }
    }
    delete_startup_approved(spec, &item.name)?;
    entries.retain(|entry| !entry_matches_item(entry, item));
    write_disabled_entries(&entries)?;
    remove_legacy_disabled_entry(item)
}

#[cfg(windows)]
fn delete_startup_file(item: &StartupItem) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    use std::path::PathBuf;

    if item.name.is_empty() || item.name.chars().any(|ch| matches!(ch, '\\' | '/' | '\0')) {
        return Err("启动文件名称无效，拒绝删除。".to_owned());
    }
    let variable = match item.source {
        StartupSource::StartupFolderUser => "APPDATA",
        StartupSource::StartupFolderAllUsers => {
            return Err("旧版 Kudu 不提供删除公共启动文件夹项目的操作。".to_owned());
        }
        _ => return Err("启动文件夹来源无效。".to_owned()),
    };
    let base = std::env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("未设置 {variable}，无法验证启动文件夹路径。"))?
        .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    reject_reparse_ancestors(&base)?;
    let expected_location = base.to_string_lossy();
    if !item.location.eq_ignore_ascii_case(&expected_location) {
        return Err("启动文件夹位置已变化，请重新扫描。".to_owned());
    }
    let path = base.join(&item.name);
    if path.to_string_lossy() != item.command {
        return Err("启动文件路径与扫描结果不匹配，拒绝删除。".to_owned());
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("读取启动文件失败：{error}")),
    };
    if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 {
        return Err("启动项已变为链接或重解析点，拒绝删除。".to_owned());
    }
    std::fs::remove_file(&path).map_err(|error| format!("删除启动文件失败：{error}"))
}

#[cfg(windows)]
#[derive(Clone, Copy)]
struct RegistrySpec {
    root: windows::Win32::System::Registry::HKEY,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
    approved_view: windows::Win32::System::Registry::REG_SAM_FLAGS,
    run_path: &'static str,
    approved_path: &'static str,
}

#[cfg(windows)]
impl RegistrySpec {
    fn for_item(item: &StartupItem) -> Result<Self, String> {
        use windows::Win32::System::Registry::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        };
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        const APPROVED: &str =
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        let (spec, canonical_location) = match item.source {
            StartupSource::RegistryCurrentUser => (
                Self {
                    root: HKEY_CURRENT_USER,
                    view: KEY_WOW64_64KEY,
                    approved_view: KEY_WOW64_64KEY,
                    run_path: RUN,
                    approved_path: APPROVED,
                },
                r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
            ),
            StartupSource::RegistryLocalMachine64 => (
                Self {
                    root: HKEY_LOCAL_MACHINE,
                    view: KEY_WOW64_64KEY,
                    approved_view: KEY_WOW64_64KEY,
                    run_path: RUN,
                    approved_path: APPROVED,
                },
                r"HKLM64\Software\Microsoft\Windows\CurrentVersion\Run",
            ),
            StartupSource::RegistryLocalMachine32 => (
                Self {
                    root: HKEY_LOCAL_MACHINE,
                    view: KEY_WOW64_32KEY,
                    approved_view: KEY_WOW64_64KEY,
                    run_path: RUN,
                    approved_path: APPROVED,
                },
                r"HKLM32\Software\Microsoft\Windows\CurrentVersion\Run",
            ),
            _ => return Err("该启动项不是受支持的注册表启动项。".to_owned()),
        };
        let legacy_location_matches = match item.source {
            StartupSource::RegistryCurrentUser => item
                .location
                .eq_ignore_ascii_case(r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
            StartupSource::RegistryLocalMachine64 => item
                .location
                .eq_ignore_ascii_case(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
            StartupSource::RegistryLocalMachine32 => item.location.eq_ignore_ascii_case(
                r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
            ),
            _ => false,
        };
        if !item.location.eq_ignore_ascii_case(canonical_location) && !legacy_location_matches {
            return Err("注册表启动项位置不在允许范围内，拒绝操作。".to_owned());
        }
        Ok(spec)
    }
}

#[cfg(windows)]
fn open_registry_key(
    root: windows::Win32::System::Registry::HKEY,
    path: &str,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
    create: bool,
) -> Result<Option<windows::Win32::System::Registry::HKEY>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegOpenKeyExW, HKEY, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
    };
    let path_wide = wide(path);
    let mut key = HKEY::default();
    let status = if create {
        unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR::from_raw(path_wide.as_ptr()),
                0,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_SET_VALUE | view,
                None,
                &mut key,
                None,
            )
        }
    } else {
        unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(path_wide.as_ptr()),
                0,
                KEY_READ | KEY_SET_VALUE | view,
                &mut key,
            )
        }
    };
    if status.0 == 0 {
        Ok(Some(key))
    } else if (status == ERROR_FILE_NOT_FOUND || status.0 == 3) && !create {
        Ok(None)
    } else {
        Err(format!("打开注册表启动项失败：Win32 {}。", status.0))
    }
}

#[cfg(windows)]
fn read_registry_string(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<Option<(String, u32)>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA};
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };
    let name_wide = wide(name);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status.0 != 0 && status != ERROR_MORE_DATA {
        return Err(format!("读取注册表启动值失败：Win32 {}。", status.0));
    }
    if size > 64 * 1024 || size % 2 != 0 {
        return Err("注册表启动值长度无效，拒绝操作。".to_owned());
    }
    if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
        return Err("注册表启动值类型不是字符串，拒绝操作。".to_owned());
    }
    let mut bytes = vec![0u8; size as usize];
    let mut actual_size = size;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut actual_size),
        )
    };
    if status.0 != 0 || actual_size as usize > bytes.len() || actual_size % 2 != 0 {
        return Err(format!("重新读取注册表启动值失败：Win32 {}。", status.0));
    }
    let units = bytes[..actual_size as usize]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect::<Vec<_>>();
    Ok(Some((String::from_utf16_lossy(&units), value_type.0)))
}

#[cfg(windows)]
fn write_registry_string(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
    value: &str,
    value_type: u32,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegSetValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE};
    if value.len() > 32 * 1024 || value.contains('\0') {
        return Err("启动命令超过长度上限或包含无效字符。".to_owned());
    }
    let value_type = match value_type {
        value if value == REG_EXPAND_SZ.0 => REG_EXPAND_SZ,
        value if value == REG_SZ.0 || value == 0 => REG_SZ,
        _ => return Err("启动命令记录中的注册表类型不受支持。".to_owned()),
    };
    let name_wide = wide(name);
    let data_wide = wide(value);
    let data_bytes =
        unsafe { std::slice::from_raw_parts(data_wide.as_ptr().cast::<u8>(), data_wide.len() * 2) };
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            0,
            REG_VALUE_TYPE(value_type.0),
            Some(data_bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("写入注册表启动值失败：Win32 {}。", status.0))
    }
}

#[cfg(windows)]
fn delete_registry_value(
    key: windows::Win32::System::Registry::HKEY,
    name: &str,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteValueW;
    let name_wide = wide(name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name_wide.as_ptr())) };
    if status.0 == 0 || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!("删除注册表启动值失败：Win32 {}。", status.0))
    }
}

#[cfg(windows)]
fn write_startup_approved(spec: RegistrySpec, name: &str, state: u8) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegSetValueExW, REG_BINARY};
    let key = open_registry_key(spec.root, spec.approved_path, spec.approved_view, true)?
        .ok_or_else(|| "无法打开 Windows 启动状态注册表。".to_owned())?;
    let name_wide = wide(name);
    let mut data = [0u8; 12];
    data[0] = state;
    let status = unsafe {
        RegSetValueExW(
            key,
            PCWSTR::from_raw(name_wide.as_ptr()),
            0,
            REG_BINARY,
            Some(&data),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!(
            "写入 Windows 启动状态标记失败：Win32 {}。",
            status.0
        ))
    }
}

#[cfg(windows)]
fn delete_startup_approved(spec: RegistrySpec, name: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteValueW;
    let key = match open_registry_key(spec.root, spec.approved_path, spec.approved_view, false) {
        Ok(Some(key)) => key,
        Ok(None) => return Ok(()),
        Err(error) => return Err(error),
    };
    let name_wide = wide(name);
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(name_wide.as_ptr())) };
    if status.0 == 0 || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(format!(
            "清除 Windows 启动状态标记失败：Win32 {}。",
            status.0
        ))
    }
}

#[cfg(windows)]
fn disabled_entry(item: &StartupItem, command: String, registry_type: u32) -> DisabledStartupEntry {
    DisabledStartupEntry {
        name: item.name.clone(),
        command,
        location: legacy_location(item.source).to_owned(),
        source: legacy_source(item.source).to_owned(),
        registry_type,
        missing_since: None,
    }
}

#[cfg(windows)]
fn entry_matches_item(entry: &DisabledStartupEntry, item: &StartupItem) -> bool {
    entry.name.eq_ignore_ascii_case(&item.name)
        && entry
            .source
            .eq_ignore_ascii_case(legacy_source(item.source))
        && (entry.location.eq_ignore_ascii_case(&item.location)
            || entry
                .location
                .eq_ignore_ascii_case(legacy_location(item.source)))
}

#[cfg(windows)]
fn legacy_source(source: StartupSource) -> &'static str {
    match source {
        StartupSource::RegistryCurrentUser => "registry-hkcu",
        StartupSource::RegistryLocalMachine64 | StartupSource::RegistryLocalMachine32 => {
            "registry-hklm"
        }
        _ => "",
    }
}

#[cfg(windows)]
fn legacy_location(source: StartupSource) -> &'static str {
    match source {
        StartupSource::RegistryCurrentUser => r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        StartupSource::RegistryLocalMachine64 => {
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
        }
        StartupSource::RegistryLocalMachine32 => {
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
        }
        _ => "",
    }
}

#[cfg(windows)]
fn disabled_store_path() -> Result<std::path::PathBuf, String> {
    use std::path::PathBuf;
    let root = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 LOCALAPPDATA，无法保存禁用启动项恢复记录。".to_owned())?;
    if !root.is_absolute() {
        return Err("LOCALAPPDATA 不是绝对路径，拒绝保存禁用启动项恢复记录。".to_owned());
    }
    Ok(root
        .join("AntiDefender")
        .join("kudu")
        .join("disabled-startups.json"))
}

#[cfg(windows)]
fn read_disabled_entries() -> Result<Vec<DisabledStartupEntry>, String> {
    let path = disabled_store_path()?;
    reject_reparse_ancestors(&path)?;
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取禁用启动项记录失败：{error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > 4 * 1024 * 1024
    {
        return Err("禁用启动项记录不是受支持的普通文件或超过 4 MiB 上限。".to_owned());
    }
    let bytes = std::fs::read(&path).map_err(|error| format!("读取禁用启动项记录失败：{error}"))?;
    serde_json::from_slice(&bytes).map_err(|error| format!("解析禁用启动项记录失败：{error}"))
}

#[cfg(windows)]
fn write_disabled_entries(entries: &[DisabledStartupEntry]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let path = disabled_store_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "禁用启动项记录目录无效。".to_owned())?;
    ensure_directory_chain(parent)?;
    reject_reparse_ancestors(&path)?;
    let temporary = temporary_sibling(&path)?;
    let bytes = serde_json::to_vec_pretty(entries)
        .map_err(|error| format!("序列化禁用启动项记录失败：{error}"))?;
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)
            .map_err(|error| format!("创建禁用启动项临时记录失败：{error}"))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("写入禁用启动项临时记录失败：{error}"))?;
    }
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let destination = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let flags = MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH;
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(destination.as_ptr()),
            flags,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&temporary);
        let error = unsafe { windows::Win32::Foundation::GetLastError() };
        Err(format!(
            "替换禁用启动项记录失败：Windows 错误 {}。",
            error.0
        ))
    }
}

#[cfg(windows)]
fn remove_legacy_disabled_entry(item: &StartupItem) -> Result<(), String> {
    use std::path::PathBuf;
    let app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法更新旧版禁用启动项记录。".to_owned())?;
    for directory in [
        app_data.join("Kudu"),
        app_data.join("Kudu").join("Kudu-Dev"),
        app_data.join("Kudu-Dev"),
    ] {
        let path = directory.join("disabled-startups.json");
        reject_reparse_ancestors(&path)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("读取旧版启动项记录失败：{error}")),
        };
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > 4 * 1024 * 1024
        {
            return Err("旧版禁用启动项记录不是受支持的普通文件或超过 4 MiB 上限。".to_owned());
        }
        let bytes =
            std::fs::read(&path).map_err(|error| format!("读取旧版启动项记录失败：{error}"))?;
        let mut entries: Vec<DisabledStartupEntry> = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析旧版启动项记录失败：{error}"))?;
        let previous = entries.len();
        entries.retain(|entry| !entry_matches_item(entry, item));
        if entries.len() != previous {
            write_json_file_atomically(&path, &entries)?;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn read_legacy_disabled_entry(item: &StartupItem) -> Result<Option<DisabledStartupEntry>, String> {
    use std::path::PathBuf;
    let Some(app_data) = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
    else {
        return Ok(None);
    };
    for directory in [
        app_data.join("Kudu"),
        app_data.join("Kudu").join("Kudu-Dev"),
        app_data.join("Kudu-Dev"),
    ] {
        let path = directory.join("disabled-startups.json");
        reject_reparse_ancestors(&path)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("读取旧版启动项记录失败：{error}")),
        };
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.len() > 4 * 1024 * 1024
        {
            return Err("旧版禁用启动项记录不是受支持的普通文件或超过 4 MiB 上限。".to_owned());
        }
        let bytes =
            std::fs::read(&path).map_err(|error| format!("读取旧版启动项记录失败：{error}"))?;
        let entries: Vec<DisabledStartupEntry> = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析旧版启动项记录失败：{error}"))?;
        if entries.len() > 20_000 {
            return Err("旧版禁用启动项记录超过 20000 项读取上限。".to_owned());
        }
        if let Some(entry) = entries
            .into_iter()
            .find(|entry| entry_matches_item(entry, item))
        {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

#[cfg(windows)]
fn write_json_file_atomically<T: Serialize>(
    path: &std::path::Path,
    value: &T,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    path.parent()
        .ok_or_else(|| "旧版记录目录无效。".to_owned())?;
    reject_reparse_ancestors(path)?;
    let temporary = temporary_sibling(path)?;
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| format!("序列化旧版启动项记录失败：{error}"))?;
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)
            .map_err(|error| format!("创建旧版启动项临时记录失败：{error}"))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("写入旧版启动项临时记录失败：{error}"))?;
    }
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let destination = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&temporary);
        let error = unsafe { windows::Win32::Foundation::GetLastError() };
        Err(format!(
            "替换旧版启动项记录失败：Windows 错误 {}。",
            error.0
        ))
    }
}

#[cfg(windows)]
fn temporary_sibling(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "记录文件目录无效。".to_owned())?;
    let name = path
        .file_name()
        .ok_or_else(|| "记录文件名无效。".to_owned())?
        .to_string_lossy();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    Ok(parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), nonce)))
}

#[cfg(windows)]
fn ensure_directory_chain(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let mut current = std::path::PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if !metadata.is_dir()
                    || metadata.file_type().is_symlink()
                    || metadata.file_attributes() & 0x400 != 0
                {
                    return Err("禁用启动项记录路径包含重解析点或非目录，拒绝写入。".to_owned());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&current)
                    .map_err(|error| format!("创建启动项记录目录失败：{error}"))?;
            }
            Err(error) => return Err(format!("检查启动项记录目录失败：{error}")),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn reject_reparse_ancestors(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::fs::MetadataExt;
    let mut current = std::path::PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata)
                if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 =>
            {
                return Err(format!(
                    "路径 {} 包含链接或重解析点，拒绝操作。",
                    current.display()
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("检查路径 {} 失败：{error}", current.display())),
        }
    }
    Ok(())
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn item(source: StartupSource, location: &str, name: &str) -> StartupItem {
        StartupItem {
            id: "test".to_owned(),
            name: name.to_owned(),
            display_name: name.to_owned(),
            command: r"C:\Apps\sample.exe".to_owned(),
            location: location.to_owned(),
            source,
            enabled: Some(true),
            publisher: String::new(),
            impact: app_core::kudu_startup::StartupImpact::Low,
            stale: false,
        }
    }

    #[test]
    fn registry_actions_accept_only_scanned_run_locations() {
        assert!(RegistrySpec::for_item(&item(
            StartupSource::RegistryCurrentUser,
            r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run",
            "sample"
        ))
        .is_ok());
        assert!(RegistrySpec::for_item(&item(
            StartupSource::RegistryLocalMachine32,
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
            "sample"
        ))
        .is_ok());
        assert!(RegistrySpec::for_item(&item(
            StartupSource::RegistryLocalMachine64,
            r"HKLM64\Software\Microsoft\Windows\CurrentVersion\Run",
            "sample"
        ))
        .is_ok());
        assert!(RegistrySpec::for_item(&item(
            StartupSource::RegistryCurrentUser,
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce",
            "sample"
        ))
        .is_err());
    }

    #[test]
    fn scheduled_task_path_requires_matching_leaf_name() {
        let mut task = item(StartupSource::ScheduledTask, r"\Vendor\Updater", "Updater");
        assert_eq!(
            split_task_path(&task).unwrap(),
            (r"\Vendor".to_owned(), "Updater".to_owned())
        );
        task.name = "Other".to_owned();
        assert!(split_task_path(&task).is_err());
        task.name = "Updater".to_owned();
        task.location = r"\Vendor\..\Updater".to_owned();
        assert!(split_task_path(&task).is_err());
        task.location = r"\Vendor\\Updater".to_owned();
        assert!(split_task_path(&task).is_err());
    }

    #[test]
    fn legacy_disabled_record_preserves_expiration_and_registry_type() {
        let json = r#"[{"name":"sample","command":"C:\\Apps\\sample.exe","location":"HKCU\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run","source":"registry-hkcu","missingSince":12345}]"#;
        let entries: Vec<DisabledStartupEntry> = serde_json::from_str(json).unwrap();
        assert_eq!(entries[0].missing_since, Some(12345));
        assert_eq!(entries[0].registry_type, 0);
        let value = serde_json::to_value(&entries[0]).unwrap();
        assert_eq!(value["missingSince"], 12345);
        assert_eq!(value["registry_type"], 0);
    }
}
