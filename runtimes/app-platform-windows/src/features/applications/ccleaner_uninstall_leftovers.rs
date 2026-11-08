use app_core::c_cleaner_leftovers::{
    build_uninstall_leftover_keywords, classify_uninstall_leftover, UninstallLeftoverAudit,
    UninstallLeftoverCandidate, UninstallLeftoverKind, UninstallLeftoverSource,
    MAX_UNINSTALL_LEFTOVER_CANDIDATES,
};
use app_core::c_cleaner_uninstall::SoftwareUninstallEntry;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

const MAX_SCAN_ERRORS: usize = 100;

#[cfg(windows)]
struct CandidateDraft {
    kind: UninstallLeftoverKind,
    name: String,
    target: String,
    secondary_target: Option<String>,
    detail: String,
    snapshot: String,
    source: UninstallLeftoverSource,
    service_kind: Option<String>,
}

pub fn scan_ccleaner_uninstall_leftovers(
    application: &SoftwareUninstallEntry,
    cancellation: &CancellationToken,
) -> Result<UninstallLeftoverAudit, AppError> {
    #[cfg(windows)]
    {
        scan_windows_leftovers(application, cancellation)
    }
    #[cfg(not(windows))]
    {
        let _ = (application, cancellation);
        Err(AppError::new("C Cleaner Plus 残留扫描仅支持 Windows。"))
    }
}

#[cfg(windows)]
fn scan_windows_leftovers(
    application: &SoftwareUninstallEntry,
    cancellation: &CancellationToken,
) -> Result<UninstallLeftoverAudit, AppError> {
    let keywords = build_uninstall_leftover_keywords(
        &application.name,
        &application.publisher,
        &application.install_location,
    );
    let mut audit = UninstallLeftoverAudit {
        app_name: application.name.clone(),
        ..Default::default()
    };
    let mut seen = std::collections::HashSet::new();
    scan_filesystem_candidates(application, &keywords, cancellation, &mut audit, &mut seen)?;
    scan_registry_candidates(application, &keywords, cancellation, &mut audit, &mut seen)?;
    scan_service_candidates(application, &keywords, cancellation, &mut audit, &mut seen)?;
    if let Err(error) =
        scan_scheduled_task_candidates(application, &keywords, cancellation, &mut audit, &mut seen)
    {
        if cancellation.is_cancelled() {
            return Err(error);
        }
        push_scan_error(&mut audit, error.to_string());
    }
    audit.candidates.sort_by(|left, right| {
        (left.kind as u8)
            .cmp(&(right.kind as u8))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.target.to_lowercase().cmp(&right.target.to_lowercase()))
    });
    Ok(audit)
}

#[cfg(windows)]
fn scan_filesystem_candidates(
    application: &SoftwareUninstallEntry,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), AppError> {
    let mut paths = Vec::<(String, UninstallLeftoverSource)>::new();
    if !application.install_location.trim().is_empty()
        && std::path::Path::new(&application.install_location).exists()
    {
        paths.push((
            application.install_location.clone(),
            UninstallLeftoverSource::Explicit,
        ));
    }
    for variable in ["APPDATA", "LOCALAPPDATA", "PROGRAMDATA"] {
        check_cancelled(cancellation)?;
        let Some(base) = std::env::var_os(variable).map(std::path::PathBuf::from) else {
            continue;
        };
        if !base.is_absolute() || !base.is_dir() {
            continue;
        }
        for keyword in keywords {
            let target = base.join(keyword);
            if target.exists() {
                paths.push((
                    target.to_string_lossy().into_owned(),
                    UninstallLeftoverSource::Keyword,
                ));
            }
        }
        if variable == "APPDATA" || variable == "PROGRAMDATA" {
            let startup = base.join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            scan_startup_folder(&startup, keywords, cancellation, audit, seen)?;
        }
    }
    for (path, source) in paths {
        check_cancelled(cancellation)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                push_scan_error(audit, format!("读取残留路径失败 {path}：{error}"));
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            push_scan_error(audit, format!("残留路径是重解析链接，已跳过扫描：{path}"));
            continue;
        }
        let name = if metadata.is_dir() {
            "文件夹"
        } else {
            "文件"
        };
        add_candidate(
            audit,
            seen,
            CandidateDraft {
                kind: UninstallLeftoverKind::File,
                name: name.to_owned(),
                target: path.clone(),
                secondary_target: None,
                detail: path,
                snapshot: String::new(),
                source,
                service_kind: None,
            },
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn scan_startup_folder(
    startup: &std::path::Path,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), AppError> {
    let entries = match std::fs::read_dir(startup) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            push_scan_error(
                audit,
                format!("读取启动目录失败 {}：{error}", startup.display()),
            );
            return Ok(());
        }
    };
    for entry in entries {
        check_cancelled(cancellation)?;
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                push_scan_error(audit, format!("枚举启动目录失败：{error}"));
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !matches_keywords(&name, keywords) {
            continue;
        }
        let target = entry.path().to_string_lossy().into_owned();
        add_candidate(
            audit,
            seen,
            CandidateDraft {
                kind: UninstallLeftoverKind::File,
                name: "启动项".to_owned(),
                target: target.clone(),
                secondary_target: None,
                detail: target,
                snapshot: String::new(),
                source: UninstallLeftoverSource::Keyword,
                service_kind: None,
            },
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn scan_registry_candidates(
    application: &SoftwareUninstallEntry,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let mut paths = Vec::<(String, UninstallLeftoverSource)>::new();
    if validate_uninstall_registry_path(&application.registry_path) {
        paths.push((
            application.registry_path.clone(),
            UninstallLeftoverSource::Explicit,
        ));
    } else if !application.registry_path.trim().is_empty() {
        push_scan_error(
            audit,
            format!(
                "卸载注册表路径不在允许范围，已跳过：{}",
                application.registry_path
            ),
        );
    }
    for keyword in keywords {
        paths.push((
            format!(r"HKCU\Software\{keyword}"),
            UninstallLeftoverSource::Keyword,
        ));
        paths.push((
            format!(r"HKLM\SOFTWARE\{keyword}"),
            UninstallLeftoverSource::Keyword,
        ));
    }
    for (path, source) in paths {
        check_cancelled(cancellation)?;
        let Some((hive_name, subkey)) = split_registry_target(&path) else {
            continue;
        };
        let hive: HKEY = match hive_name {
            "HKCU" => HKEY_CURRENT_USER,
            "HKLM" => HKEY_LOCAL_MACHINE,
            _ => continue,
        };
        let wide = to_wide(&subkey);
        let mut handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                hive,
                PCWSTR::from_raw(wide.as_ptr()),
                0,
                KEY_READ,
                &mut handle,
            )
        };
        if status.0 == 2 || status.0 == 3 {
            continue;
        }
        if status.0 != 0 {
            push_scan_error(
                audit,
                format!("读取注册表残留失败 {path}（Windows 错误 {}）。", status.0),
            );
            continue;
        }
        let key = RegistryKey(handle);
        let display_name = read_registry_string(key.0, "DisplayName")
            .ok()
            .flatten()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| subkey.rsplit('\\').next().unwrap_or(&subkey).to_owned());
        add_candidate(
            audit,
            seen,
            CandidateDraft {
                kind: UninstallLeftoverKind::RegistryKey,
                name: display_name,
                target: path.clone(),
                secondary_target: None,
                detail: path,
                snapshot: String::new(),
                source,
                service_kind: None,
            },
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn scan_service_candidates(
    application: &SoftwareUninstallEntry,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), AppError> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    };

    let root_path = r"SYSTEM\CurrentControlSet\Services";
    let root_wide = to_wide(root_path);
    let mut root_handle = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(root_wide.as_ptr()),
            0,
            KEY_READ,
            &mut root_handle,
        )
    };
    if status.0 != 0 {
        push_scan_error(
            audit,
            format!("无法读取服务注册表（Windows 错误 {}）。", status.0),
        );
        return Ok(());
    }
    let root = RegistryKey(root_handle);
    let mut index = 0u32;
    loop {
        check_cancelled(cancellation)?;
        let mut child_name = vec![0u16; 512];
        let mut child_length = child_name.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                PWSTR::from_raw(child_name.as_mut_ptr()),
                &mut child_length,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status.0 == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        index = index.saturating_add(1);
        if status.0 != 0 {
            push_scan_error(
                audit,
                format!("枚举服务注册表失败（Windows 错误 {}）。", status.0),
            );
            continue;
        }
        let service_name = String::from_utf16_lossy(&child_name[..child_length as usize]);
        let subkey_path = format!(r"{root_path}\{service_name}");
        let subkey_wide = to_wide(&subkey_path);
        let mut handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR::from_raw(subkey_wide.as_ptr()),
                0,
                KEY_READ,
                &mut handle,
            )
        };
        if status.0 != 0 {
            push_scan_error(
                audit,
                format!(
                    "读取服务 {service_name} 失败（Windows 错误 {}）。",
                    status.0
                ),
            );
            continue;
        }
        let key = RegistryKey(handle);
        let display = read_registry_string(key.0, "DisplayName")
            .ok()
            .flatten()
            .unwrap_or_default();
        let image_path = read_registry_string(key.0, "ImagePath")
            .ok()
            .flatten()
            .unwrap_or_default();
        let service_type = read_registry_dword(key.0, "Type").unwrap_or_default();
        let service_kind = if service_type & 0x3 != 0 {
            "驱动服务"
        } else {
            "Windows 服务"
        };
        let blob = format!("{service_name} {display} {image_path}");
        let install_matches = !application.install_location.trim().is_empty()
            && normalize_path(&image_path).contains(&normalize_path(&application.install_location));
        if !install_matches && !matches_keywords(&blob, keywords) {
            continue;
        }
        let registry_path = format!(r"HKLM\{subkey_path}");
        let detail = format!("{service_kind}；映像：{}", image_path.trim());
        let service_snapshot = match crate::ccleaner_uninstall_service::capture_service_snapshot(
            &service_name,
            &registry_path,
        ) {
            Ok(snapshot) => match serde_json::to_vec(&snapshot) {
                Ok(bytes)
                    if bytes.len()
                        <= app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES =>
                {
                    match crate::sha256_bytes(&bytes) {
                        Ok(fingerprint) => fingerprint,
                        Err(error) => {
                            push_scan_error(
                                audit,
                                format!("计算服务 {service_name} 快照指纹失败：{error}"),
                            );
                            String::new()
                        }
                    }
                }
                Ok(_) => {
                    push_scan_error(
                        audit,
                        format!("服务 {service_name} 快照超过允许大小，已禁用处置。"),
                    );
                    String::new()
                }
                Err(error) => {
                    push_scan_error(
                        audit,
                        format!("序列化服务 {service_name} 快照失败：{error}"),
                    );
                    String::new()
                }
            },
            Err(error) => {
                push_scan_error(
                    audit,
                    format!("读取服务 {service_name} 配置快照失败：{error}"),
                );
                String::new()
            }
        };
        add_candidate(
            audit,
            seen,
            CandidateDraft {
                kind: UninstallLeftoverKind::Service,
                name: if display.trim().is_empty() {
                    service_name.clone()
                } else {
                    display
                },
                target: registry_path,
                secondary_target: Some(service_name),
                detail,
                snapshot: service_snapshot,
                source: if install_matches {
                    UninstallLeftoverSource::Explicit
                } else {
                    UninstallLeftoverSource::Keyword
                },
                service_kind: Some(service_kind.to_owned()),
            },
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn scan_scheduled_task_candidates(
    application: &SoftwareUninstallEntry,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
) -> Result<(), AppError> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, VARIANT,
    };
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| AppError::new(format!("初始化任务计划程序 COM 失败：{error}")))?;
    let _apartment = TaskSchedulerComApartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("连接任务计划程序失败：{error}")))?;
    let empty: VARIANT = unsafe { std::mem::zeroed() };
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| AppError::new(format!("连接本机任务计划程序失败：{error}")))?;
    let root = unsafe { service.GetFolder(&BSTR::from("\\")) }
        .map_err(|error| AppError::new(format!("读取任务计划程序根目录失败：{error}")))?;
    let mut visited = 0usize;
    scan_task_folder_for_leftovers(
        &root,
        application,
        keywords,
        cancellation,
        audit,
        seen,
        &mut visited,
    )
}

#[cfg(windows)]
fn scan_task_folder_for_leftovers(
    folder: &windows::Win32::System::TaskScheduler::ITaskFolder,
    application: &SoftwareUninstallEntry,
    keywords: &[String],
    cancellation: &CancellationToken,
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
    visited: &mut usize,
) -> Result<(), AppError> {
    use windows::Win32::System::TaskScheduler::TASK_ENUM_HIDDEN;

    check_cancelled(cancellation)?;
    let tasks = unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| AppError::new(format!("读取计划任务失败：{error}")))?;
    let task_count = unsafe { tasks.Count() }
        .map_err(|error| AppError::new(format!("读取计划任务数量失败：{error}")))?;
    for index in 1..=task_count {
        check_cancelled(cancellation)?;
        *visited += 1;
        if *visited > 100_000 {
            return Err(AppError::new("计划任务数量超过残留扫描上限，扫描不完整。"));
        }
        let task = unsafe { tasks.get_Item(index_variant(index)) }
            .map_err(|error| AppError::new(format!("读取计划任务 #{index} 失败：{error}")))?;
        let task_path = match unsafe { task.Path() } {
            Ok(path) => path.to_string(),
            Err(error) => {
                push_scan_error(audit, format!("读取计划任务 #{index} 路径失败：{error}"));
                continue;
            }
        };
        let actions = match scheduled_task_actions(&task) {
            Ok(actions) => actions,
            Err(error) => {
                push_scan_error(audit, format!("读取计划任务 {task_path} 操作失败：{error}"));
                continue;
            }
        };
        let blob = format!("{task_path} {actions}");
        let install_matches = !application.install_location.trim().is_empty()
            && normalize_path(&actions).contains(&normalize_path(&application.install_location));
        if !install_matches && !matches_keywords(&blob, keywords) {
            continue;
        }
        let task_xml = match unsafe { task.Xml() } {
            Ok(xml) => xml.to_string(),
            Err(error) => {
                push_scan_error(audit, format!("读取计划任务 {task_path} XML 失败：{error}"));
                String::new()
            }
        };
        let task_snapshot = if task_xml.len() <= 4 * 1024 * 1024 && !task_xml.is_empty() {
            match crate::sha256_bytes(task_xml.as_bytes()) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    push_scan_error(
                        audit,
                        format!("计算计划任务 {task_path} 快照指纹失败：{error}"),
                    );
                    String::new()
                }
            }
        } else {
            push_scan_error(
                audit,
                format!("计划任务 {task_path} XML 为空或超过 4 MiB 快照上限。"),
            );
            String::new()
        };
        add_candidate(
            audit,
            seen,
            CandidateDraft {
                kind: UninstallLeftoverKind::ScheduledTask,
                name: task_path
                    .rsplit('\\')
                    .next()
                    .unwrap_or(&task_path)
                    .to_owned(),
                target: task_path,
                secondary_target: None,
                detail: actions,
                snapshot: task_snapshot,
                source: if install_matches {
                    UninstallLeftoverSource::Explicit
                } else {
                    UninstallLeftoverSource::Keyword
                },
                service_kind: None,
            },
        )?;
    }
    let folders = unsafe { folder.GetFolders(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| AppError::new(format!("读取任务计划程序子目录失败：{error}")))?;
    let folder_count = unsafe { folders.Count() }
        .map_err(|error| AppError::new(format!("读取任务计划程序子目录数量失败：{error}")))?;
    for index in 1..=folder_count {
        check_cancelled(cancellation)?;
        let child = unsafe { folders.get_Item(index_variant(index)) }.map_err(|error| {
            AppError::new(format!("读取任务计划程序子目录 #{index} 失败：{error}"))
        })?;
        if let Err(error) = scan_task_folder_for_leftovers(
            &child,
            application,
            keywords,
            cancellation,
            audit,
            seen,
            visited,
        ) {
            if cancellation.is_cancelled() {
                return Err(error);
            }
            push_scan_error(audit, error.to_string());
        }
    }
    Ok(())
}

#[cfg(windows)]
fn scheduled_task_actions(
    task: &windows::Win32::System::TaskScheduler::IRegisteredTask,
) -> Result<String, AppError> {
    use windows::core::{ComInterface, BSTR};
    use windows::Win32::System::TaskScheduler::{IExecAction, TASK_ACTION_EXEC};

    let definition = unsafe { task.Definition() }
        .map_err(|error| AppError::new(format!("读取计划任务定义失败：{error}")))?;
    let actions = unsafe { definition.Actions() }
        .map_err(|error| AppError::new(format!("读取计划任务操作集合失败：{error}")))?;
    let mut action_count = 0;
    unsafe { actions.Count(&mut action_count) }
        .map_err(|error| AppError::new(format!("读取计划任务操作数量失败：{error}")))?;
    if action_count > 10_000 {
        return Err(AppError::new("计划任务操作数量超过安全上限。"));
    }
    let mut descriptions = Vec::new();
    for index in 1..=action_count {
        let action = unsafe { actions.get_Item(index) }
            .map_err(|error| AppError::new(format!("读取计划任务操作 #{index} 失败：{error}")))?;
        let mut action_type = Default::default();
        unsafe { action.Type(&mut action_type) }
            .map_err(|error| AppError::new(format!("读取计划任务操作类型失败：{error}")))?;
        if action_type != TASK_ACTION_EXEC {
            descriptions.push(format!("非执行动作类型 {}", action_type.0));
            continue;
        }
        let exec: IExecAction = action
            .cast()
            .map_err(|error| AppError::new(format!("读取任务执行动作失败：{error}")))?;
        let mut executable = BSTR::new();
        unsafe { exec.Path(&mut executable) }
            .map_err(|error| AppError::new(format!("读取任务程序路径失败：{error}")))?;
        let mut arguments = BSTR::new();
        unsafe { exec.Arguments(&mut arguments) }
            .map_err(|error| AppError::new(format!("读取任务参数失败：{error}")))?;
        descriptions.push(format!("{} {}", executable, arguments).trim().to_owned());
    }
    Ok(descriptions.join("; "))
}

#[cfg(windows)]
fn add_candidate(
    audit: &mut UninstallLeftoverAudit,
    seen: &mut std::collections::HashSet<String>,
    draft: CandidateDraft,
) -> Result<(), AppError> {
    let key = format!("{:?}:{}", draft.kind, draft.target.to_lowercase());
    if !seen.insert(key) {
        return Ok(());
    }
    if audit.candidates.len() >= MAX_UNINSTALL_LEFTOVER_CANDIDATES {
        return Err(AppError::new(format!(
            "残留候选数超过上限 {MAX_UNINSTALL_LEFTOVER_CANDIDATES}，扫描已停止。"
        )));
    }
    let (risk, default_selected, protection_reason) = classify_uninstall_leftover(
        draft.kind,
        &draft.name,
        &draft.target,
        &draft.detail,
        draft.source,
        draft.service_kind.as_deref().unwrap_or_default(),
    );
    let snapshot = match draft.kind {
        UninstallLeftoverKind::File => filesystem_snapshot(&draft.target),
        UninstallLeftoverKind::RegistryKey => {
            match crate::capture_ccleaner_registry_snapshot(&draft.target) {
                Ok(snapshot) => {
                    let bytes = serde_json::to_vec(&snapshot).map_err(|error| {
                        AppError::new(format!("序列化注册表残留指纹失败：{error}"))
                    })?;
                    crate::sha256::sha256_bytes(&bytes)?
                }
                Err(error) => {
                    push_scan_error(
                        audit,
                        format!("读取注册表残留快照失败 {}：{error}", draft.target),
                    );
                    String::new()
                }
            }
        }
        UninstallLeftoverKind::ScheduledTask => draft.snapshot,
        UninstallLeftoverKind::Service => draft.snapshot,
    };
    audit.candidates.push(UninstallLeftoverCandidate {
        kind: draft.kind,
        name: draft.name,
        target: draft.target,
        secondary_target: draft.secondary_target.unwrap_or_default(),
        detail: draft.detail,
        snapshot,
        source: draft.source,
        risk,
        default_selected,
        protection_reason,
    });
    Ok(())
}

#[cfg(windows)]
pub(super) fn filesystem_snapshot(value: &str) -> String {
    let path = std::path::Path::new(value);
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return String::new();
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| format!("{}:{}", duration.as_secs(), duration.subsec_nanos()))
        .unwrap_or_default();
    format!(
        "{}:{}:{}:{}",
        if metadata.is_dir() { "dir" } else { "file" },
        metadata.len(),
        modified,
        metadata.permissions().readonly()
    )
}

#[cfg(windows)]
fn validate_uninstall_registry_path(value: &str) -> bool {
    let Some((hive, path)) = value.split_once('\\') else {
        return false;
    };
    let allowed_root = if hive.eq_ignore_ascii_case("HKLM") {
        [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\",
        ]
    } else if hive.eq_ignore_ascii_case("HKCU") {
        [
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\",
            r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\",
        ]
    } else {
        return false;
    };
    allowed_root.iter().any(|root| {
        path.get(..root.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
            && path[root.len()..]
                .chars()
                .all(|character| !character.is_control() && !matches!(character, '\\' | '/' | ':'))
            && path[root.len()..].len() <= 256
    })
}

#[cfg(windows)]
fn split_registry_target(value: &str) -> Option<(&'static str, String)> {
    let (hive, path) = value.split_once('\\')?;
    let hive = if hive.eq_ignore_ascii_case("HKLM") {
        "HKLM"
    } else if hive.eq_ignore_ascii_case("HKCU") {
        "HKCU"
    } else {
        return None;
    };
    if path.is_empty()
        || path.split('\\').any(|part| {
            part.is_empty() || part == "." || part == ".." || part.chars().any(char::is_control)
        })
    {
        return None;
    }
    Some((hive, path.to_owned()))
}

#[cfg(windows)]
fn matches_keywords(value: &str, keywords: &[String]) -> bool {
    let value = value.to_lowercase();
    keywords.iter().any(|keyword| value.contains(keyword))
}

#[cfg(windows)]
fn normalize_path(value: &str) -> String {
    value.trim().replace('/', "\\").to_lowercase()
}

#[cfg(windows)]
fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("残留扫描已取消。"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn push_scan_error(audit: &mut UninstallLeftoverAudit, message: String) {
    audit.scan_error_count = audit.scan_error_count.saturating_add(1);
    if audit.scan_errors.len() < MAX_SCAN_ERRORS {
        audit.scan_errors.push(message);
    }
}

#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
struct RegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(windows)]
fn read_registry_string(
    key: windows::Win32::System::Registry::HKEY,
    value_name: &str,
) -> Result<Option<String>, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegQueryValueExW, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
    };

    let name = to_wide(value_name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut byte_count = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut byte_count),
        )
    };
    if status.0 == 2 {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取注册表字符串长度失败（Windows 错误 {}）。",
            status.0
        )));
    }
    if !matches!(kind.0, value if value == REG_SZ.0 || value == REG_EXPAND_SZ.0)
        || byte_count == 0
        || byte_count > 1024 * 1024
    {
        return Ok(None);
    }
    let mut bytes = vec![0u8; byte_count as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "读取注册表字符串失败（Windows 错误 {}）。",
            status.0
        )));
    }
    bytes.truncate(byte_count as usize);
    let units = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .take_while(|unit| *unit != 0)
        .collect::<Vec<_>>();
    let value = String::from_utf16_lossy(&units).trim().to_owned();
    if kind.0 == REG_EXPAND_SZ.0 {
        Ok(expand_environment_variables(&value))
    } else {
        Ok(Some(value))
    }
}

#[cfg(windows)]
fn expand_environment_variables(value: &str) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;

    let source = std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let source = PCWSTR::from_raw(source.as_ptr());
    let length = unsafe { ExpandEnvironmentStringsW(source, None) } as usize;
    if length == 0 || length > 32_768 {
        return None;
    }
    let mut expanded = vec![0u16; length];
    let written = unsafe { ExpandEnvironmentStringsW(source, Some(&mut expanded)) } as usize;
    if written == 0 || written > expanded.len() {
        return None;
    }
    expanded.truncate(written.saturating_sub(1));
    Some(String::from_utf16_lossy(&expanded))
}

#[cfg(windows)]
fn read_registry_dword(
    key: windows::Win32::System::Registry::HKEY,
    value_name: &str,
) -> Option<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegQueryValueExW, REG_DWORD, REG_VALUE_TYPE};

    let name = to_wide(value_name);
    let mut kind = REG_VALUE_TYPE(0);
    let mut bytes = [0u8; 4];
    let mut byte_count = bytes.len() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut byte_count),
        )
    };
    (status.0 == 0 && kind.0 == REG_DWORD.0 && byte_count == 4).then(|| u32::from_le_bytes(bytes))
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
struct TaskSchedulerComApartment;

#[cfg(windows)]
impl Drop for TaskSchedulerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(test)]
mod tests {
    use app_core::c_cleaner_leftovers::{
        UninstallLeftoverKind, UninstallLeftoverRisk, UninstallLeftoverSource,
    };

    #[test]
    fn registry_target_parser_rejects_hive_escape_and_empty_components() {
        #[cfg(windows)]
        {
            use super::{split_registry_target, validate_uninstall_registry_path};
            assert!(split_registry_target(r"HKLM\SOFTWARE\Acme").is_some());
            assert!(split_registry_target(r"HKLM\SOFTWARE\..").is_none());
            assert!(split_registry_target(r"HKLM\SOFTWARE\\Acme").is_none());
            assert!(!validate_uninstall_registry_path(
                r"HKLM\SYSTEM\CurrentControlSet\Services\Example"
            ));
        }
    }

    #[test]
    fn leftover_models_keep_explicit_source_and_default_safety_state() {
        let (risk, selected, reason) = app_core::c_cleaner_leftovers::classify_uninstall_leftover(
            UninstallLeftoverKind::File,
            "Acme",
            r"C:\Users\User\AppData\Local\Acme",
            "",
            UninstallLeftoverSource::Explicit,
            "",
        );
        assert_eq!(risk, UninstallLeftoverRisk::Normal);
        assert!(selected);
        assert!(reason.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn filesystem_snapshot_changes_when_candidate_contents_change() {
        use super::filesystem_snapshot;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "AntiDefender-leftover-snapshot-{}-{nonce}.tmp",
            std::process::id()
        ));
        std::fs::write(&path, b"before").expect("write fixture");
        let before = filesystem_snapshot(&path.to_string_lossy());
        std::fs::write(&path, b"after with a different length").expect("update fixture");
        let after = filesystem_snapshot(&path.to_string_lossy());
        std::fs::remove_file(path).expect("remove fixture");
        assert!(!before.is_empty());
        assert_ne!(before, after);
    }
}
