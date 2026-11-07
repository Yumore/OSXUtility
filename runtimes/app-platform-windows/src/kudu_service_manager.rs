use app_core::kudu_service_manager::{
    lookup_service_safety, summarize_service_scan, validate_service_change,
    validate_service_restore, KuduServiceManagerProvider, ServiceChangeResult,
    ServiceRecoveryEntry, ServiceRecoveryListing, ServiceRecoveryState, ServiceRecoveryStatus,
    ServiceScanReport, ServiceStartType, ServiceStatus, WindowsService,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduServiceManager;

impl KuduServiceManagerProvider for WindowsKuduServiceManager {
    fn scan(&self) -> Result<ServiceScanReport, String> {
        #[cfg(windows)]
        {
            scan_services()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 服务管理仅支持 Windows。".to_owned())
        }
    }

    fn apply(
        &self,
        snapshot: &ServiceScanReport,
        name: &str,
        target: ServiceStartType,
    ) -> Result<ServiceChangeResult, String> {
        #[cfg(windows)]
        {
            apply_service_change(snapshot, name, target)
        }
        #[cfg(not(windows))]
        {
            let _ = (snapshot, name, target);
            Err("Kudu 服务管理仅支持 Windows。".to_owned())
        }
    }

    fn list_recovery(&self) -> Result<ServiceRecoveryListing, String> {
        #[cfg(windows)]
        {
            list_service_recovery()
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 服务管理仅支持 Windows。".to_owned())
        }
    }

    fn restore(&self, id: &str) -> Result<ServiceChangeResult, String> {
        #[cfg(windows)]
        {
            restore_service_change(id)
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Err("Kudu 服务管理仅支持 Windows。".to_owned())
        }
    }

    fn remove_recovery(&self, id: &str) -> Result<ServiceChangeResult, String> {
        #[cfg(windows)]
        {
            remove_service_recovery(id)
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Err("Kudu 服务管理仅支持 Windows。".to_owned())
        }
    }
}

#[cfg(windows)]
struct ServiceHandle(windows::Win32::Security::SC_HANDLE);

#[cfg(windows)]
impl Drop for ServiceHandle {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::System::Services::CloseServiceHandle(self.0) };
    }
}

#[cfg(windows)]
fn scan_services() -> Result<ServiceScanReport, String> {
    use std::collections::BTreeMap;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_MORE_DATA;
    use windows::Win32::System::Services::{
        EnumServicesStatusExW, OpenSCManagerW, ENUM_SERVICE_STATUS_PROCESSW, SC_ENUM_PROCESS_INFO,
        SC_MANAGER_CONNECT, SC_MANAGER_ENUMERATE_SERVICE, SERVICE_STATE_ALL, SERVICE_WIN32,
    };

    // EnumServicesStatusExW limits each result buffer to 256 KiB; larger RPC buffers fail.
    const MAX_ENUM_BUFFER: usize = 256 * 1024;
    const MAX_SERVICE_COUNT: usize = 20_000;
    let manager = ServiceHandle(
        unsafe {
            OpenSCManagerW(
                None,
                None,
                SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE,
            )
        }
        .map_err(|error| format!("打开 Windows 服务管理器失败：{error}"))?,
    );
    let mut buffer = vec![0u8; MAX_ENUM_BUFFER];
    let mut resume = 0u32;
    let mut services = Vec::new();
    let mut warnings = Vec::new();
    let mut truncated = false;
    loop {
        let mut needed = 0u32;
        let mut returned = 0u32;
        let success = unsafe {
            EnumServicesStatusExW(
                manager.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(&mut buffer),
                &mut needed,
                &mut returned,
                Some(&mut resume),
                PCWSTR::null(),
            )
        }
        .as_bool();
        let error = unsafe { windows::Win32::Foundation::GetLastError() };
        let row_size = std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>();
        if returned as usize > buffer.len() / row_size {
            truncated = true;
            warnings.push("服务枚举结果超过缓冲区边界。".to_owned());
            break;
        }
        for index in 0..returned as usize {
            if services.len() >= MAX_SERVICE_COUNT {
                truncated = true;
                warnings.push("服务数量超过 20000 条，扫描已停止。".to_owned());
                break;
            }
            let row = unsafe {
                std::ptr::read_unaligned(
                    buffer
                        .as_ptr()
                        .add(index * row_size)
                        .cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                )
            };
            let name = match read_buffer_string(&buffer, row.lpServiceName, 256) {
                Ok(name) if !name.is_empty() => name,
                Ok(_) | Err(_) => {
                    truncated = true;
                    continue;
                }
            };
            let display_name = read_buffer_string(&buffer, row.lpDisplayName, 4096)
                .unwrap_or_else(|_| name.clone());
            match read_service(
                &manager,
                &name,
                &display_name,
                row.ServiceStatusProcess.dwCurrentState.0,
            ) {
                Ok(service) => services.push(service),
                Err(error) => {
                    truncated = true;
                    if warnings.len() < 20 {
                        warnings.push(format!("{name}：{error}"));
                    }
                }
            }
        }
        if truncated && services.len() >= MAX_SERVICE_COUNT {
            break;
        }
        if success {
            break;
        }
        if error != ERROR_MORE_DATA {
            truncated = true;
            warnings.push(format!("枚举服务中断：Windows 错误 {}。", error.0));
            break;
        }
        if returned == 0 {
            truncated = true;
            warnings.push(format!(
                "单条服务超过 256 KiB 枚举上限（还需 {needed} 字节）。"
            ));
            break;
        }
    }
    let positions = services
        .iter()
        .enumerate()
        .map(|(index, service)| (service.name.to_ascii_lowercase(), index))
        .collect::<BTreeMap<_, _>>();
    let dependencies = services
        .iter()
        .map(|service| (service.name.clone(), service.depends_on.clone()))
        .collect::<Vec<_>>();
    for (name, depends_on) in dependencies {
        for dependency in depends_on {
            if let Some(&index) = positions.get(&dependency.to_ascii_lowercase()) {
                services[index].dependents.push(name.clone());
            }
        }
    }
    services.sort_by(|left, right| {
        left.display_name
            .to_lowercase()
            .cmp(&right.display_name.to_lowercase())
    });
    Ok(summarize_service_scan(services, truncated, warnings))
}

#[cfg(windows)]
fn read_service(
    manager: &ServiceHandle,
    name: &str,
    display_name: &str,
    status_code: u32,
) -> Result<WindowsService, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{OpenServiceW, SERVICE_QUERY_CONFIG};
    let wide = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let native = unsafe { OpenServiceW(manager.0, PCWSTR(wide.as_ptr()), SERVICE_QUERY_CONFIG) }
        .map(ServiceHandle)
        .map_err(|error| error.to_string())
        .and_then(|handle| {
            let (start_type, binary_path, depends_on) = query_service_config(&handle)?;
            let start_type =
                if start_type == ServiceStartType::Automatic && query_delayed_start(&handle) {
                    ServiceStartType::AutomaticDelayed
                } else {
                    start_type
                };
            Ok((
                start_type,
                binary_path,
                depends_on,
                query_description(&handle).unwrap_or_default(),
            ))
        });
    let (start_type, binary_path, depends_on, description, read_restricted) = match native {
        Ok((start_type, binary_path, depends_on, description)) => {
            (start_type, binary_path, depends_on, description, false)
        }
        Err(native_error) => {
            let (start_type, binary_path, depends_on, description) = query_service_registry(name)
                .map_err(|fallback_error| {
                format!("服务配置不可读取（{native_error}）；注册表回退也失败：{fallback_error}")
            })?;
            (start_type, binary_path, depends_on, description, true)
        }
    };
    let safety = lookup_service_safety(name);
    let lower_path = binary_path.to_ascii_lowercase();
    Ok(WindowsService {
        name: name.to_owned(),
        display_name: display_name.to_owned(),
        description,
        status: match status_code {
            4 => ServiceStatus::Running,
            1 => ServiceStatus::Stopped,
            2 => ServiceStatus::StartPending,
            3 => ServiceStatus::StopPending,
            7 => ServiceStatus::Paused,
            _ => ServiceStatus::Unknown,
        },
        start_type,
        safety: safety.safety,
        category: safety.category,
        safety_note: safety.note,
        is_microsoft: binary_path.is_empty()
            || lower_path.contains("windows")
            || lower_path.contains("microsoft"),
        read_restricted,
        depends_on,
        dependents: Vec::new(),
    })
}

#[cfg(windows)]
fn query_service_registry(
    name: &str,
) -> Result<(ServiceStartType, String, Vec<String>, String), String> {
    use windows::Win32::System::Registry::{
        RRF_NOEXPAND, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ,
    };
    if name.is_empty()
        || name.len() > 256
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-')
        })
    {
        return Err("服务名称不适合注册表回退读取。".to_owned());
    }
    let start = registry_service_value(name, "Start", RRF_RT_REG_DWORD)?
        .ok_or_else(|| "注册表缺少 Start 值。".to_owned())?;
    if start.len() != 4 {
        return Err("服务 Start 值长度无效。".to_owned());
    }
    let start = u32::from_le_bytes(start[..4].try_into().expect("长度已检查"));
    let mut start_type = match start {
        0 => ServiceStartType::Boot,
        1 => ServiceStartType::System,
        2 => ServiceStartType::Automatic,
        3 => ServiceStartType::Manual,
        4 => ServiceStartType::Disabled,
        _ => ServiceStartType::Unknown,
    };
    if start_type == ServiceStartType::Automatic
        && registry_service_value(name, "DelayedAutoStart", RRF_RT_REG_DWORD)?.is_some_and(
            |bytes| {
                bytes.len() == 4
                    && u32::from_le_bytes(bytes[..4].try_into().expect("长度已检查")) == 1
            },
        )
    {
        start_type = ServiceStartType::AutomaticDelayed;
    }
    let string_type = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let binary_path = registry_service_value(name, "ImagePath", string_type)?
        .map(|bytes| decode_registry_string(&bytes))
        .transpose()?
        .unwrap_or_default();
    let description = registry_service_value(name, "Description", string_type)?
        .map(|bytes| decode_registry_string(&bytes))
        .transpose()?
        .unwrap_or_default();
    let depends_on = registry_service_value(name, "DependOnService", RRF_RT_REG_MULTI_SZ)?
        .map(|bytes| decode_registry_multi_string(&bytes))
        .transpose()?
        .unwrap_or_default();
    Ok((start_type, binary_path, depends_on, description))
}

#[cfg(windows)]
fn registry_service_value(
    name: &str,
    value: &str,
    flags: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
) -> Result<Option<Vec<u8>>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE};
    let path = format!("SYSTEM\\CurrentControlSet\\Services\\{name}")
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    let value = value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut required = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            None,
            Some(&mut required),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status.0 != 0 {
        return Err(format!("读取注册表服务值失败：Win32 {}。", status.0));
    }
    if required > 64 * 1024 {
        return Err("服务注册表值超过 64 KiB 上限。".to_owned());
    }
    let mut bytes = vec![0u8; required as usize];
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(path.as_ptr()),
            PCWSTR(value.as_ptr()),
            flags,
            None,
            Some(bytes.as_mut_ptr().cast()),
            Some(&mut required),
        )
    };
    if status.0 != 0 {
        return Err(format!("读取注册表服务值失败：Win32 {}。", status.0));
    }
    bytes.truncate(required as usize);
    Ok(Some(bytes))
}

#[cfg(windows)]
fn decode_registry_string(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() % 2 != 0 {
        return Err("服务注册表字符串 UTF-16 长度无效。".to_owned());
    }
    let units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16(&units[..end]).map_err(|_| "服务注册表字符串 UTF-16 无效。".to_owned())
}

#[cfg(windows)]
fn decode_registry_multi_string(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() % 2 != 0 {
        return Err("服务依赖列表 UTF-16 长度无效。".to_owned());
    }
    let units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    let mut result = Vec::new();
    let mut start = 0usize;
    for (index, unit) in units.iter().enumerate() {
        if *unit != 0 {
            continue;
        }
        if index == start {
            return Ok(result);
        }
        let value = String::from_utf16(&units[start..index])
            .map_err(|_| "服务依赖名称 UTF-16 无效。".to_owned())?;
        if !value.starts_with('+') {
            result.push(value);
        }
        start = index + 1;
    }
    Err("服务依赖列表未终止。".to_owned())
}

#[cfg(windows)]
fn query_service_config(
    handle: &ServiceHandle,
) -> Result<(ServiceStartType, String, Vec<String>), String> {
    use windows::Win32::System::Services::{QueryServiceConfigW, QUERY_SERVICE_CONFIGW};
    let mut required = 0u32;
    let _ = unsafe { QueryServiceConfigW(handle.0, None, 0, &mut required) };
    if required < std::mem::size_of::<QUERY_SERVICE_CONFIGW>() as u32 || required > 1024 * 1024 {
        return Err("服务配置大小无效或超出 1 MiB 上限。".to_owned());
    }
    let mut buffer = vec![0u8; required as usize];
    if !unsafe {
        QueryServiceConfigW(
            handle.0,
            Some(buffer.as_mut_ptr().cast()),
            buffer.len() as u32,
            &mut required,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务配置失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let config =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()) };
    let start_type = match config.dwStartType.0 {
        0 => ServiceStartType::Boot,
        1 => ServiceStartType::System,
        2 => ServiceStartType::Automatic,
        3 => ServiceStartType::Manual,
        4 => ServiceStartType::Disabled,
        _ => ServiceStartType::Unknown,
    };
    let binary_path = read_buffer_string(&buffer, config.lpBinaryPathName, 32_768)?;
    let dependencies = read_buffer_multi_string(&buffer, config.lpDependencies, 4096)?
        .into_iter()
        .filter(|dependency| !dependency.starts_with('+'))
        .collect();
    Ok((start_type, binary_path, dependencies))
}

#[cfg(windows)]
fn query_delayed_start(handle: &ServiceHandle) -> bool {
    use windows::Win32::System::Services::{
        QueryServiceConfig2W, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
        SERVICE_DELAYED_AUTO_START_INFO,
    };
    let mut buffer = [0u8; std::mem::size_of::<SERVICE_DELAYED_AUTO_START_INFO>()];
    let mut required = 0u32;
    unsafe {
        QueryServiceConfig2W(
            handle.0,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            Some(&mut buffer),
            &mut required,
        )
    }
    .as_bool()
        && unsafe {
            std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_DELAYED_AUTO_START_INFO>())
        }
        .fDelayedAutostart
        .as_bool()
}

#[cfg(windows)]
fn query_description(handle: &ServiceHandle) -> Result<String, String> {
    use windows::Win32::System::Services::{
        QueryServiceConfig2W, SERVICE_CONFIG_DESCRIPTION, SERVICE_DESCRIPTIONW,
    };
    let mut required = 0u32;
    let _ =
        unsafe { QueryServiceConfig2W(handle.0, SERVICE_CONFIG_DESCRIPTION, None, &mut required) };
    if required < std::mem::size_of::<SERVICE_DESCRIPTIONW>() as u32 || required > 64 * 1024 {
        return Ok(String::new());
    }
    let mut buffer = vec![0u8; required as usize];
    if !unsafe {
        QueryServiceConfig2W(
            handle.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(&mut buffer),
            &mut required,
        )
    }
    .as_bool()
    {
        return Ok(String::new());
    }
    let description =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_DESCRIPTIONW>()) };
    read_buffer_string(&buffer, description.lpDescription, 32_768)
}

#[cfg(windows)]
fn buffer_units(
    buffer: &[u8],
    pointer: windows::core::PWSTR,
    limit: usize,
) -> Result<Vec<u16>, String> {
    if pointer.is_null() {
        return Ok(Vec::new());
    }
    let base = buffer.as_ptr() as usize;
    let offset = (pointer.0 as usize)
        .checked_sub(base)
        .ok_or_else(|| "字符串指针不在服务响应缓冲区内。".to_owned())?;
    if offset >= buffer.len() || offset % 2 != 0 {
        return Err("服务字符串指针无效。".to_owned());
    }
    Ok(buffer[offset..]
        .chunks_exact(2)
        .take(limit)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

#[cfg(windows)]
fn read_buffer_string(
    buffer: &[u8],
    pointer: windows::core::PWSTR,
    limit: usize,
) -> Result<String, String> {
    if pointer.is_null() {
        return Ok(String::new());
    }
    let units = buffer_units(buffer, pointer, limit)?;
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .ok_or_else(|| "服务字符串未在边界内终止。".to_owned())?;
    Ok(String::from_utf16_lossy(&units[..end]))
}

#[cfg(windows)]
fn read_buffer_multi_string(
    buffer: &[u8],
    pointer: windows::core::PWSTR,
    limit: usize,
) -> Result<Vec<String>, String> {
    if pointer.is_null() {
        return Ok(Vec::new());
    }
    let units = buffer_units(buffer, pointer, limit)?;
    let mut values = Vec::new();
    let mut start = 0usize;
    for (index, unit) in units.iter().enumerate() {
        if *unit != 0 {
            continue;
        }
        if index == start {
            return Ok(values);
        }
        values.push(String::from_utf16_lossy(&units[start..index]));
        start = index + 1;
    }
    Err("服务依赖列表未在边界内终止。".to_owned())
}

#[cfg(windows)]
fn apply_service_change(
    snapshot: &ServiceScanReport,
    name: &str,
    target: ServiceStartType,
) -> Result<ServiceChangeResult, String> {
    let original = validate_service_change(snapshot, name, target)?;
    let current = scan_services()?;
    let fresh = validate_service_change(&current, name, target)?;
    if fresh.start_type != original.start_type
        || fresh.status != original.status
        || fresh.dependents != original.dependents
        || fresh.safety != original.safety
    {
        return Err("服务状态或依赖关系已变化，请重新扫描。".to_owned());
    }
    let handle = open_service_for_change(name)?;
    let before = query_recovery_state(&handle)?;
    if before.start_type != original.start_type
        || before.running != (original.status == ServiceStatus::Running)
    {
        return Err("服务状态已变化，请重新扫描。".to_owned());
    }
    let after = ServiceRecoveryState {
        start_type: target,
        delayed_auto_start: match target {
            ServiceStartType::Automatic => false,
            ServiceStartType::AutomaticDelayed => true,
            _ => before.delayed_auto_start,
        },
        running: match target {
            ServiceStartType::Disabled => false,
            ServiceStartType::Automatic | ServiceStartType::AutomaticDelayed => true,
            _ => before.running,
        },
    };
    let mut entry = ServiceRecoveryEntry {
        id: new_recovery_id()?,
        name: name.to_owned(),
        before,
        after,
        status: ServiceRecoveryStatus::Pending,
        created_unix_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis(),
    };
    save_service_recovery(&entry, true)?;
    let outcome = set_recovery_state(&handle, &entry.after);
    if outcome.is_err() {
        if let Ok(actual) = query_recovery_state(&handle) {
            entry.after = actual;
        }
    }
    entry.status = if outcome.is_ok() {
        ServiceRecoveryStatus::Ready
    } else {
        ServiceRecoveryStatus::Failed
    };
    let journal_outcome = save_service_recovery(&entry, false);
    match (outcome, journal_outcome) {
        (Ok(()), Ok(())) => Ok(ServiceChangeResult {
            name: name.to_owned(),
            recovery_id: entry.id,
            message: "服务启动类型已调整，恢复记录已保存。".to_owned(),
        }),
        (Err(error), _) => Err(format!("服务操作未完成；恢复记录 {}：{error}", entry.id)),
        (Ok(()), Err(error)) => Err(format!(
            "服务已修改，但更新恢复记录失败（{}）：{error}",
            entry.id
        )),
    }
}

#[cfg(windows)]
fn restore_service_change(id: &str) -> Result<ServiceChangeResult, String> {
    let mut entry = load_service_recovery(id)?;
    if !matches!(
        entry.status,
        ServiceRecoveryStatus::Ready
            | ServiceRecoveryStatus::Failed
            | ServiceRecoveryStatus::Pending
    ) {
        return Err("该恢复记录不能执行恢复。".to_owned());
    }
    let current = scan_services()?;
    if current.truncated {
        return Err("服务扫描不完整，拒绝恢复。".to_owned());
    }
    let service = current
        .services
        .iter()
        .find(|service| service.name.eq_ignore_ascii_case(&entry.name))
        .ok_or_else(|| "恢复目标服务已不存在。".to_owned())?;
    if service.read_restricted {
        return Err("恢复目标服务配置受限。".to_owned());
    }
    let handle = open_service_for_change(&entry.name)?;
    let state = query_recovery_state(&handle)?;
    if state == entry.before {
        entry.status = ServiceRecoveryStatus::Restored;
        save_service_recovery(&entry, false)?;
        return Ok(ServiceChangeResult {
            name: entry.name,
            recovery_id: entry.id,
            message: "服务已处于原状态，恢复记录已归档。".to_owned(),
        });
    }
    validate_service_restore(&current, &entry.name, entry.before.start_type)?;
    if state != entry.after {
        return Err("服务状态与恢复记录不一致；拒绝覆盖后续变更。".to_owned());
    }
    set_recovery_state(&handle, &entry.before)?;
    entry.status = ServiceRecoveryStatus::Restored;
    save_service_recovery(&entry, false)?;
    Ok(ServiceChangeResult {
        name: entry.name,
        recovery_id: entry.id,
        message: "已恢复服务启动类型和运行状态。".to_owned(),
    })
}

#[cfg(windows)]
fn open_service_for_change(name: &str) -> Result<ServiceHandle, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{
        OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CHANGE_CONFIG,
        SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_STOP,
    };
    let manager = ServiceHandle(
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }
            .map_err(|error| format!("打开服务管理器失败：{error}"))?,
    );
    let wide = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(wide.as_ptr()),
            SERVICE_CHANGE_CONFIG
                | SERVICE_QUERY_CONFIG
                | SERVICE_QUERY_STATUS
                | SERVICE_START
                | SERVICE_STOP,
        )
    }
    .map(ServiceHandle)
    .map_err(|error| format!("打开服务 {name} 的写入权限失败：{error}"))
}

#[cfg(windows)]
fn query_recovery_state(handle: &ServiceHandle) -> Result<ServiceRecoveryState, String> {
    use windows::Win32::System::Services::{
        QueryServiceConfig2W, QueryServiceStatusEx, SC_STATUS_PROCESS_INFO,
        SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_RUNNING,
        SERVICE_STATUS_PROCESS, SERVICE_STOPPED,
    };
    let (start_type, _, _) = query_service_config(handle)?;
    if matches!(
        start_type,
        ServiceStartType::Boot | ServiceStartType::System | ServiceStartType::Unknown
    ) {
        return Err("驱动或未知启动类型不支持恢复记录。".to_owned());
    }
    let mut delayed_buffer = [0u8; std::mem::size_of::<SERVICE_DELAYED_AUTO_START_INFO>()];
    let mut needed = 0;
    if !unsafe {
        QueryServiceConfig2W(
            handle.0,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            Some(&mut delayed_buffer),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取延迟启动标志失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let delayed = unsafe {
        std::ptr::read_unaligned(
            delayed_buffer
                .as_ptr()
                .cast::<SERVICE_DELAYED_AUTO_START_INFO>(),
        )
    }
    .fDelayedAutostart
    .as_bool();
    let mut status_buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    if !unsafe {
        QueryServiceStatusEx(
            handle.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut status_buffer),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务运行状态失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let status = unsafe {
        std::ptr::read_unaligned(status_buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>())
    };
    if status.dwCurrentState != SERVICE_RUNNING && status.dwCurrentState != SERVICE_STOPPED {
        return Err("服务处于过渡状态，请稍后重试。".to_owned());
    }
    Ok(ServiceRecoveryState {
        start_type: if start_type == ServiceStartType::Automatic && delayed {
            ServiceStartType::AutomaticDelayed
        } else {
            start_type
        },
        delayed_auto_start: delayed,
        running: status.dwCurrentState == SERVICE_RUNNING,
    })
}

#[cfg(windows)]
fn set_recovery_state(handle: &ServiceHandle, target: &ServiceRecoveryState) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::System::Services::{
        ChangeServiceConfig2W, ChangeServiceConfigW, ControlService, QueryServiceStatusEx,
        StartServiceW, SC_STATUS_PROCESS_INFO, SERVICE_AUTO_START,
        SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_CONTROL_STOP,
        SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR,
        SERVICE_NO_CHANGE, SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STATUS_PROCESS,
        SERVICE_STOPPED,
    };
    let current = query_recovery_state(handle)?;
    if target.start_type == ServiceStartType::Disabled && current.running {
        let mut status = SERVICE_STATUS::default();
        if !unsafe { ControlService(handle.0, SERVICE_CONTROL_STOP, &mut status) }.as_bool() {
            return Err(format!(
                "停止服务失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        wait_service_state(handle, SERVICE_STOPPED.0)?;
    }
    let start_type = match target.start_type {
        ServiceStartType::Automatic | ServiceStartType::AutomaticDelayed => SERVICE_AUTO_START,
        ServiceStartType::Manual => SERVICE_DEMAND_START,
        ServiceStartType::Disabled => SERVICE_DISABLED,
        _ => return Err("目标启动类型无效。".to_owned()),
    };
    let null = PCWSTR::null();
    if !unsafe {
        ChangeServiceConfigW(
            handle.0,
            SERVICE_NO_CHANGE,
            start_type,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            null,
            null,
            None,
            null,
            null,
            null,
            null,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "设置服务启动类型失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    if matches!(
        target.start_type,
        ServiceStartType::Automatic | ServiceStartType::AutomaticDelayed
    ) || current.delayed_auto_start != target.delayed_auto_start
    {
        let info = SERVICE_DELAYED_AUTO_START_INFO {
            fDelayedAutostart: BOOL::from(target.delayed_auto_start),
        };
        if !unsafe {
            ChangeServiceConfig2W(
                handle.0,
                SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                Some((&info as *const SERVICE_DELAYED_AUTO_START_INFO).cast()),
            )
        }
        .as_bool()
        {
            return Err(format!(
                "设置延迟启动标志失败：{}",
                windows::core::Error::from_win32()
            ));
        }
    }
    let mut status_buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0;
    if !unsafe {
        QueryServiceStatusEx(
            handle.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut status_buffer),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取服务运行状态失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let status = unsafe {
        std::ptr::read_unaligned(status_buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>())
    };
    if target.running && status.dwCurrentState != SERVICE_RUNNING {
        if !unsafe { StartServiceW(handle.0, None) }.as_bool() {
            return Err(format!(
                "启动服务失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        wait_service_state(handle, SERVICE_RUNNING.0)?;
    } else if !target.running && status.dwCurrentState != SERVICE_STOPPED {
        let mut status = SERVICE_STATUS::default();
        if !unsafe { ControlService(handle.0, SERVICE_CONTROL_STOP, &mut status) }.as_bool() {
            return Err(format!(
                "停止服务失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        wait_service_state(handle, SERVICE_STOPPED.0)?;
    }
    let actual = query_recovery_state(handle)?;
    if &actual != target {
        return Err("服务变更后状态与预期不一致。".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn wait_service_state(handle: &ServiceHandle, expected: u32) -> Result<(), String> {
    use windows::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_STATUS_PROCESS,
    };
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
        let mut needed = 0;
        if !unsafe {
            QueryServiceStatusEx(
                handle.0,
                SC_STATUS_PROCESS_INFO,
                Some(&mut buffer),
                &mut needed,
            )
        }
        .as_bool()
        {
            return Err(format!(
                "等待服务状态失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        let status =
            unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
        if status.dwCurrentState.0 == expected {
            return Ok(());
        }
    }
    Err("等待服务状态超时。".to_owned())
}

#[cfg(windows)]
fn new_recovery_id() -> Result<String, String> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|error| format!("生成恢复编号失败：{error}"))?;
    Ok(random.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(windows)]
fn recovery_directory() -> Result<std::path::PathBuf, String> {
    let root = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| "未设置 LOCALAPPDATA，无法保存服务恢复记录。".to_owned())?;
    let root = std::path::PathBuf::from(root);
    if !root.is_absolute() {
        return Err("LOCALAPPDATA 不是绝对路径。".to_owned());
    }
    let directory = root.join("AntiDefender").join("service-recovery");
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("创建服务恢复目录失败：{error}"))?;
    if std::fs::symlink_metadata(&directory)
        .map_err(|error| error.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("服务恢复目录不允许是链接。".to_owned());
    }
    Ok(directory)
}

#[cfg(windows)]
fn recovery_path(id: &str) -> Result<std::path::PathBuf, String> {
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("恢复记录编号无效。".to_owned());
    }
    Ok(recovery_directory()?.join(format!("{id}.bin")))
}

#[cfg(windows)]
fn protect_recovery_bytes(bytes: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::Memory::LocalFree;
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| "恢复记录过大。")?,
        pbData: bytes.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let success = if decrypt {
        unsafe {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    } else {
        unsafe {
            CryptProtectData(
                &input,
                windows::core::PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if !success.as_bool() {
        return Err(format!(
            "保护或读取服务恢复记录失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let result =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    let _ = unsafe { LocalFree(windows::Win32::Foundation::HLOCAL(output.pbData as isize)) };
    Ok(result)
}

#[cfg(windows)]
fn save_service_recovery(entry: &ServiceRecoveryEntry, create: bool) -> Result<(), String> {
    if create {
        let mut count = 0;
        for file in std::fs::read_dir(recovery_directory()?).map_err(|error| error.to_string())? {
            let file = file.map_err(|error| error.to_string())?;
            if file.file_name().to_string_lossy().ends_with(".bin") {
                count += 1;
                if count >= 5000 {
                    return Err("服务恢复记录已达 5000 条上限。".to_owned());
                }
            }
        }
    }
    save_service_recovery_at(&recovery_path(&entry.id)?, entry, create)
}

#[cfg(windows)]
fn save_service_recovery_at(
    path: &std::path::Path,
    entry: &ServiceRecoveryEntry,
    create: bool,
) -> Result<(), String> {
    use std::io::Write;
    if !create && !path.is_file() {
        return Err("恢复记录已丢失。".to_owned());
    }
    if path.exists()
        && std::fs::symlink_metadata(path)
            .map_err(|error| error.to_string())?
            .file_type()
            .is_symlink()
    {
        return Err("恢复记录不允许是链接。".to_owned());
    }
    let bytes = serde_json::to_vec(entry).map_err(|error| error.to_string())?;
    let sealed = protect_recovery_bytes(&bytes, false)?;
    let temporary = path.with_extension(format!("{}.tmp", new_recovery_id()?));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("创建恢复记录失败：{error}"))?;
    let result = (|| {
        file.write_all(&sealed).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        if create && path.exists() {
            return Err("恢复记录编号冲突。".to_owned());
        }
        std::fs::rename(&temporary, path).map_err(|error| error.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(windows)]
fn load_service_recovery(id: &str) -> Result<ServiceRecoveryEntry, String> {
    load_service_recovery_at(&recovery_path(id)?, id)
}

#[cfg(windows)]
fn load_service_recovery_at(
    path: &std::path::Path,
    id: &str,
) -> Result<ServiceRecoveryEntry, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 64 * 1024 {
        return Err("服务恢复记录文件无效。".to_owned());
    }
    let sealed = std::fs::read(path).map_err(|error| error.to_string())?;
    let bytes = protect_recovery_bytes(&sealed, true)?;
    let entry: ServiceRecoveryEntry =
        serde_json::from_slice(&bytes).map_err(|error| format!("服务恢复记录格式无效：{error}"))?;
    if entry.id != id
        || entry.name.is_empty()
        || entry.name.len() > 256
        || !entry
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
    {
        return Err("服务恢复记录内容无效。".to_owned());
    }
    Ok(entry)
}

#[cfg(windows)]
fn list_service_recovery() -> Result<ServiceRecoveryListing, String> {
    let mut listing = ServiceRecoveryListing::default();
    for file in std::fs::read_dir(recovery_directory()?).map_err(|error| error.to_string())? {
        let file = file.map_err(|error| error.to_string())?;
        let name = file.file_name().to_string_lossy().into_owned();
        if let Some(id) = name.strip_suffix(".bin") {
            match load_service_recovery(id) {
                Ok(entry) => listing.entries.push(entry),
                Err(_) => listing.unreadable_count += 1,
            }
        }
        if listing.entries.len() + listing.unreadable_count >= 5000 {
            break;
        }
    }
    listing
        .entries
        .sort_by_key(|entry| std::cmp::Reverse(entry.created_unix_ms));
    Ok(listing)
}

#[cfg(windows)]
fn remove_service_recovery(id: &str) -> Result<ServiceChangeResult, String> {
    remove_service_recovery_at(&recovery_path(id)?, id)
}

#[cfg(windows)]
fn remove_service_recovery_at(
    path: &std::path::Path,
    id: &str,
) -> Result<ServiceChangeResult, String> {
    let entry = load_service_recovery_at(path, id)?;
    if entry.status == ServiceRecoveryStatus::Pending {
        return Err("待核对的恢复记录不能删除。".to_owned());
    }
    std::fs::remove_file(path).map_err(|error| format!("删除恢复记录失败：{error}"))?;
    Ok(ServiceChangeResult {
        name: entry.name,
        recovery_id: id.to_owned(),
        message: "恢复记录已删除。".to_owned(),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn bounded_service_string_reader_rejects_outside_pointer() {
        let mut buffer = [b'A', 0, 0, 0];
        let inside = windows::core::PWSTR(buffer.as_mut_ptr().cast());
        assert_eq!(read_buffer_string(&buffer, inside, 2).unwrap(), "A");
        let outside = windows::core::PWSTR(unsafe { buffer.as_mut_ptr().add(4).cast() });
        assert!(read_buffer_string(&buffer, outside, 2).is_err());
    }

    #[test]
    fn service_recovery_uses_user_bound_integrity_checked_storage() {
        let payload = br#"{"name":"TestSvc","status":"Pending"}"#;
        let sealed = protect_recovery_bytes(payload, false).expect("protect recovery data");
        assert_ne!(sealed, payload);
        assert_eq!(
            protect_recovery_bytes(&sealed, true).expect("unprotect recovery data"),
            payload
        );
        let mut damaged = sealed;
        let middle = damaged.len() / 2;
        damaged[middle] ^= 0x7f;
        assert!(protect_recovery_bytes(&damaged, true).is_err());
    }

    #[test]
    fn service_recovery_is_saved_before_mutation_and_can_be_updated() {
        let id = new_recovery_id().expect("new recovery id");
        let directory = std::env::temp_dir().join(format!("antidefender-service-recovery-{id}"));
        std::fs::create_dir(&directory).expect("create isolated recovery test directory");
        let path = directory.join(format!("{id}.bin"));
        let before = ServiceRecoveryState {
            start_type: ServiceStartType::Manual,
            delayed_auto_start: false,
            running: false,
        };
        let mut entry = ServiceRecoveryEntry {
            id: id.clone(),
            name: "TestSvc".to_owned(),
            before,
            after: ServiceRecoveryState {
                start_type: ServiceStartType::Automatic,
                delayed_auto_start: false,
                running: true,
            },
            status: ServiceRecoveryStatus::Pending,
            created_unix_ms: 1,
        };
        save_service_recovery_at(&path, &entry, true).expect("save pending entry");
        assert_eq!(load_service_recovery_at(&path, &id).unwrap(), entry);
        assert!(remove_service_recovery_at(&path, &id).is_err());
        entry.status = ServiceRecoveryStatus::Ready;
        save_service_recovery_at(&path, &entry, false).expect("update ready entry");
        assert_eq!(load_service_recovery_at(&path, &id).unwrap(), entry);
        assert!(save_service_recovery_at(&path, &entry, true).is_err());
        std::fs::write(&path, b"tampered").expect("tamper isolated test file");
        assert!(load_service_recovery_at(&path, &id).is_err());
        save_service_recovery_at(&path, &entry, false).expect("replace damaged test entry");
        remove_service_recovery_at(&path, &id).expect("remove completed recovery entry");
        assert!(!path.exists());
        std::fs::remove_dir(&directory).expect("remove isolated test directory");
    }

    #[test]
    #[ignore = "需要本机 Windows 服务管理器；仅执行只读扫描"]
    fn native_service_scan_smoke() {
        let report = WindowsKuduServiceManager.scan().expect("应可读取本机服务");
        println!(
            "服务总数 {}，运行 {}，禁用 {}，截断 {}",
            report.total_count, report.running_count, report.disabled_count, report.truncated
        );
        assert!(!report.truncated, "扫描不应丢失服务：{:?}", report.warnings);
        assert!(report.total_count > 0);
    }
}
