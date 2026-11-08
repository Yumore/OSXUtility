use app_core::kudu_startup::{
    derive_display_name, estimate_impact, infer_publisher, KuduStartupProvider, StartupBootTrace,
    StartupItem, StartupScanReport, StartupSource,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduStartup;

impl KuduStartupProvider for WindowsKuduStartup {
    fn scan(&self) -> Result<StartupScanReport, String> {
        #[cfg(windows)]
        {
            scan_startup()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 启动项扫描仅支持 Windows。".to_owned())
        }
    }

    fn boot_trace(&self) -> Result<StartupBootTrace, String> {
        #[cfg(windows)]
        {
            super::kudu_boot_trace::read_boot_trace()
        }
        #[cfg(not(windows))]
        {
            Ok(StartupBootTrace::default())
        }
    }

    fn set_enabled(&self, item: &StartupItem, enabled: bool) -> Result<(), String> {
        super::kudu_startup_actions::set_enabled(item, enabled)
    }

    fn delete(&self, item: &StartupItem) -> Result<(), String> {
        super::kudu_startup_actions::delete(item)
    }
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
struct TaskSchedulerComApartment;

#[cfg(windows)]
impl Drop for TaskSchedulerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
pub(super) fn empty_variant() -> windows::Win32::System::Com::VARIANT {
    unsafe { std::mem::zeroed() }
}

#[cfg(windows)]
fn index_variant(index: i32) -> windows::Win32::System::Com::VARIANT {
    use windows::Win32::System::Com::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: std::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { lVal: index },
            }),
        },
    }
}

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

#[cfg(windows)]
pub(super) fn scan_startup() -> Result<StartupScanReport, String> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let mut report = StartupScanReport::default();
    for (root, view, source, location) in [
        (
            HKEY_CURRENT_USER,
            KEY_WOW64_64KEY,
            StartupSource::RegistryCurrentUser,
            "HKCU64",
        ),
        (
            HKEY_LOCAL_MACHINE,
            KEY_WOW64_64KEY,
            StartupSource::RegistryLocalMachine64,
            "HKLM64",
        ),
        (
            HKEY_LOCAL_MACHINE,
            KEY_WOW64_32KEY,
            StartupSource::RegistryLocalMachine32,
            "HKLM32",
        ),
    ] {
        if let Err(error) = scan_run_key(root, view, RUN, source, location, &mut report) {
            report.truncated = true;
            report.warnings.push(error);
        }
    }
    for (variable, source) in [
        ("APPDATA", StartupSource::StartupFolderUser),
        ("ProgramData", StartupSource::StartupFolderAllUsers),
    ] {
        if let Err(error) = scan_startup_folder(variable, source, &mut report) {
            report.truncated = true;
            report.warnings.push(error);
        }
    }
    if let Err(error) = scan_scheduled_logon_tasks(&mut report) {
        report.truncated = true;
        report.warnings.push(error);
    }
    if let Err(error) = super::kudu_startup_actions::prune_expired_disabled_entries(&report.items) {
        report.truncated = true;
        report.warnings.push(error);
    }
    if let Err(error) = merge_legacy_disabled_entries(&mut report) {
        report.truncated = true;
        report.warnings.push(error);
    }
    if let Err(error) = merge_native_disabled_entries(&mut report) {
        report.truncated = true;
        report.warnings.push(error);
    }
    report.items.sort_by(|left, right| {
        left.display_name
            .to_lowercase()
            .cmp(&right.display_name.to_lowercase())
    });
    Ok(report)
}

#[cfg(windows)]
fn merge_native_disabled_entries(report: &mut StartupScanReport) -> Result<(), String> {
    for (name, command, location, source_name) in
        super::kudu_startup_actions::read_disabled_store()?
    {
        let Some(source) = legacy_disabled_source(&source_name, &location) else {
            report.truncated = true;
            report.warnings.push(format!(
                "Rust 禁用启动项 {name} 的来源或位置不受支持，已跳过。"
            ));
            continue;
        };
        if name.is_empty() || name.len() > 1024 || command.len() > 32 * 1024 {
            report.truncated = true;
            report
                .warnings
                .push(format!("Rust 禁用启动项 {name} 超出字段长度限制，已跳过。"));
            continue;
        }
        let stale = known_missing_target(&command);
        if let Some(existing) = report
            .items
            .iter_mut()
            .find(|item| item.name.eq_ignore_ascii_case(&name) && item.source == source)
        {
            if existing.enabled != Some(true) {
                existing.enabled = Some(false);
            }
            existing.stale |= stale;
            continue;
        }
        report
            .items
            .push(build_item(name, command, location, source, Some(false)));
        if let Some(item) = report.items.last_mut() {
            item.stale = stale;
        }
    }
    Ok(())
}

#[cfg(windows)]
fn merge_legacy_disabled_entries(report: &mut StartupScanReport) -> Result<(), String> {
    const MAX_BYTES: u64 = 4 * 1024 * 1024;
    const MAX_ENTRIES: usize = 20_000;
    let Some(bytes) = read_legacy_disabled_file(MAX_BYTES)? else {
        return Ok(());
    };
    let entries: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("解析旧版禁用启动项文件失败：{error}"))?;
    let Some(entries) = entries.as_array() else {
        return Err("旧版禁用启动项文件格式错误：顶层应为数组。".to_owned());
    };
    if entries.len() > MAX_ENTRIES {
        report.truncated = true;
        report.warnings.push(format!(
            "旧版禁用启动项有 {} 条，超过 {MAX_ENTRIES} 项读取上限。",
            entries.len()
        ));
    }
    for (index, entry) in entries.iter().take(MAX_ENTRIES).enumerate() {
        let Some(name) = entry.get("name").and_then(serde_json::Value::as_str) else {
            report.truncated = true;
            report
                .warnings
                .push(format!("旧版禁用启动项 #{index} 缺少名称，已跳过。"));
            continue;
        };
        let Some(command) = entry.get("command").and_then(serde_json::Value::as_str) else {
            report.truncated = true;
            report
                .warnings
                .push(format!("旧版禁用启动项 {name} 缺少命令，已跳过。"));
            continue;
        };
        let Some(location) = entry.get("location").and_then(serde_json::Value::as_str) else {
            report.truncated = true;
            report
                .warnings
                .push(format!("旧版禁用启动项 {name} 缺少位置，已跳过。"));
            continue;
        };
        let Some(source_name) = entry.get("source").and_then(serde_json::Value::as_str) else {
            report.truncated = true;
            report
                .warnings
                .push(format!("旧版禁用启动项 {name} 缺少来源，已跳过。"));
            continue;
        };
        if name.is_empty()
            || name.len() > 1024
            || command.len() > 32 * 1024
            || location.len() > 4096
        {
            report.truncated = true;
            report
                .warnings
                .push(format!("旧版禁用启动项 {name} 超出字段长度限制，已跳过。"));
            continue;
        }
        let Some(source) = legacy_disabled_source(source_name, location) else {
            report.truncated = true;
            report.warnings.push(format!(
                "旧版禁用启动项 {name} 的来源或位置不受支持，已跳过。"
            ));
            continue;
        };
        let stale = known_missing_target(command);
        if let Some(existing) = report
            .items
            .iter_mut()
            .find(|item| item.name.eq_ignore_ascii_case(name) && item.source == source)
        {
            if existing.enabled != Some(true) {
                existing.enabled = Some(false);
            }
            existing.stale |= stale;
            continue;
        }
        report.items.push(build_item(
            name.to_owned(),
            command.to_owned(),
            location.to_owned(),
            source,
            Some(false),
        ));
        if let Some(item) = report.items.last_mut() {
            item.stale = stale;
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn read_legacy_disabled_file_with_path(
    max_bytes: u64,
) -> Result<Option<(std::path::PathBuf, Vec<u8>)>, String> {
    use std::path::PathBuf;

    let app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|profile| profile.join("AppData").join("Roaming"))
        })
        .ok_or_else(|| "无法定位 Kudu 用户数据目录以读取旧版禁用启动项。".to_owned())?;
    for directory in [
        app_data.join("Kudu"),
        app_data.join("Kudu").join("Kudu-Dev"),
        app_data.join("Kudu-Dev"),
    ] {
        let path = directory.join("disabled-startups.json");
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "读取旧版禁用启动项文件 {} 失败：{error}",
                    path.display()
                ));
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!(
                "旧版禁用启动项文件 {} 不是普通文件。",
                path.display()
            ));
        }
        if metadata.len() > max_bytes {
            return Err(format!(
                "旧版禁用启动项文件超过 {} MiB 上限。",
                max_bytes / (1024 * 1024)
            ));
        }
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("读取旧版禁用启动项文件 {} 失败：{error}", path.display()))?;
        return Ok(Some((path, bytes)));
    }
    Ok(None)
}

#[cfg(windows)]
fn read_legacy_disabled_file(max_bytes: u64) -> Result<Option<Vec<u8>>, String> {
    read_legacy_disabled_file_with_path(max_bytes).map(|entry| entry.map(|(_, bytes)| bytes))
}

#[cfg(windows)]
pub(super) fn legacy_disabled_source(source: &str, location: &str) -> Option<StartupSource> {
    const HKCU_RUN: &str = r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    const HKLM_RUN: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    const HKLM32_RUN: &str = r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    if source.eq_ignore_ascii_case("registry-hkcu") && location.eq_ignore_ascii_case(HKCU_RUN) {
        return Some(StartupSource::RegistryCurrentUser);
    }
    if source.eq_ignore_ascii_case("registry-hklm") {
        if location.eq_ignore_ascii_case(HKLM_RUN) {
            return Some(StartupSource::RegistryLocalMachine64);
        }
        if location.eq_ignore_ascii_case(HKLM32_RUN) {
            return Some(StartupSource::RegistryLocalMachine32);
        }
    }
    None
}

#[cfg(windows)]
fn open_registry_key(
    root: windows::Win32::System::Registry::HKEY,
    path: &str,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<Option<RegistryKey>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegOpenKeyExW, HKEY, KEY_READ};
    let wide = path.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut key = HKEY::default();
    let status =
        unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), 0, KEY_READ | view, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "读取启动项注册表 {path} 失败：Win32 {}。",
            status.0
        ));
    }
    Ok(Some(RegistryKey(key)))
}

#[cfg(windows)]
fn scan_run_key(
    root: windows::Win32::System::Registry::HKEY,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
    path: &str,
    source: StartupSource,
    hive_view: &str,
    report: &mut StartupScanReport,
) -> Result<(), String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{RegEnumValueW, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ};
    let Some(key) = open_registry_key(root, path, view)? else {
        return Ok(());
    };
    let mut name = vec![0u16; 16_384];
    let mut data = vec![0u8; 64 * 1024];
    for index in 0..=4096u32 {
        let mut name_length = name.len() as u32;
        let mut data_length = data.len() as u32;
        let mut value_type = 0u32;
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                PWSTR(name.as_mut_ptr()),
                &mut name_length,
                None,
                Some(&mut value_type),
                Some(data.as_mut_ptr()),
                Some(&mut data_length),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            return Ok(());
        }
        if status == ERROR_MORE_DATA {
            report.truncated = true;
            report
                .warnings
                .push(format!("{hive_view}\\{path} 的启动项值超过读取上限。"));
            continue;
        }
        if status.0 != 0 {
            return Err(format!(
                "枚举 {hive_view}\\{path} 失败：Win32 {}。",
                status.0
            ));
        }
        if index == 4096 {
            report.truncated = true;
            report
                .warnings
                .push(format!("{hive_view}\\{path} 超过 4096 条启动项上限。"));
            return Ok(());
        }
        if value_type != REG_SZ.0 && value_type != REG_EXPAND_SZ.0 {
            continue;
        }
        if name_length as usize > name.len()
            || data_length as usize > data.len()
            || data_length % 2 != 0
        {
            report.truncated = true;
            continue;
        }
        let value_name = String::from_utf16_lossy(&name[..name_length as usize]);
        let units = data[..data_length as usize]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        let end = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        let command = String::from_utf16_lossy(&units[..end]);
        if value_name.is_empty() || command.is_empty() {
            continue;
        }
        let approved_view = if source == StartupSource::RegistryLocalMachine32 {
            KEY_WOW64_64KEY
        } else {
            view
        };
        let approved = match read_approved_status(
            root,
            approved_view,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            &value_name,
        ) {
            Ok(value) => Some(value.unwrap_or(true)),
            Err(error) => {
                report.truncated = true;
                report.warnings.push(error);
                None
            }
        };
        let location = format!("{hive_view}\\{path}");
        report
            .items
            .push(build_item(value_name, command, location, source, approved));
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn read_approved_status(
    root: windows::Win32::System::Registry::HKEY,
    view: windows::Win32::System::Registry::REG_SAM_FLAGS,
    path: &str,
    name: &str,
) -> Result<Option<bool>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_BINARY, REG_VALUE_TYPE};
    let Some(key) = open_registry_key(root, path, view)? else {
        return Ok(None);
    };
    let wide = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut bytes = [0u8; 64];
    let mut length = bytes.len() as u32;
    let mut value_type = REG_VALUE_TYPE::default();
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!(
            "读取 StartupApproved 标记 {name} 失败：Win32 {}。",
            status.0
        ));
    }
    if length == 0 || length > bytes.len() as u32 || value_type != REG_BINARY {
        return Err(format!("StartupApproved 标记 {name} 格式无效。"));
    }
    match bytes[0] {
        2 => Ok(Some(true)),
        3 | 6 => Ok(Some(false)),
        _ => Err(format!("StartupApproved 标记 {name} 状态未知。")),
    }
}

#[cfg(windows)]
fn scan_startup_folder(
    variable: &str,
    source: StartupSource,
    report: &mut StartupScanReport,
) -> Result<(), String> {
    let base = std::env::var_os(variable)
        .ok_or_else(|| format!("未设置 {variable}，无法扫描启动目录。"))?;
    let directory =
        std::path::PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    let directory_metadata = match std::fs::symlink_metadata(&directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "读取启动目录 {} 失败：{error}",
                directory.display()
            ));
        }
    };
    if directory_metadata.file_type().is_symlink() || !directory_metadata.is_dir() {
        return Err(format!("启动目录 {} 是链接，已跳过。", directory.display()));
    }
    let mut count = 0usize;
    for item in std::fs::read_dir(&directory).map_err(|error| error.to_string())? {
        count += 1;
        if count > 4096 {
            report.truncated = true;
            report
                .warnings
                .push(format!("启动目录 {} 超过 4096 项。", directory.display()));
            break;
        }
        let item = item.map_err(|error| error.to_string())?;
        let path = item.path();
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let command = path.to_string_lossy().into_owned();
        let approved = if source == StartupSource::StartupFolderUser {
            read_approved_status(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                windows::Win32::System::Registry::KEY_WOW64_64KEY,
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
                &name,
            )
        } else {
            Ok(None)
        };
        let enabled = match approved {
            Ok(value) => Some(value.unwrap_or(true)),
            Err(error) => {
                report.truncated = true;
                report.warnings.push(error);
                None
            }
        };
        let mut entry = build_item(
            name,
            command.clone(),
            directory.to_string_lossy().into_owned(),
            source,
            enabled,
        );
        entry.stale = if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            read_shortcut_target(&path).is_some_and(|target| known_missing_target(&target))
        } else {
            known_missing_target(&command)
        };
        report.items.push(entry);
    }
    Ok(())
}

#[cfg(windows)]
fn read_shortcut_target(path: &std::path::Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{ComInterface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let _apartment = TaskSchedulerComApartment;
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    unsafe { persist.Load(PCWSTR::from_raw(wide.as_ptr()), STGM_READ) }.ok()?;
    let mut target = vec![0u16; 32_768];
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0) }.ok()?;
    let end = target
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(target.len());
    let value = String::from_utf16_lossy(&target[..end]);
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(windows)]
fn build_item(
    name: String,
    command: String,
    location: String,
    source: StartupSource,
    enabled: Option<bool>,
) -> StartupItem {
    let display_name = if matches!(
        source,
        StartupSource::StartupFolderUser | StartupSource::StartupFolderAllUsers
    ) {
        std::path::Path::new(&name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or(&name)
            .to_owned()
    } else {
        derive_display_name(&name, &command)
    };
    let publisher = infer_publisher(&command).to_owned();
    let impact = estimate_impact(&name, &command);
    let stale = known_missing_target(&command);
    let id = format!("{source:?}|{location}|{name}");
    StartupItem {
        id,
        name,
        display_name,
        command,
        location,
        source,
        enabled,
        publisher,
        impact,
        stale,
    }
}

#[cfg(windows)]
fn scan_scheduled_logon_tasks(report: &mut StartupScanReport) -> Result<(), String> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| format!("初始化任务计划程序 COM 失败：{error}"))?;
    let _apartment = TaskSchedulerComApartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| format!("连接任务计划程序失败：{error}"))?;
    let empty = empty_variant();
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| format!("连接本机任务计划程序失败：{error}"))?;
    let root = unsafe { service.GetFolder(&BSTR::from("\\")) }
        .map_err(|error| format!("读取任务计划程序根目录失败：{error}"))?;
    let mut visited = 0usize;
    scan_task_folder_for_startup(&root, report, &mut visited, 0)
}

#[cfg(windows)]
fn scan_task_folder_for_startup(
    folder: &windows::Win32::System::TaskScheduler::ITaskFolder,
    report: &mut StartupScanReport,
    visited: &mut usize,
    depth: usize,
) -> Result<(), String> {
    use windows::core::{ComInterface, BSTR};
    use windows::Win32::System::TaskScheduler::{
        IExecAction, TASK_ACTION_EXEC, TASK_ENUM_HIDDEN, TASK_TRIGGER_LOGON,
    };

    if depth > 32 {
        return Err("计划任务目录嵌套超过 32 层，扫描已停止。".to_owned());
    }
    let tasks = unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| format!("读取计划任务失败：{error}"))?;
    let task_count =
        unsafe { tasks.Count() }.map_err(|error| format!("读取计划任务数量失败：{error}"))?;
    if task_count > 100_000 {
        return Err("单个计划任务目录超过 100000 项上限。".to_owned());
    }
    for index in 1..=task_count {
        *visited += 1;
        if *visited > 100_000 {
            return Err("计划任务总数超过 100000 项扫描上限。".to_owned());
        }
        let task = unsafe { tasks.get_Item(index_variant(index)) }
            .map_err(|error| format!("读取计划任务 #{index} 失败：{error}"))?;
        let path = unsafe { task.Path() }
            .map_err(|error| format!("读取计划任务路径失败：{error}"))?
            .to_string();
        let lower_path = path.to_ascii_lowercase();
        if path
            .rsplit('\\')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("KuduStartup"))
            || lower_path.starts_with("\\microsoft\\")
            || lower_path.starts_with("\\asus\\")
        {
            continue;
        }
        let definition = unsafe { task.Definition() }
            .map_err(|error| format!("读取计划任务定义失败 ({path})：{error}"))?;
        let triggers = unsafe { definition.Triggers() }
            .map_err(|error| format!("读取计划任务触发器失败 ({path})：{error}"))?;
        let mut trigger_count = 0;
        unsafe { triggers.Count(&mut trigger_count) }
            .map_err(|error| format!("读取触发器数量失败 ({path})：{error}"))?;
        if trigger_count > 10_000 {
            return Err(format!("计划任务 {path} 的触发器数量超限。"));
        }
        let mut has_logon = false;
        for trigger_index in 1..=trigger_count {
            let trigger = unsafe { triggers.get_Item(trigger_index) }
                .map_err(|error| format!("读取触发器 #{trigger_index} 失败 ({path})：{error}"))?;
            let mut trigger_type = Default::default();
            unsafe { trigger.Type(&mut trigger_type) }
                .map_err(|error| format!("读取触发器类型失败 ({path})：{error}"))?;
            if trigger_type == TASK_TRIGGER_LOGON {
                has_logon = true;
                break;
            }
        }
        if !has_logon {
            continue;
        }

        let actions = unsafe { definition.Actions() }
            .map_err(|error| format!("读取计划任务操作失败 ({path})：{error}"))?;
        let mut action_count = 0;
        unsafe { actions.Count(&mut action_count) }
            .map_err(|error| format!("读取操作数量失败 ({path})：{error}"))?;
        if action_count > 10_000 {
            return Err(format!("计划任务 {path} 的操作数量超限。"));
        }
        let mut command = None;
        for action_index in 1..=action_count {
            let action = unsafe { actions.get_Item(action_index) }
                .map_err(|error| format!("读取操作 #{action_index} 失败 ({path})：{error}"))?;
            let mut action_type = Default::default();
            unsafe { action.Type(&mut action_type) }
                .map_err(|error| format!("读取操作类型失败 ({path})：{error}"))?;
            if action_type != TASK_ACTION_EXEC {
                continue;
            }
            let exec: IExecAction = action
                .cast()
                .map_err(|error| format!("读取执行操作失败 ({path})：{error}"))?;
            let mut executable = BSTR::new();
            unsafe { exec.Path(&mut executable) }
                .map_err(|error| format!("读取程序路径失败 ({path})：{error}"))?;
            let mut arguments = BSTR::new();
            unsafe { exec.Arguments(&mut arguments) }
                .map_err(|error| format!("读取程序参数失败 ({path})：{error}"))?;
            let executable = executable.to_string();
            let arguments = arguments.to_string();
            command = Some(if arguments.is_empty() {
                executable
            } else {
                format!("{executable} {arguments}")
            });
            break;
        }
        let Some(command) = command else {
            continue;
        };
        let name = path.rsplit('\\').next().unwrap_or(&path).to_owned();
        let enabled = unsafe { task.Enabled() }
            .map(|value| Some(value.as_bool()))
            .unwrap_or(None);
        report.items.push(build_item(
            name,
            command,
            path.clone(),
            StartupSource::ScheduledTask,
            enabled,
        ));
        if enabled.is_none() {
            report.truncated = true;
            report
                .warnings
                .push(format!("无法确定计划任务 {path} 的启用状态。"));
        }
    }

    let folders = unsafe { folder.GetFolders(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| format!("读取计划任务子目录失败：{error}"))?;
    let folder_count = unsafe { folders.Count() }
        .map_err(|error| format!("读取计划任务子目录数量失败：{error}"))?;
    if folder_count > 10_000 {
        return Err("单个任务目录的子目录数量超过上限。".to_owned());
    }
    for index in 1..=folder_count {
        let child = unsafe { folders.get_Item(index_variant(index)) }
            .map_err(|error| format!("读取计划任务子目录 #{index} 失败：{error}"))?;
        scan_task_folder_for_startup(&child, report, visited, depth + 1)?;
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn known_missing_target(command: &str) -> bool {
    let Some(target) = startup_command_target(command) else {
        return false;
    };
    let Some(target) = expand_environment_target(target) else {
        return false;
    };
    let normalized = target.replace('/', "\\");
    let bytes = normalized.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }
    let root = &normalized[..3];
    if !std::path::Path::new(root).exists() {
        return false;
    }
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let normalized_system = system.replace('/', "\\");
    if normalized.to_ascii_lowercase().starts_with(
        &(normalized_system
            .trim_end_matches('\\')
            .to_ascii_lowercase()
            + "\\"),
    ) {
        return false;
    }
    !std::path::Path::new(&normalized).exists()
}

#[cfg(windows)]
fn expand_environment_target(target: &str) -> Option<String> {
    let mut expanded = String::with_capacity(target.len());
    let mut rest = target;
    while let Some(start) = rest.find('%') {
        expanded.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        let end = after_start.find('%')?;
        let name = &after_start[..end];
        if name.is_empty() {
            expanded.push('%');
        } else {
            let value = std::env::var_os(name).or_else(|| {
                std::env::vars_os().find_map(|(candidate, value)| {
                    candidate
                        .to_string_lossy()
                        .eq_ignore_ascii_case(name)
                        .then_some(value)
                })
            })?;
            expanded.push_str(&value.to_string_lossy());
        }
        rest = &after_start[end + 1..];
    }
    expanded.push_str(rest);
    (!expanded.contains('%')).then_some(expanded)
}

#[cfg(windows)]
fn startup_command_target(command: &str) -> Option<&str> {
    let trimmed = command.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        return Some(&rest[..end]);
    }
    let lower = trimmed.to_ascii_lowercase();
    for suffix in [".exe", ".com", ".bat", ".cmd", ".scr", ".lnk"] {
        let mut offset = 0;
        while let Some(relative) = lower[offset..].find(suffix) {
            let end = offset + relative + suffix.len();
            if end == trimmed.len()
                || trimmed[end..]
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_whitespace() || ch == '"')
            {
                return Some(&trimmed[..end]);
            }
            offset = end;
            if offset >= lower.len() {
                break;
            }
        }
    }
    trimmed.split_whitespace().next()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn legacy_disabled_sources_accept_only_the_known_run_locations() {
        assert_eq!(
            legacy_disabled_source(
                "registry-hkcu",
                r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
            ),
            Some(StartupSource::RegistryCurrentUser)
        );
        assert_eq!(
            legacy_disabled_source(
                "registry-hklm",
                r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
            ),
            Some(StartupSource::RegistryLocalMachine32)
        );
        assert_eq!(
            legacy_disabled_source(
                "registry-hklm",
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run"
            ),
            Some(StartupSource::RegistryLocalMachine64)
        );
        assert_eq!(
            legacy_disabled_source(
                "registry-hkcu",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce"
            ),
            None
        );
    }

    #[test]
    fn missing_target_only_flags_mounted_absolute_non_system_paths() {
        assert!(!known_missing_target("relative.exe --start"));
        assert!(!known_missing_target(r"\\server\share\missing.exe"));
        let unavailable_drive = !std::path::Path::new("Z:\\").exists();
        assert_eq!(
            known_missing_target(r"Z:\antidefender-startup-test-missing.exe"),
            !unavailable_drive
        );
        assert_eq!(
            startup_command_target(r"C:\Vendor.com\missing.exe --start"),
            Some(r"C:\Vendor.com\missing.exe")
        );
        assert_eq!(
            startup_command_target(r#""C:\Program Files\App.exe" --start"#),
            Some(r"C:\Program Files\App.exe")
        );
    }

    #[test]
    #[ignore = "只读取本机启动项来源"]
    fn native_startup_scan_smoke() {
        let report = WindowsKuduStartup
            .scan()
            .expect("read local startup entries");
        println!(
            "startup entries {}, truncated {}, warnings {:?}",
            report.items.len(),
            report.truncated,
            report.warnings
        );
        assert!(report.items.len() <= 100_000);
    }
}
