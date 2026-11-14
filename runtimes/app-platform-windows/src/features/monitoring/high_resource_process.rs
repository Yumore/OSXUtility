use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::high_resource_process::{
    run_high_resource_process_check, same_directory_snapshot, HighResourceProcessProvider,
    HighResourceProcessScanner, HighResourceScanRequest, HighResourceScanResult,
    ProcessDirectoryItemPreview, ProcessDirectoryPreview, ProcessRemediationProvider,
    ProcessSignature, ProcessSnapshot, SignatureStatus,
};
use app_core::process_management::ProcessManagementProvider;
use std::path::Path;
use std::sync::{Arc, Mutex};

const MAX_DIRECTORY_PREVIEW_ITEMS: usize = 100_000;

pub fn windows_is_elevated() -> bool {
    crate::win11_debloat_start_menu::is_elevated()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsProcessRemediationProvider;

impl ProcessRemediationProvider for WindowsProcessRemediationProvider {
    fn preview(
        &self,
        image_path: &str,
        tool_root: &str,
        cancellation: &CancellationToken,
    ) -> Result<ProcessDirectoryPreview, AppError> {
        #[cfg(windows)]
        {
            preview_process_directory(image_path, tool_root, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (image_path, tool_root, cancellation);
            Err(AppError::new("进程目录预览目前仅支持 Windows。"))
        }
    }

    fn persistence_references(
        &self,
        process_id: u32,
        image_path: &str,
        cancellation: &CancellationToken,
    ) -> Result<Vec<app_core::high_resource_process::ProcessPersistenceReference>, AppError> {
        #[cfg(windows)]
        {
            let mut references = run_registry_references(process_id, image_path, cancellation)?;
            references.extend(startup_shortcut_references(
                process_id,
                image_path,
                cancellation,
            )?);
            references.extend(service_references(process_id, image_path, cancellation)?);
            references.extend(scheduled_task_references(
                process_id,
                image_path,
                cancellation,
            )?);
            references.sort_by(|left, right| left.location.cmp(&right.location));
            Ok(references)
        }
        #[cfg(not(windows))]
        {
            let _ = (process_id, image_path, cancellation);
            Err(AppError::new("启动项引用扫描目前仅支持 Windows。"))
        }
    }

    fn terminate_candidate(
        &self,
        candidate: &app_core::high_resource_process::HighResourceCandidate,
        tool_root: &str,
    ) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            terminate_high_resource_candidate(candidate, tool_root)
        }
        #[cfg(not(windows))]
        {
            let _ = (candidate, tool_root);
            Err(AppError::new("异常候选处置目前仅支持 Windows。"))
        }
    }

    fn remove_persistence_reference(
        &self,
        reference: &app_core::high_resource_process::ProcessPersistenceReference,
        cancellation: &CancellationToken,
    ) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            remove_persistence_reference(reference, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (reference, cancellation);
            Err(AppError::new("启动引用处置目前仅支持 Windows。"))
        }
    }

    fn remove_parent_directory(
        &self,
        preview: &ProcessDirectoryPreview,
        tool_root: &str,
        confirmed_process_ids: &[u32],
    ) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            remove_process_parent_directory(preview, tool_root, confirmed_process_ids)
        }
        #[cfg(not(windows))]
        {
            let _ = (preview, tool_root, confirmed_process_ids);
            Err(AppError::new("异常候选目录清理目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn remove_persistence_reference(
    reference: &app_core::high_resource_process::ProcessPersistenceReference,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    check_preview_cancelled(cancellation)?;
    if !reference.removable {
        return Err(AppError::new("该启动引用类型尚未开放移除。"));
    }
    let expected_target = std::fs::canonicalize(&reference.image_path)
        .map_err(|error| AppError::new(format!("无法规范化异常候选映像：{error}")))?
        .to_string_lossy()
        .into_owned();
    if !expected_target.eq_ignore_ascii_case(&reference.resolved_target) {
        return Err(AppError::new(
            "启动引用目标与异常候选映像不匹配，拒绝移除。",
        ));
    }
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("移除启动引用需要以管理员身份运行。"));
    }
    match reference.kind {
        app_core::high_resource_process::ProcessPersistenceKind::RegistryValue => {
            remove_registry_reference(reference)
        }
        app_core::high_resource_process::ProcessPersistenceKind::StartupShortcut => {
            remove_startup_shortcut_reference(reference)
        }
        app_core::high_resource_process::ProcessPersistenceKind::Service => {
            remove_service_reference(reference)
        }
        app_core::high_resource_process::ProcessPersistenceKind::ScheduledTask => {
            remove_scheduled_task_reference(reference)
        }
    }
}

#[cfg(windows)]
fn remove_registry_reference(
    reference: &app_core::high_resource_process::ProcessPersistenceReference,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
        HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        REG_VALUE_TYPE,
    };

    let (prefix, suffix) = reference
        .location
        .split_once('\\')
        .ok_or_else(|| AppError::new("注册表启动引用位置格式无效。"))?;
    let (root, view) = match prefix {
        "HKCU64" => (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        "HKCU32" => (HKEY_CURRENT_USER, KEY_WOW64_32KEY),
        "HKLM64" => (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        "HKLM32" => (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        _ => return Err(AppError::new("注册表启动引用注册表视图无效。")),
    };
    let subkeys = [
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
    ];
    let key_path = subkeys
        .iter()
        .find(|subkey| {
            suffix
                .strip_prefix(&format!("{subkey}\\"))
                .is_some_and(|name| name == reference.name)
        })
        .copied()
        .ok_or_else(|| AppError::new("注册表启动引用位置与值名称不匹配。"))?;
    let wide_key = key_path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let wide_name = reference
        .name
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(wide_key.as_ptr()),
            0,
            KEY_READ | KEY_SET_VALUE | view,
            &mut key,
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "重新打开注册表启动项失败：Win32 {}。",
            status.0
        )));
    }
    let _key = RegistryKeyGuard(key);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut data = vec![0u8; 65_536];
    let mut data_length = data.len() as u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR::from_raw(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut data_length),
        )
    };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "重新读取注册表启动值失败：Win32 {}。",
            status.0
        )));
    }
    if data_length as usize > data.len() || data_length % 2 != 0 {
        return Err(AppError::new("注册表启动值数据格式变化，拒绝移除。"));
    }
    let current = String::from_utf16_lossy(
        &data[..data_length as usize]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect::<Vec<_>>(),
    );
    let fingerprint = format!("{}|{current}", value_type.0);
    if fingerprint != reference.fingerprint {
        return Err(AppError::new("注册表启动值在预览后发生变化，拒绝移除。"));
    }
    let status = unsafe { RegDeleteValueW(key, PCWSTR::from_raw(wide_name.as_ptr())) };
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "删除注册表启动值失败：Win32 {}。",
            status.0
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn remove_startup_shortcut_reference(
    reference: &app_core::high_resource_process::ProcessPersistenceReference,
) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows::core::{ComInterface, PCWSTR};
    use windows::Win32::Foundation::BOOLEAN;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FileDispositionInfo, SetFileInformationByHandle, DELETE,
        FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let path = Path::new(&reference.location);
    if !path
        .extension()
        .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("lnk"))
        || path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            != Some(reference.name.clone())
    {
        return Err(AppError::new("启动快捷方式位置与名称不匹配。"));
    }
    let allowed_folders = [
        std::env::var_os("APPDATA")
            .map(|path| Path::new(&path).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
        std::env::var_os("ProgramData")
            .map(|path| Path::new(&path).join(r"Microsoft\Windows\Start Menu\Programs\Startup")),
    ];
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("启动快捷方式缺少父目录。"))?;
    if !allowed_folders.iter().flatten().any(|folder| {
        folder
            .to_string_lossy()
            .eq_ignore_ascii_case(&parent.to_string_lossy())
    }) {
        return Err(AppError::new("快捷方式不在允许的 Startup 目录中。"));
    }
    reject_reparse_ancestors(parent)?;
    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide_path.as_ptr()),
            DELETE.0 | FILE_GENERIC_READ.0,
            FILE_SHARE_READ,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            windows::Win32::Foundation::HANDLE::default(),
        )
    }
    .map_err(|error| AppError::new(format!("锁定启动快捷方式失败：{error}")))?;
    let _handle = HandleGuard(handle);
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("重新读取启动快捷方式失败：{error}")))?;
    if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 {
        return Err(AppError::new("启动快捷方式已变为重解析点，拒绝移除。"));
    }

    let (timestamp, expected_target) = reference
        .fingerprint
        .split_once('|')
        .ok_or_else(|| AppError::new("启动快捷方式指纹格式无效。"))?;
    if timestamp.parse::<u64>().ok() != Some(metadata.last_write_time()) {
        return Err(AppError::new("启动快捷方式在预览后发生变化，拒绝移除。"));
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .map_err(|error| AppError::new(format!("初始化快捷方式 COM 失败：{error}")))?;
    let _apartment = ShortcutComApartment;
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| AppError::new(format!("打开快捷方式对象失败：{error}")))?;
    let persist: IPersistFile = link
        .cast()
        .map_err(|error| AppError::new(format!("读取快捷方式接口失败：{error}")))?;
    unsafe { persist.Load(PCWSTR::from_raw(wide_path.as_ptr()), STGM_READ) }
        .map_err(|error| AppError::new(format!("重新读取启动快捷方式失败：{error}")))?;
    let mut target = vec![0u16; 32768];
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0) }
        .map_err(|error| AppError::new(format!("重新读取快捷方式目标失败：{error}")))?;
    let target = String::from_utf16_lossy(
        &target[..target
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(target.len())],
    );
    let resolved = resolve_persistence_target(&target)
        .ok_or_else(|| AppError::new("快捷方式目标无法解析，拒绝移除。"))?;
    if target != expected_target || !resolved.eq_ignore_ascii_case(&reference.resolved_target) {
        return Err(AppError::new("快捷方式目标在预览后发生变化，拒绝移除。"));
    }
    let disposition = FILE_DISPOSITION_INFO {
        DeleteFile: BOOLEAN(1),
    };
    if !unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            &disposition as *const FILE_DISPOSITION_INFO as *const _,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "标记启动快捷方式删除失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    drop(persist);
    drop(link);
    drop(_apartment);
    drop(_handle);
    Ok(())
}

#[cfg(windows)]
fn remove_service_reference(
    reference: &app_core::high_resource_process::ProcessPersistenceReference,
) -> Result<(), AppError> {
    use app_core::rootkit_detect::RootkitAuditProvider;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Services::{
        DeleteService, OpenSCManagerW, OpenServiceW, QueryServiceConfigW, QUERY_SERVICE_CONFIGW,
        SC_MANAGER_CONNECT,
    };

    if reference.location != reference.name {
        return Err(AppError::new("服务引用名称不一致，拒绝移除。"));
    }
    let services = crate::rootkit_audit::WindowsRootkitAudit
        .services()
        .map_err(|error| AppError::new(format!("重新读取服务配置失败：{error}")))?;
    let Some((_, current_command)) = services
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(&reference.location))
    else {
        return Err(AppError::new("服务已不存在，拒绝重复移除。"));
    };
    if current_command != &reference.fingerprint {
        return Err(AppError::new("服务配置在预览后发生变化，拒绝移除。"));
    }
    let wide_name = reference
        .location
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let manager = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .map_err(|error| AppError::new(format!("打开服务控制管理器失败：{error}")))?;
    let _manager = ServiceHandleGuard(manager);
    let service =
        unsafe { OpenServiceW(manager, PCWSTR::from_raw(wide_name.as_ptr()), 0x0001_0001) }
            .map_err(|error| {
                AppError::new(format!("打开服务 {} 失败：{error}", reference.location))
            })?;
    let _service = ServiceHandleGuard(service);
    // Re-read the configuration through the same service handle used for deletion. This closes
    // the gap between the WMI preflight and DeleteService if the service is reconfigured meanwhile.
    let mut config_storage = vec![0usize; 8192];
    let config = config_storage.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    let mut bytes_needed = 0u32;
    if !unsafe {
        QueryServiceConfigW(
            service,
            Some(config),
            (config_storage.len() * std::mem::size_of::<usize>()) as u32,
            &mut bytes_needed,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "无法通过服务句柄复核 {} 的配置：{}",
            reference.location,
            windows::core::Error::from_win32()
        )));
    }
    let command = unsafe { PWSTR((*config).lpBinaryPathName.0).to_string() }
        .map_err(|error| AppError::new(format!("读取服务映像路径失败：{error}")))?;
    if command != reference.fingerprint {
        return Err(AppError::new("服务配置在移除前发生变化，拒绝移除。"));
    }
    if !unsafe { DeleteService(service) }.as_bool() {
        return Err(AppError::new(format!(
            "标记服务 {} 删除失败：{}",
            reference.location,
            windows::core::Error::from_win32()
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn remove_scheduled_task_reference(
    reference: &app_core::high_resource_process::ProcessPersistenceReference,
) -> Result<(), AppError> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

    let (parent, task_name) = reference
        .location
        .rsplit_once('\\')
        .ok_or_else(|| AppError::new("计划任务路径格式无效。"))?;
    if task_name.is_empty() || task_name != reference.name {
        return Err(AppError::new("计划任务名称与路径不匹配。"));
    }
    let folder_path = if parent.is_empty() { "\\" } else { parent };
    let expected_image = std::fs::canonicalize(&reference.image_path)
        .map_err(|error| AppError::new(format!("无法规范化异常候选映像：{error}")))?
        .to_string_lossy()
        .into_owned();
    if !expected_image.eq_ignore_ascii_case(&reference.resolved_target) {
        return Err(AppError::new("计划任务目标与异常候选映像不匹配。"));
    }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| AppError::new(format!("初始化任务计划程序 COM 失败：{error}")))?;
    let apartment = TaskSchedulerComApartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("连接任务计划程序失败：{error}")))?;
    let empty = empty_variant();
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| AppError::new(format!("连接本机任务计划程序失败：{error}")))?;
    let folder = unsafe { service.GetFolder(&BSTR::from(folder_path)) }
        .map_err(|error| AppError::new(format!("重新读取计划任务目录失败：{error}")))?;
    let task = unsafe { folder.GetTask(&BSTR::from(task_name)) }
        .map_err(|error| AppError::new(format!("重新读取计划任务失败：{error}")))?;
    let current_path = unsafe { task.Path() }
        .map_err(|error| AppError::new(format!("读取计划任务路径失败：{error}")))?
        .to_string();
    if !current_path.eq_ignore_ascii_case(&reference.location) {
        return Err(AppError::new("计划任务路径在预览后发生变化，拒绝移除。"));
    }
    let (target_matches, all_actions_match, current_fingerprint) =
        scheduled_task_action_fingerprint(&task, &expected_image, &CancellationToken::default())?;
    if !target_matches || !all_actions_match || current_fingerprint != reference.fingerprint {
        return Err(AppError::new("计划任务操作在预览后发生变化，拒绝移除。"));
    }
    drop(task);
    unsafe { folder.DeleteTask(&BSTR::from(task_name), 0) }
        .map_err(|error| AppError::new(format!("移除计划任务失败：{error}")))?;
    drop(folder);
    drop(service);
    drop(apartment);
    Ok(())
}

#[cfg(windows)]
fn remove_process_parent_directory(
    preview: &ProcessDirectoryPreview,
    tool_root: &str,
    confirmed_process_ids: &[u32],
) -> Result<(), AppError> {
    if preview.protected
        || protected_process_directory(Path::new(&preview.parent_directory), tool_root)
    {
        return Err(AppError::new("目标父目录属于保护路径，拒绝删除。"));
    }
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("删除异常候选目录需要以管理员身份运行。"));
    }
    let parent = std::fs::canonicalize(&preview.parent_directory)
        .map_err(|error| AppError::new(format!("无法重新规范化候选父目录：{error}")))?;
    let image = std::fs::canonicalize(&preview.image_path)
        .map_err(|error| AppError::new(format!("候选映像在确认后不可访问：{error}")))?;
    if image.parent() != Some(parent.as_path()) || parent.parent().is_none() {
        return Err(AppError::new("候选映像或父目录身份变化，拒绝删除。"));
    }
    let cancellation = CancellationToken::default();
    let current = preview_process_directory(&preview.image_path, tool_root, &cancellation)?;
    if !same_directory_snapshot(preview, &current) {
        return Err(AppError::new("候选父目录内容在预览后发生变化，拒绝删除。"));
    }
    let confirmed = confirmed_process_ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    ensure_no_processes_in_directory(&parent, &confirmed)?;

    let final_preview = preview_process_directory(&preview.image_path, tool_root, &cancellation)?;
    if !same_directory_snapshot(preview, &final_preview) {
        return Err(AppError::new("最终目录复核发现内容变化，拒绝删除。"));
    }
    ensure_no_processes_in_directory(&parent, &confirmed)?;
    std::fs::remove_dir_all(&parent)
        .map_err(|error| AppError::new(format!("删除候选父目录失败：{error}")))
}

#[cfg(windows)]
fn ensure_no_processes_in_directory(
    directory: &Path,
    confirmed_process_ids: &std::collections::BTreeSet<u32>,
) -> Result<(), AppError> {
    let processes = collect_process_snapshot()?;
    let normalized_directory_path = normalized_directory(directory)
        .ok_or_else(|| AppError::new("候选父目录无法规范化，拒绝删除。"))?;
    for process in processes {
        if confirmed_process_ids.contains(&process.process_id) {
            return Err(AppError::new(format!(
                "原候选 PID {} 仍存在或已被复用，拒绝删除目录。",
                process.process_id
            )));
        }
        if matches!(process.process_id, 0 | 4) {
            continue;
        }
        let Some(image_path) = process.image_path.as_deref() else {
            return Err(AppError::new(format!(
                "无法核验 PID {} 的映像路径，拒绝删除目录。",
                process.process_id
            )));
        };
        let normalized_image = normalized_directory(Path::new(image_path)).ok_or_else(|| {
            AppError::new(format!(
                "无法规范化 PID {} 的映像路径，拒绝删除目录。",
                process.process_id
            ))
        })?;
        if is_directory_within(&normalized_image, &normalized_directory_path) {
            return Err(AppError::new(format!(
                "PID {} 仍从候选目录运行，拒绝删除。",
                process.process_id
            )));
        }
    }
    Ok(())
}

#[cfg(windows)]
struct ServiceHandleGuard(windows::Win32::Security::SC_HANDLE);

#[cfg(windows)]
impl Drop for ServiceHandleGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Services::CloseServiceHandle(self.0) };
    }
}

#[cfg(windows)]
fn terminate_high_resource_candidate(
    candidate: &app_core::high_resource_process::HighResourceCandidate,
    tool_root: &str,
) -> Result<(), AppError> {
    use app_core::high_resource_process::HighResourceProcessProvider;
    use app_core::process_management::{
        build_process_management_snapshot, ProcessManagementEnvironment, ProcessManagementProvider,
    };

    if !candidate.candidate_eligible
        || !candidate.signature.status.candidate_eligible()
        || candidate.signature.file_hash.is_none()
    {
        return Err(AppError::new("该进程不是已核验的异常签名候选。"));
    }
    if !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() } {
        return Err(AppError::new("异常候选处置需要以管理员身份运行。"));
    }

    let provider = WindowsProcessProvider;
    let processes = ProcessManagementProvider::snapshot(&provider)?;
    let expected = processes
        .iter()
        .find(|process| process.process_id == candidate.process_id)
        .ok_or_else(|| AppError::new("候选进程已退出。"))?;
    if expected.start_time_ticks != Some(candidate.start_time_ticks)
        || expected.image_path.as_deref().map_or(true, |path| {
            !path.eq_ignore_ascii_case(&candidate.image_path)
        })
    {
        return Err(AppError::new("PID、启动时间或映像路径已变化，未结束进程。"));
    }

    let environment = ProcessManagementEnvironment {
        logical_processor_count: ProcessManagementProvider::logical_processor_count(&provider)?,
        physical_memory_bytes: ProcessManagementProvider::physical_memory_bytes(&provider)?,
        current_process_id: ProcessManagementProvider::current_process_id(&provider),
        windows_directory: ProcessManagementProvider::windows_directory(&provider),
        tool_root: tool_root.to_owned(),
    };
    let rows = build_process_management_snapshot(&processes, &processes, 1.0, &environment);
    if let Some(row) = rows
        .iter()
        .find(|row| row.process.process_id == candidate.process_id)
    {
        if !row.protection_reason.is_empty() {
            return Err(AppError::new(format!(
                "受保护进程不能结束：{}",
                row.protection_reason
            )));
        }
    }

    let current_signature = provider.verify_signature(&candidate.image_path);
    if current_signature.status != candidate.signature.status
        || current_signature
            .file_hash
            .as_deref()
            .zip(candidate.signature.file_hash.as_deref())
            .map_or(true, |(current, original)| {
                !current.eq_ignore_ascii_case(original)
            })
        || !current_signature.status.candidate_eligible()
    {
        return Err(AppError::new("文件哈希或签名状态已变化，未结束进程。"));
    }

    let stopped = ProcessManagementProvider::terminate_and_wait(&provider, expected, 10_000)?;
    if !stopped {
        return Err(AppError::new("等待异常候选进程退出超时。"));
    }
    Ok(())
}

#[cfg(windows)]
fn scheduled_task_references(
    process_id: u32,
    image_path: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<app_core::high_resource_process::ProcessPersistenceReference>, AppError> {
    use windows::core::BSTR;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler};

    let expected_image = std::fs::canonicalize(image_path)
        .map_err(|error| AppError::new(format!("无法规范化候选映像路径：{error}")))?
        .to_string_lossy()
        .into_owned();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .map_err(|error| AppError::new(format!("初始化任务计划程序 COM 失败：{error}")))?;
    let _apartment = TaskSchedulerComApartment;
    let service: ITaskService =
        unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("连接任务计划程序失败：{error}")))?;
    let empty = empty_variant();
    unsafe { service.Connect(empty.clone(), empty.clone(), empty.clone(), empty) }
        .map_err(|error| AppError::new(format!("连接本机任务计划程序失败：{error}")))?;
    let root = unsafe { service.GetFolder(&BSTR::from("\\")) }
        .map_err(|error| AppError::new(format!("读取任务计划程序根目录失败：{error}")))?;
    let mut references = Vec::new();
    let mut visited = 0usize;
    scan_task_folder(
        &root,
        process_id,
        &expected_image,
        cancellation,
        &mut visited,
        &mut references,
    )?;
    Ok(references)
}

#[cfg(windows)]
fn scan_task_folder(
    folder: &windows::Win32::System::TaskScheduler::ITaskFolder,
    process_id: u32,
    expected_image: &str,
    cancellation: &CancellationToken,
    visited: &mut usize,
    references: &mut Vec<app_core::high_resource_process::ProcessPersistenceReference>,
) -> Result<(), AppError> {
    use app_core::high_resource_process::{ProcessPersistenceKind, ProcessPersistenceReference};
    use windows::Win32::System::TaskScheduler::TASK_ENUM_HIDDEN;

    check_preview_cancelled(cancellation)?;
    let tasks = unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| AppError::new(format!("读取计划任务失败：{error}")))?;
    let task_count = unsafe { tasks.Count() }
        .map_err(|error| AppError::new(format!("读取计划任务数量失败：{error}")))?;
    for index in 1..=task_count {
        check_preview_cancelled(cancellation)?;
        *visited += 1;
        if *visited > 100_000 {
            return Err(AppError::new(
                "计划任务数量超过安全扫描上限，启动引用扫描不完整。",
            ));
        }
        let item = unsafe { tasks.get_Item(index_variant(index)) }
            .map_err(|error| AppError::new(format!("读取计划任务 #{index} 失败：{error}")))?;
        let path = unsafe { item.Path() }
            .map_err(|error| AppError::new(format!("读取计划任务路径失败：{error}")))?
            .to_string();
        let (target_matches, all_actions_match, fingerprint) =
            scheduled_task_action_fingerprint(&item, expected_image, cancellation).map_err(
                |error| AppError::new(format!("读取计划任务操作失败 ({path})：{error}")),
            )?;
        if target_matches {
            references.push(ProcessPersistenceReference {
                process_id,
                image_path: expected_image.to_owned(),
                kind: ProcessPersistenceKind::ScheduledTask,
                location: path.clone(),
                name: path.rsplit('\\').next().unwrap_or(&path).to_owned(),
                resolved_target: expected_image.to_owned(),
                fingerprint,
                removable: all_actions_match,
            });
        }
    }
    let folders = unsafe { folder.GetFolders(TASK_ENUM_HIDDEN.0) }
        .map_err(|error| AppError::new(format!("读取计划任务子目录失败：{error}")))?;
    let folder_count = unsafe { folders.Count() }
        .map_err(|error| AppError::new(format!("读取计划任务子目录数量失败：{error}")))?;
    for index in 1..=folder_count {
        check_preview_cancelled(cancellation)?;
        let child = unsafe { folders.get_Item(index_variant(index)) }
            .map_err(|error| AppError::new(format!("读取计划任务子目录 #{index} 失败：{error}")))?;
        scan_task_folder(
            &child,
            process_id,
            expected_image,
            cancellation,
            visited,
            references,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
fn scheduled_task_action_fingerprint(
    task: &windows::Win32::System::TaskScheduler::IRegisteredTask,
    expected_image: &str,
    cancellation: &CancellationToken,
) -> Result<(bool, bool, String), AppError> {
    use windows::core::{ComInterface, BSTR};
    use windows::Win32::System::TaskScheduler::{IExecAction, TASK_ACTION_EXEC};

    let definition = unsafe { task.Definition() }
        .map_err(|error| AppError::new(format!("读取任务定义失败：{error}")))?;
    let actions = unsafe { definition.Actions() }
        .map_err(|error| AppError::new(format!("读取任务操作集合失败：{error}")))?;
    let mut action_count = 0;
    unsafe { actions.Count(&mut action_count) }
        .map_err(|error| AppError::new(format!("读取任务操作数量失败：{error}")))?;
    if action_count > 10_000 {
        return Err(AppError::new("计划任务操作数量超过安全上限。"));
    }
    let mut target_matches = false;
    let mut all_actions_match = action_count > 0;
    let mut action_fingerprints = Vec::new();
    for index in 1..=action_count {
        check_preview_cancelled(cancellation)?;
        let action = unsafe { actions.get_Item(index) }
            .map_err(|error| AppError::new(format!("读取任务操作 #{index} 失败：{error}")))?;
        let mut action_type = Default::default();
        unsafe { action.Type(&mut action_type) }
            .map_err(|error| AppError::new(format!("读取任务操作类型失败：{error}")))?;
        if action_type != TASK_ACTION_EXEC {
            all_actions_match = false;
            action_fingerprints.push(format!("{}|", action_type.0));
            continue;
        }
        let exec: IExecAction = action
            .cast()
            .map_err(|error| AppError::new(format!("读取任务执行操作失败：{error}")))?;
        let mut executable = BSTR::new();
        unsafe { exec.Path(&mut executable) }
            .map_err(|error| AppError::new(format!("读取任务程序路径失败：{error}")))?;
        let mut arguments = BSTR::new();
        unsafe { exec.Arguments(&mut arguments) }
            .map_err(|error| AppError::new(format!("读取任务参数失败：{error}")))?;
        let executable = executable.to_string();
        let arguments = arguments.to_string();
        action_fingerprints.push(format!("{}|{executable}|{arguments}", action_type.0));
        let command = if arguments.is_empty() {
            executable
        } else {
            format!("\"{executable}\" {arguments}")
        };
        if resolve_persistence_target(&command)
            .as_deref()
            .is_some_and(|target| target.eq_ignore_ascii_case(expected_image))
        {
            target_matches = true;
        } else {
            all_actions_match = false;
        }
    }
    let fingerprint = serde_json::to_string(&action_fingerprints)
        .map_err(|error| AppError::new(format!("编码任务动作指纹失败：{error}")))?;
    Ok((target_matches, all_actions_match, fingerprint))
}

#[cfg(windows)]
fn empty_variant() -> windows::Win32::System::Com::VARIANT {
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
struct TaskSchedulerComApartment;

#[cfg(windows)]
impl Drop for TaskSchedulerComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn run_registry_references(
    process_id: u32,
    image_path: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<app_core::high_resource_process::ProcessPersistenceReference>, AppError> {
    use app_core::high_resource_process::{ProcessPersistenceKind, ProcessPersistenceReference};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::System::Registry::{
        RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
        KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_EXPAND_SZ, REG_SZ,
    };

    let expected_image = std::fs::canonicalize(image_path)
        .map_err(|error| AppError::new(format!("无法规范化候选映像路径：{error}")))?
        .to_string_lossy()
        .into_owned();
    let roots = [
        (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_32KEY),
        (HKEY_LOCAL_MACHINE, "HKLM", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "HKLM", KEY_WOW64_32KEY),
    ];
    let subkeys = [
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
    ];
    let mut references = Vec::new();
    for (root, hive_name, view) in roots {
        for subkey in subkeys {
            check_preview_cancelled(cancellation)?;
            let wide_subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let mut key = HKEY::default();
            let status = unsafe {
                RegOpenKeyExW(
                    root,
                    PCWSTR::from_raw(wide_subkey.as_ptr()),
                    0,
                    KEY_READ | view,
                    &mut key,
                )
            };
            if status.0 == 2 {
                continue;
            }
            if status.0 != 0 {
                return Err(AppError::new(format!(
                    "读取 {hive_name} 启动项失败：Win32 {}。",
                    status.0
                )));
            }
            let _key = RegistryKeyGuard(key);
            let mut index = 0;
            loop {
                check_preview_cancelled(cancellation)?;
                let mut name = vec![0u16; 32768];
                let mut name_length = name.len() as u32;
                let mut value_type = 0u32;
                let mut data = vec![0u8; 65_536];
                let mut data_length = data.len() as u32;
                let status = unsafe {
                    RegEnumValueW(
                        key,
                        index,
                        PWSTR::from_raw(name.as_mut_ptr()),
                        &mut name_length,
                        None,
                        Some(&mut value_type),
                        Some(data.as_mut_ptr()),
                        Some(&mut data_length),
                    )
                };
                if status.0 == 259 {
                    break;
                }
                if status.0 != 0 {
                    return Err(AppError::new(format!(
                        "枚举 {hive_name} 启动项失败：Win32 {}。",
                        status.0
                    )));
                }
                index += 1;
                if value_type != REG_SZ.0 && value_type != REG_EXPAND_SZ.0 {
                    continue;
                }
                let raw_value = data[..data_length as usize]
                    .chunks_exact(2)
                    .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                    .take_while(|value| *value != 0)
                    .collect::<Vec<_>>();
                let fingerprint = String::from_utf16_lossy(&raw_value);
                let Some(resolved_target) = resolve_persistence_target(&fingerprint) else {
                    continue;
                };
                if !resolved_target.eq_ignore_ascii_case(&expected_image) {
                    continue;
                }
                let view_name = if view == KEY_WOW64_64KEY { "64" } else { "32" };
                let value_name = String::from_utf16_lossy(&name[..name_length as usize]);
                references.push(ProcessPersistenceReference {
                    process_id,
                    image_path: expected_image.clone(),
                    kind: ProcessPersistenceKind::RegistryValue,
                    location: format!("{hive_name}{view_name}\\{subkey}\\{value_name}"),
                    name: value_name,
                    resolved_target,
                    fingerprint: format!("{value_type}|{fingerprint}"),
                    removable: true,
                });
            }
        }
    }
    references.sort_by(|left, right| left.location.cmp(&right.location));
    references.dedup_by(|left, right| {
        left.location.eq_ignore_ascii_case(&right.location) && left.fingerprint == right.fingerprint
    });
    Ok(references)
}

#[cfg(windows)]
fn startup_shortcut_references(
    process_id: u32,
    image_path: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<app_core::high_resource_process::ProcessPersistenceReference>, AppError> {
    use app_core::high_resource_process::{ProcessPersistenceKind, ProcessPersistenceReference};
    use std::os::windows::fs::MetadataExt;
    use windows::core::{ComInterface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    let expected_image = std::fs::canonicalize(image_path)
        .map_err(|error| AppError::new(format!("无法规范化候选映像路径：{error}")))?
        .to_string_lossy()
        .into_owned();
    let mut folders = Vec::new();
    if let Some(app_data) = std::env::var_os("APPDATA") {
        folders.push(
            std::path::PathBuf::from(app_data)
                .join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        );
    }
    if let Some(program_data) = std::env::var_os("ProgramData") {
        folders.push(
            std::path::PathBuf::from(program_data)
                .join(r"Microsoft\Windows\Start Menu\Programs\Startup"),
        );
    }
    let mut shortcuts = Vec::new();
    for folder in folders {
        check_preview_cancelled(cancellation)?;
        match std::fs::symlink_metadata(&folder) {
            Ok(metadata) if metadata.is_dir() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(_) => {
                return Err(AppError::new(format!(
                    "启动路径不是普通目录：{}",
                    folder.display()
                )));
            }
            Err(error) => {
                return Err(AppError::new(format!(
                    "无法读取启动文件夹 {}：{error}",
                    folder.display()
                )));
            }
        }
        reject_reparse_ancestors(&folder)?;
        let entries = std::fs::read_dir(&folder).map_err(|error| {
            AppError::new(format!("无法读取启动文件夹 {}：{error}", folder.display()))
        })?;
        for entry in entries {
            check_preview_cancelled(cancellation)?;
            let entry =
                entry.map_err(|error| AppError::new(format!("读取启动快捷方式失败：{error}")))?;
            let path = entry.path();
            if !path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("lnk"))
            {
                continue;
            }
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| AppError::new(format!("无法读取启动快捷方式元数据：{error}")))?;
            if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 {
                return Err(AppError::new(format!(
                    "启动快捷方式是重解析点，无法安全读取：{}",
                    path.display()
                )));
            }
            shortcuts.push(path);
        }
    }
    if shortcuts.is_empty() {
        return Ok(Vec::new());
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .map_err(|error| AppError::new(format!("初始化快捷方式 COM 失败：{error}")))?;
    let _apartment = ShortcutComApartment;
    let mut references = Vec::new();
    for path in shortcuts {
        check_preview_cancelled(cancellation)?;
        let wide_path = path
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
            .map_err(|error| AppError::new(format!("打开快捷方式对象失败：{error}")))?;
        let persist: IPersistFile = link
            .cast()
            .map_err(|error| AppError::new(format!("读取快捷方式接口失败：{error}")))?;
        unsafe { persist.Load(PCWSTR::from_raw(wide_path.as_ptr()), STGM_READ) }.map_err(
            |error| AppError::new(format!("读取快捷方式 {} 失败：{error}", path.display())),
        )?;
        let mut target = vec![0u16; 32768];
        unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0) }.map_err(|error| {
            AppError::new(format!("解析快捷方式 {} 目标失败：{error}", path.display()))
        })?;
        let target = String::from_utf16_lossy(
            &target[..target
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(target.len())],
        );
        let Some(resolved) = resolve_persistence_target(&target) else {
            continue;
        };
        if !resolved.eq_ignore_ascii_case(&expected_image) {
            continue;
        }
        let metadata = std::fs::metadata(&path)
            .map_err(|error| AppError::new(format!("读取快捷方式属性失败：{error}")))?;
        references.push(ProcessPersistenceReference {
            process_id,
            image_path: expected_image.clone(),
            kind: ProcessPersistenceKind::StartupShortcut,
            location: path.to_string_lossy().into_owned(),
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            resolved_target: resolved,
            fingerprint: format!("{}|{target}", metadata.last_write_time()),
            removable: true,
        });
    }
    Ok(references)
}

#[cfg(windows)]
struct ShortcutComApartment;

#[cfg(windows)]
impl Drop for ShortcutComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn service_references(
    process_id: u32,
    image_path: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<app_core::high_resource_process::ProcessPersistenceReference>, AppError> {
    use app_core::high_resource_process::{ProcessPersistenceKind, ProcessPersistenceReference};
    use app_core::rootkit_detect::RootkitAuditProvider;

    check_preview_cancelled(cancellation)?;
    let expected_image = std::fs::canonicalize(image_path)
        .map_err(|error| AppError::new(format!("无法规范化候选映像路径：{error}")))?
        .to_string_lossy()
        .into_owned();
    let services = crate::rootkit_audit::WindowsRootkitAudit
        .services()
        .map_err(|error| AppError::new(format!("读取 Windows 服务失败：{error}")))?;
    let mut references = Vec::new();
    for (name, command) in services {
        check_preview_cancelled(cancellation)?;
        let Some(resolved) = resolve_persistence_target(&command) else {
            continue;
        };
        if !resolved.eq_ignore_ascii_case(&expected_image) {
            continue;
        }
        references.push(ProcessPersistenceReference {
            process_id,
            image_path: expected_image.clone(),
            kind: ProcessPersistenceKind::Service,
            location: name.clone(),
            name,
            resolved_target: resolved,
            fingerprint: command,
            removable: true,
        });
    }
    Ok(references)
}

#[cfg(windows)]
fn resolve_persistence_target(command: &str) -> Option<String> {
    let mut executable = executable_from_startup_command(command)?;
    if let Some(path) = executable.strip_prefix(r"\??\") {
        executable = path.to_owned();
    } else if let Some(path) = executable
        .strip_prefix(r"\SystemRoot\")
        .or_else(|| executable.strip_prefix(r"\\SystemRoot\"))
    {
        let system_root = std::env::var_os("SystemRoot")?;
        executable = std::path::PathBuf::from(system_root)
            .join(path)
            .to_string_lossy()
            .into_owned();
    }
    std::fs::canonicalize(executable)
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn executable_from_startup_command(command: &str) -> Option<String> {
    let expanded = expand_windows_environment(command).trim().to_owned();
    if expanded.is_empty() {
        return None;
    }
    if let Some(quoted) = expanded.strip_prefix('"') {
        let (path, _) = quoted.split_once('"')?;
        return path
            .to_lowercase()
            .ends_with(".exe")
            .then(|| path.to_owned());
    }
    let lower = expanded.to_lowercase();
    let end = lower.find(".exe")? + 4;
    Some(expanded[..end].trim_matches('"').to_owned())
}

#[cfg(windows)]
fn expand_windows_environment(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        output.push_str(&remaining[..start]);
        let after = &remaining[start + 1..];
        let Some(end) = after.find('%') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let variable = &after[..end];
        if let Some((_, environment_value)) = std::env::vars_os()
            .find(|(name, _)| name.to_string_lossy().eq_ignore_ascii_case(variable))
        {
            output.push_str(&environment_value.to_string_lossy());
        } else {
            output.push('%');
            output.push_str(variable);
            output.push('%');
        }
        remaining = &after[end + 1..];
    }
    output.push_str(remaining);
    output
}

#[cfg(windows)]
struct RegistryKeyGuard(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RegistryKeyGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

#[cfg(windows)]
fn preview_process_directory(
    image_path: &str,
    tool_root: &str,
    cancellation: &CancellationToken,
) -> Result<ProcessDirectoryPreview, AppError> {
    use std::os::windows::fs::MetadataExt;

    let image_metadata = std::fs::symlink_metadata(image_path)
        .map_err(|error| AppError::new(format!("无法读取进程映像元数据：{error}")))?;
    if image_metadata.file_type().is_symlink() || image_metadata.file_attributes() & 0x400 != 0 {
        return Err(AppError::new("进程映像本身是重解析点，拒绝生成目录预览。"));
    }
    let lexical_parent = Path::new(image_path)
        .parent()
        .ok_or_else(|| AppError::new("进程映像没有父目录。"))?;
    reject_reparse_ancestors(lexical_parent)?;
    let image = std::fs::canonicalize(image_path)
        .map_err(|error| AppError::new(format!("无法解析进程映像路径：{error}")))?;
    let parent = image
        .parent()
        .ok_or_else(|| AppError::new("进程映像没有父目录。"))?
        .to_path_buf();
    reject_reparse_ancestors(&parent)?;
    let parent = std::fs::canonicalize(&parent)
        .map_err(|error| AppError::new(format!("无法规范化进程父目录：{error}")))?;
    let protected = protected_process_directory(&parent, tool_root);
    if protected {
        return Ok(ProcessDirectoryPreview {
            image_path: image.to_string_lossy().into_owned(),
            parent_directory: parent.to_string_lossy().into_owned(),
            items: Vec::new(),
            file_count: 0,
            directory_count: 0,
            total_bytes: 0,
            protected: true,
        });
    }
    let mut items = Vec::new();
    let mut stack = vec![parent.clone()];
    let mut total_bytes = 0u64;
    while let Some(directory) = stack.pop() {
        check_preview_cancelled(cancellation)?;
        let entries = std::fs::read_dir(&directory).map_err(|error| {
            AppError::new(format!("无法读取目录 {}：{error}", directory.display()))
        })?;
        for entry in entries {
            check_preview_cancelled(cancellation)?;
            let entry =
                entry.map_err(|error| AppError::new(format!("读取目录项目失败：{error}")))?;
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
                AppError::new(format!("无法读取目录项目 {}：{error}", path.display()))
            })?;
            let attributes = metadata.file_attributes();
            let reparse = metadata.file_type().is_symlink() || attributes & 0x400 != 0;
            let is_directory = metadata.is_dir();
            let length = if is_directory { 0 } else { metadata.len() };
            let relative_path = path
                .strip_prefix(&parent)
                .map_err(|_| AppError::new("目录预览项目超出候选父目录。"))?
                .to_string_lossy()
                .replace('/', "\\");
            let item = ProcessDirectoryItemPreview {
                relative_path,
                is_directory,
                is_reparse_point: reparse,
                length,
                attributes,
                last_write_time_ticks: Some(metadata.last_write_time()),
            };
            total_bytes = total_bytes.saturating_add(length);
            items.push(item);
            if items.len() > MAX_DIRECTORY_PREVIEW_ITEMS {
                return Err(AppError::new(format!(
                    "目录包含超过 {MAX_DIRECTORY_PREVIEW_ITEMS} 个项目，已停止预览。"
                )));
            }
            if is_directory && !reparse {
                stack.push(path);
            }
        }
    }
    items.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    let file_count = items.iter().filter(|item| !item.is_directory).count();
    let directory_count = items.iter().filter(|item| item.is_directory).count();
    Ok(ProcessDirectoryPreview {
        image_path: image.to_string_lossy().into_owned(),
        parent_directory: parent.to_string_lossy().into_owned(),
        items,
        file_count,
        directory_count,
        total_bytes,
        protected,
    })
}

#[cfg(windows)]
fn check_preview_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("用户取消了目录预览。"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn reject_reparse_ancestors(path: &std::path::Path) -> Result<(), AppError> {
    use std::os::windows::fs::MetadataExt;

    let mut current = Some(path);
    while let Some(item) = current {
        let metadata = std::fs::symlink_metadata(item).map_err(|error| {
            AppError::new(format!("无法验证父目录 {}：{error}", item.display()))
        })?;
        if metadata.file_type().is_symlink() || metadata.file_attributes() & 0x400 != 0 {
            return Err(AppError::new(format!(
                "父目录路径经过重解析点，拒绝生成删除预览：{}",
                item.display()
            )));
        }
        current = item.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn protected_process_directory(path: &std::path::Path, tool_root: &str) -> bool {
    let Some(candidate) = normalized_directory(path) else {
        return true;
    };
    if std::path::Path::new(&candidate).parent().is_none() {
        return true;
    }
    let windows_directory = std::env::var_os("WINDIR").map(std::path::PathBuf::from);
    let profile = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
    let mut exact_roots = vec![
        std::env::var_os("ProgramFiles").map(std::path::PathBuf::from),
        std::env::var_os("ProgramFiles(x86)").map(std::path::PathBuf::from),
    ];
    if let Some(profile) = profile {
        exact_roots.extend([
            Some(profile.clone()),
            Some(profile.join("Desktop")),
            Some(profile.join("Documents")),
            Some(profile.join("Downloads")),
        ]);
    }
    for root in exact_roots.into_iter().flatten() {
        if normalized_directory(&root).as_deref() == Some(candidate.as_str()) {
            return true;
        }
    }
    if let Some(windows) = windows_directory.as_deref().and_then(normalized_directory) {
        if is_directory_within(&candidate, &windows) {
            return true;
        }
    }
    if let Some(tool) = std::fs::canonicalize(tool_root)
        .ok()
        .as_deref()
        .and_then(normalized_directory)
    {
        if is_directory_within(&candidate, &tool) || is_directory_within(&tool, &candidate) {
            return true;
        }
    } else {
        return true;
    }
    false
}

#[cfg(windows)]
fn normalized_directory(path: &std::path::Path) -> Option<String> {
    let path = std::fs::canonicalize(path).ok()?;
    let mut normalized = path.to_string_lossy().replace('/', "\\").to_lowercase();
    while normalized.len() > 3 && normalized.ends_with('\\') {
        normalized.pop();
    }
    Some(normalized)
}

#[cfg(windows)]
fn is_directory_within(candidate: &str, root: &str) -> bool {
    candidate == root
        || candidate
            .strip_prefix(root)
            .is_some_and(|suffix| suffix.starts_with('\\'))
}

#[derive(Clone, Default)]
pub struct WindowsHighResourceProcessScanner {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl HighResourceProcessScanner for WindowsHighResourceProcessScanner {
    fn scan(&self, request: &HighResourceScanRequest) -> Result<HighResourceScanResult, AppError> {
        let cancellation = CancellationToken::default();
        {
            let mut active = self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("高资源进程检查取消状态不可用。"))?;
            if active.is_some() {
                return Err(AppError::new("高资源进程检查已在运行。"));
            }
            *active = Some(cancellation.clone());
        }
        let result =
            run_high_resource_process_check(&WindowsProcessProvider, request, &cancellation);
        if let Ok(mut active) = self.active_cancellation.lock() {
            *active = None;
        }
        result
    }

    fn cancel(&self) -> Result<(), AppError> {
        let active = self
            .active_cancellation
            .lock()
            .map_err(|_| AppError::new("高资源进程检查取消状态不可用。"))?;
        if let Some(cancellation) = active.as_ref() {
            cancellation.cancel();
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsProcessProvider;

impl HighResourceProcessProvider for WindowsProcessProvider {
    fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError> {
        collect_process_snapshot()
    }

    fn logical_processor_count(&self) -> Result<u32, AppError> {
        logical_processor_count()
    }

    fn physical_memory_bytes(&self) -> Result<u64, AppError> {
        physical_memory_bytes()
    }

    fn verify_signature(&self, image_path: &str) -> ProcessSignature {
        verify_authenticode(image_path)
    }
}

impl ProcessManagementProvider for WindowsProcessProvider {
    fn snapshot(&self) -> Result<Vec<ProcessSnapshot>, AppError> {
        collect_process_snapshot()
    }

    fn logical_processor_count(&self) -> Result<u32, AppError> {
        logical_processor_count()
    }

    fn physical_memory_bytes(&self) -> Result<u64, AppError> {
        physical_memory_bytes()
    }

    fn current_process_id(&self) -> u32 {
        std::process::id()
    }

    fn windows_directory(&self) -> String {
        std::env::var("WINDIR").unwrap_or_default()
    }

    fn tool_root(&self) -> String {
        std::env::var("ANTI_DEFENDER_ROOT").ok().unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|path| path.parent().map(|parent| parent.display().to_string()))
                .unwrap_or_default()
        })
    }

    fn terminate_and_wait(
        &self,
        expected: &ProcessSnapshot,
        timeout_milliseconds: u32,
    ) -> Result<bool, AppError> {
        terminate_process_and_wait(expected, timeout_milliseconds)
    }
}

#[cfg(windows)]
fn terminate_process_and_wait(
    expected: &ProcessSnapshot,
    timeout_milliseconds: u32,
) -> Result<bool, AppError> {
    use windows::Win32::Foundation::{FILETIME, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
        WaitForSingleObject, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
    };
    let process = unsafe {
        OpenProcess(
            PROCESS_TERMINATE
                | PROCESS_QUERY_LIMITED_INFORMATION
                | PROCESS_ACCESS_RIGHTS(0x0010_0000),
            false,
            expected.process_id,
        )
    }
    .map_err(|error| AppError::new(format!("打开 PID {} 失败：{error}", expected.process_id)))?;
    let _process = HandleGuard(process);
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    if !unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) }
        .as_bool()
    {
        return Err(AppError::new(format!(
            "无法复核 PID {} 的启动时间：{}",
            expected.process_id,
            windows::core::Error::from_win32()
        )));
    }
    let start_time = filetime_ticks(creation);
    let mut image = vec![0u16; 32768];
    let mut image_length = image.len() as u32;
    if !unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR::from_raw(image.as_mut_ptr()),
            &mut image_length,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "无法复核 PID {} 的映像路径：{}",
            expected.process_id,
            windows::core::Error::from_win32()
        )));
    }
    let image_path = String::from_utf16_lossy(&image[..image_length as usize]);
    if expected.start_time_ticks != Some(start_time)
        || expected
            .image_path
            .as_deref()
            .map_or(true, |path| !path.eq_ignore_ascii_case(&image_path))
    {
        return Err(AppError::new(format!(
            "PID {} 的进程身份已变化，未结束。",
            expected.process_id
        )));
    }
    if !unsafe { TerminateProcess(process, 1) }.as_bool() {
        return Err(AppError::new(format!(
            "结束 PID {} 失败：{}",
            expected.process_id,
            windows::core::Error::from_win32()
        )));
    }
    Ok(unsafe { WaitForSingleObject(process, timeout_milliseconds) } == WAIT_OBJECT_0)
}

#[cfg(not(windows))]
fn terminate_process_and_wait(
    _expected: &ProcessSnapshot,
    _timeout_milliseconds: u32,
) -> Result<bool, AppError> {
    Err(AppError::new("进程结束目前仅支持 Windows。"))
}

#[cfg(windows)]
fn collect_process_snapshot() -> Result<Vec<ProcessSnapshot>, AppError> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| AppError::new(format!("创建进程快照失败：{error}")))?;
    let _snapshot = HandleGuard(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if !unsafe { Process32FirstW(snapshot, &mut entry) }.as_bool() {
        return Err(AppError::new(format!(
            "读取进程快照失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let mut processes = Vec::new();
    loop {
        let name = String::from_utf16_lossy(
            &entry.szExeFile[..entry
                .szExeFile
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(entry.szExeFile.len())],
        );
        let process_id = entry.th32ProcessID;
        let mut process = ProcessSnapshot {
            process_id,
            name,
            start_time_ticks: None,
            image_path: None,
            parent_process_id: Some(entry.th32ParentProcessID),
            cpu_time_ticks: None,
            private_bytes: None,
            working_set_bytes: None,
        };
        if let Ok(handle) = unsafe {
            OpenProcess(
                PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
                false,
                process_id,
            )
        } {
            let _process = HandleGuard(handle);
            let mut image = vec![0u16; 32768];
            let mut image_length = image.len() as u32;
            if unsafe {
                QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR::from_raw(image.as_mut_ptr()),
                    &mut image_length,
                )
            }
            .as_bool()
            {
                process.image_path =
                    Some(String::from_utf16_lossy(&image[..image_length as usize]));
            }
            let mut creation = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) }
                .as_bool()
            {
                process.start_time_ticks = Some(filetime_ticks(creation));
                process.cpu_time_ticks =
                    Some(filetime_ticks(kernel).saturating_add(filetime_ticks(user)));
            }
            let mut memory = PROCESS_MEMORY_COUNTERS_EX {
                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
                ..Default::default()
            };
            if unsafe {
                GetProcessMemoryInfo(
                    handle,
                    &mut memory as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
                    memory.cb,
                )
            }
            .as_bool()
            {
                process.private_bytes = Some(memory.PrivateUsage as u64);
                process.working_set_bytes = Some(memory.WorkingSetSize as u64);
            }
        }
        processes.push(process);
        entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if !unsafe { Process32NextW(snapshot, &mut entry) }.as_bool() {
            break;
        }
    }
    Ok(processes)
}

#[cfg(not(windows))]
fn collect_process_snapshot() -> Result<Vec<ProcessSnapshot>, AppError> {
    Err(AppError::new("进程快照采集目前仅支持 Windows。"))
}

#[cfg(windows)]
fn logical_processor_count() -> Result<u32, AppError> {
    let mut information = windows::Win32::System::SystemInformation::SYSTEM_INFO::default();
    unsafe { windows::Win32::System::SystemInformation::GetSystemInfo(&mut information) };
    if information.dwNumberOfProcessors == 0 {
        Err(AppError::new("无法读取逻辑处理器数量。"))
    } else {
        Ok(information.dwNumberOfProcessors)
    }
}

#[cfg(not(windows))]
fn logical_processor_count() -> Result<u32, AppError> {
    Err(AppError::new("逻辑处理器数量采集目前仅支持 Windows。"))
}

#[cfg(windows)]
fn physical_memory_bytes() -> Result<u64, AppError> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if !unsafe { GlobalMemoryStatusEx(&mut status) }.as_bool() {
        return Err(AppError::new(format!(
            "读取物理内存总量失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    Ok(status.ullTotalPhys)
}

#[cfg(not(windows))]
fn physical_memory_bytes() -> Result<u64, AppError> {
    Err(AppError::new("物理内存采集目前仅支持 Windows。"))
}

#[cfg(windows)]
fn verify_authenticode(image_path: &str) -> ProcessSignature {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
        WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
        WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };
    let path = Path::new(image_path);
    let hash_before = match crate::sha256::sha256_file(path) {
        Ok(hash) => hash,
        Err(error) => return signature(SignatureStatus::Unknown, error.to_string(), None),
    };
    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: windows::core::PCWSTR::from_raw(wide_path.as_ptr()),
        hFile: Default::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let trust_result = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut _,
        )
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    let _ = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut _,
        )
    };
    let hash_after = crate::sha256::sha256_file(path);
    let hash = match hash_after {
        Ok(hash) if hash.eq_ignore_ascii_case(&hash_before) => hash,
        Ok(_) => {
            return signature(
                SignatureStatus::Unknown,
                "签名检查期间文件内容发生变化。".to_owned(),
                None,
            );
        }
        Err(error) => return signature(SignatureStatus::Unknown, error.to_string(), None),
    };
    let (status, message) = map_trust_result(trust_result as u32);
    signature(status, message, Some(hash))
}

#[cfg(windows)]
fn map_trust_result(code: u32) -> (SignatureStatus, String) {
    match code {
        0 => (SignatureStatus::Valid, "签名有效且受信任。".to_owned()),
        0x800B0100 => (
            SignatureStatus::NotSigned,
            "文件没有可识别的 Authenticode 签名。".to_owned(),
        ),
        0x80096010 => (
            SignatureStatus::HashMismatch,
            "签名摘要与当前文件内容不匹配。".to_owned(),
        ),
        0x800B0004 | 0x800B0101 | 0x800B0109 | 0x800B010C => (
            SignatureStatus::NotTrusted,
            format!("Windows 信任验证失败：0x{code:08X}。"),
        ),
        _ => (
            SignatureStatus::Unknown,
            format!("Windows 无法确定签名状态：0x{code:08X}。"),
        ),
    }
}

#[cfg(not(windows))]
fn verify_authenticode(_image_path: &str) -> ProcessSignature {
    signature(
        SignatureStatus::Unknown,
        "Authenticode 校验目前仅支持 Windows。".to_owned(),
        None,
    )
}

fn signature(
    status: SignatureStatus,
    message: String,
    file_hash: Option<String>,
) -> ProcessSignature {
    ProcessSignature {
        status,
        message,
        file_hash,
    }
}

#[cfg(windows)]
fn filetime_ticks(filetime: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(filetime.dwHighDateTime) << 32) | u64::from(filetime.dwLowDateTime)
}

#[cfg(windows)]
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(all(test, windows))]
mod tests {
    use super::{
        executable_from_startup_command, map_trust_result, resolve_persistence_target,
        run_registry_references, HighResourceProcessProvider, ProcessRemediationProvider,
        WindowsProcessProvider, WindowsProcessRemediationProvider,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::high_resource_process::{ProcessDirectoryPreview, SignatureStatus};

    #[test]
    fn maps_signature_verification_errors_without_promoting_unknown_to_candidate() {
        assert_eq!(map_trust_result(0).0, SignatureStatus::Valid);
        assert_eq!(map_trust_result(0x800B0100).0, SignatureStatus::NotSigned);
        assert_eq!(
            map_trust_result(0x80096010).0,
            SignatureStatus::HashMismatch
        );
        assert_eq!(map_trust_result(0x800B0109).0, SignatureStatus::NotTrusted);
        assert_eq!(map_trust_result(0x80070005).0, SignatureStatus::Unknown);
    }

    #[test]
    fn refuses_to_terminate_a_candidate_without_a_verified_eligible_signature() {
        let candidate = app_core::high_resource_process::HighResourceCandidate {
            process_id: 1,
            name: "fixture".to_owned(),
            start_time_ticks: 1,
            image_path: "C:\\fixture.exe".to_owned(),
            parent_process_id: None,
            cpu_percent: 0.0,
            private_bytes: None,
            signature: app_core::high_resource_process::ProcessSignature {
                status: SignatureStatus::Unknown,
                message: "unknown".to_owned(),
                file_hash: None,
            },
            candidate_eligible: false,
        };
        let error = WindowsProcessRemediationProvider
            .terminate_candidate(&candidate, "C:\\AntiDefender")
            .expect_err("unverified candidates must be rejected before process access");
        assert!(error.to_string().contains("不是已核验的异常签名候选"));
    }

    #[test]
    fn refuses_unremovable_or_mismatched_persistence_references_before_mutation() {
        let current_image = std::env::current_exe()
            .expect("current test image")
            .to_string_lossy()
            .into_owned();
        let provider = WindowsProcessRemediationProvider;
        let cancellation = CancellationToken::default();
        let unremovable = app_core::high_resource_process::ProcessPersistenceReference {
            process_id: std::process::id(),
            image_path: current_image.clone(),
            kind: app_core::high_resource_process::ProcessPersistenceKind::ScheduledTask,
            location: r"\fixture\task".to_owned(),
            name: "task".to_owned(),
            resolved_target: current_image.clone(),
            fingerprint: "[]".to_owned(),
            removable: false,
        };
        let error = provider
            .remove_persistence_reference(&unremovable, &cancellation)
            .expect_err("non-removable references must be rejected before system access");
        assert!(error.to_string().contains("尚未开放移除"));

        let mismatched = app_core::high_resource_process::ProcessPersistenceReference {
            process_id: std::process::id(),
            image_path: current_image,
            kind: app_core::high_resource_process::ProcessPersistenceKind::RegistryValue,
            location: r"HKCU64\Software\Microsoft\Windows\CurrentVersion\Run\fixture".to_owned(),
            name: "fixture".to_owned(),
            resolved_target: r"C:\different.exe".to_owned(),
            fingerprint: "1|value".to_owned(),
            removable: true,
        };
        let error = provider
            .remove_persistence_reference(&mismatched, &cancellation)
            .expect_err("references for another executable must never be removed");
        assert!(error.to_string().contains("不匹配，拒绝移除"));
    }

    #[test]
    fn refuses_to_remove_a_protected_directory_before_accessing_the_filesystem() {
        let preview = ProcessDirectoryPreview {
            image_path: "C:\\fixture\\sample.exe".to_owned(),
            parent_directory: "C:\\fixture".to_owned(),
            items: Vec::new(),
            file_count: 0,
            directory_count: 0,
            total_bytes: 0,
            protected: true,
        };
        let error = WindowsProcessRemediationProvider
            .remove_parent_directory(&preview, "C:\\AntiDefender", &[1])
            .expect_err("protected directories must be rejected without touching disk");
        assert!(error.to_string().contains("属于保护路径"));
    }

    #[test]
    fn reads_the_current_process_and_host_resource_counts() {
        let provider = WindowsProcessProvider;
        let processes = provider.snapshot().expect("read Windows process snapshot");
        let current = processes
            .iter()
            .find(|process| process.process_id == std::process::id())
            .expect("current process is present in Toolhelp snapshot");
        assert!(current.start_time_ticks.is_some());
        assert!(current
            .image_path
            .as_deref()
            .is_some_and(|path| !path.is_empty()));
        assert!(provider.logical_processor_count().unwrap() > 0);
        assert!(provider.physical_memory_bytes().unwrap() > 0);
    }

    #[test]
    fn previews_directory_items_without_following_any_mutation_path() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-directory-preview-{}",
            std::process::id()
        ));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).expect("create preview fixture");
        let image = root.join("sample.exe");
        std::fs::write(&image, b"fixture image").expect("write image fixture");
        std::fs::write(nested.join("data.bin"), b"fixture data").expect("write data fixture");
        let tool_root = std::env::current_exe()
            .expect("test executable path")
            .parent()
            .expect("test executable directory")
            .to_string_lossy()
            .into_owned();
        let preview = WindowsProcessRemediationProvider
            .preview(
                &image.to_string_lossy(),
                &tool_root,
                &CancellationToken::default(),
            )
            .expect("read-only directory preview");
        assert!(!preview.protected);
        assert_eq!(preview.file_count, 2);
        assert_eq!(preview.directory_count, 1);
        assert_eq!(preview.total_bytes, 25);
        assert!(preview.items.iter().all(|item| !item.is_reparse_point));
        let protected_preview = WindowsProcessRemediationProvider
            .preview(
                &image.to_string_lossy(),
                &root.to_string_lossy(),
                &CancellationToken::default(),
            )
            .expect("protected directory preview");
        assert!(protected_preview.protected);
        assert!(protected_preview.items.is_empty());
        std::fs::remove_dir_all(root).expect("remove preview fixture");
    }

    #[test]
    fn extracts_only_the_executable_from_startup_commands() {
        assert_eq!(
            executable_from_startup_command(r#""C:\Program Files\Risk\agent.exe" --quiet"#),
            Some(r"C:\Program Files\Risk\agent.exe".to_owned())
        );
        assert_eq!(
            executable_from_startup_command(r"C:\Program Files\Risk\agent.exe --quiet"),
            Some(r"C:\Program Files\Risk\agent.exe".to_owned())
        );
        assert_eq!(executable_from_startup_command("--no-image"), None);
    }

    #[test]
    fn resolves_nt_style_and_system_root_executable_paths() {
        let image = std::env::current_exe().expect("current test image");
        let nt_path = format!(r#""\??\{}" --service"#, image.display());
        assert!(resolve_persistence_target(&nt_path).is_some());
        assert!(resolve_persistence_target(r"\SystemRoot\System32\cmd.exe").is_some());
    }

    #[test]
    fn reads_run_registry_references_without_mutating_them() {
        let image = std::env::current_exe().expect("current test image");
        let image = image.to_string_lossy();
        let references =
            run_registry_references(std::process::id(), &image, &CancellationToken::default())
                .expect("read Run and RunOnce references");
        assert!(references.iter().all(|reference| {
            reference.process_id == std::process::id()
                && reference.resolved_target.eq_ignore_ascii_case(&image)
                && reference.removable
        }));
    }

    #[test]
    fn reads_all_migrated_persistence_sources_without_mutation() {
        let image = std::env::current_exe().expect("current test image");
        let image = image.to_string_lossy();
        let references = WindowsProcessRemediationProvider
            .persistence_references(std::process::id(), &image, &CancellationToken::default())
            .expect("read registry, Startup shortcuts, services, and scheduled tasks");
        assert!(references.iter().all(|reference| {
            reference.process_id == std::process::id()
                && reference.resolved_target.eq_ignore_ascii_case(&image)
        }));
    }
}
