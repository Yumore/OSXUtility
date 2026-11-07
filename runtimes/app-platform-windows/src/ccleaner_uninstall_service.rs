use app_core::error::AppError;
use app_core::win11_debloat_backup::Win11DebloatRegistryKeySnapshot;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use windows::Win32::System::Services as services;

const MAX_SERVICE_CONFIG_BYTES: usize = 1024 * 1024;
const MAX_SERVICE_SECURITY_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct CcleanerServiceSnapshot {
    pub service_name: String,
    pub service_type: u32,
    pub start_type: u32,
    pub error_control: u32,
    pub binary_path: String,
    pub load_order_group: String,
    pub dependencies: Vec<String>,
    pub service_start_name: String,
    pub display_name: String,
    pub was_running: bool,
    pub security_descriptor: Vec<u8>,
    pub registry_snapshot: Win11DebloatRegistryKeySnapshot,
}

pub(crate) fn is_safe_ccleaner_service_target(path: &str, service_name: &str) -> bool {
    if service_name.is_empty()
        || service_name == "."
        || service_name == ".."
        || service_name.len() > 256
        || service_name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\\' | '/' | ':' | '\0'))
    {
        return false;
    }
    let expected = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{service_name}");
    path.eq_ignore_ascii_case(&expected)
}

pub(crate) fn supports_passwordless_restore(account: &str) -> bool {
    let account = account.trim();
    account.is_empty()
        || account.eq_ignore_ascii_case("LocalSystem")
        || account.eq_ignore_ascii_case(r"NT AUTHORITY\SYSTEM")
        || account.eq_ignore_ascii_case(r"NT AUTHORITY\LocalService")
        || account.eq_ignore_ascii_case(r"NT AUTHORITY\NetworkService")
        || account
            .get(..11)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("NT SERVICE\\"))
        || account.ends_with('$')
}

#[cfg(windows)]
pub(crate) fn capture_service_snapshot(
    service_name: &str,
    registry_target: &str,
) -> Result<CcleanerServiceSnapshot, AppError> {
    let service_name = validate_service_identity(service_name, registry_target)?;
    let manager = open_service_manager(services::SC_MANAGER_CONNECT)?;
    let service = open_service(
        manager.0,
        service_name,
        services::SERVICE_QUERY_CONFIG | services::SERVICE_QUERY_STATUS | 0x0002_0000,
    )?;
    let config = query_service_config(service.0)?;
    if !supports_passwordless_restore(&config.service_start_name) {
        return Err(AppError::new(format!(
            "服务 {service_name} 使用自定义账号，系统不提供可安全备份的密码；为保证可还原，未隔离。"
        )));
    }
    let was_running = query_service_running(service.0)?;
    let security_descriptor = query_service_dacl(service.0)?;
    let registry_snapshot = crate::capture_ccleaner_registry_snapshot(registry_target)?;
    Ok(CcleanerServiceSnapshot {
        service_name: service_name.to_owned(),
        service_type: config.service_type,
        start_type: config.start_type,
        error_control: config.error_control,
        binary_path: config.binary_path,
        load_order_group: config.load_order_group,
        dependencies: config.dependencies,
        service_start_name: config.service_start_name,
        display_name: config.display_name,
        was_running,
        security_descriptor,
        registry_snapshot,
    })
}

#[cfg(not(windows))]
pub(crate) fn capture_service_snapshot(
    _service_name: &str,
    _registry_target: &str,
) -> Result<CcleanerServiceSnapshot, AppError> {
    Err(AppError::new("C Cleaner Plus 服务快照仅支持 Windows。"))
}

#[cfg(windows)]
pub(crate) fn delete_service_if_unchanged(
    expected: &CcleanerServiceSnapshot,
    registry_target: &str,
) -> Result<(), AppError> {
    let current = capture_service_snapshot(&expected.service_name, registry_target)?;
    if !same_service_configuration(expected, &current) {
        return Err(AppError::new("服务配置在扫描或备份后发生变化，拒绝删除。"));
    }
    let manager = open_service_manager(services::SC_MANAGER_CONNECT)?;
    let service = open_service(
        manager.0,
        &expected.service_name,
        services::SERVICE_QUERY_STATUS | services::SERVICE_STOP | 0x0001_0000,
    )?;
    let was_running = query_service_running(service.0)?;
    if was_running {
        if let Err(error) = stop_service(service.0) {
            let rollback = if query_service_running(service.0).unwrap_or(false) {
                "服务仍在运行。".to_owned()
            } else if unsafe { services::StartServiceW(service.0, None) }.as_bool() {
                "已请求恢复原运行状态。".to_owned()
            } else {
                format!("恢复原运行状态失败：{}", windows::core::Error::from_win32())
            };
            return Err(AppError::new(format!("{error}；{rollback}")));
        }
    }
    if !unsafe { services::DeleteService(service.0) }.as_bool() {
        let error = windows::core::Error::from_win32();
        if was_running {
            let _ = unsafe { services::StartServiceW(service.0, None) };
        }
        return Err(AppError::new(format!(
            "删除服务 {} 失败：{error}",
            expected.service_name
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn delete_service_if_unchanged(
    _expected: &CcleanerServiceSnapshot,
    _registry_target: &str,
) -> Result<(), AppError> {
    Err(AppError::new("C Cleaner Plus 服务处置仅支持 Windows。"))
}

#[cfg(windows)]
pub(crate) fn restore_service_snapshot(
    snapshot: &CcleanerServiceSnapshot,
    registry_target: &str,
) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Security::DACL_SECURITY_INFORMATION;
    use windows::Win32::System::Services::{
        CreateServiceW, StartServiceW, ENUM_SERVICE_TYPE, SERVICE_ALL_ACCESS, SERVICE_ERROR,
        SERVICE_START_TYPE,
    };

    validate_service_identity(&snapshot.service_name, registry_target)?;
    if !supports_passwordless_restore(&snapshot.service_start_name)
        || snapshot.registry_snapshot.path
            != registry_target.replace("HKLM\\", "HKEY_LOCAL_MACHINE\\")
    {
        return Err(AppError::new("服务快照身份或还原范围无效。"));
    }
    let manager =
        open_service_manager(services::SC_MANAGER_CONNECT | services::SC_MANAGER_CREATE_SERVICE)?;
    let name = to_wide(&snapshot.service_name);
    let display = to_wide(&snapshot.display_name);
    let binary = to_wide(&snapshot.binary_path);
    let group = to_wide(&snapshot.load_order_group);
    let account = to_wide(&snapshot.service_start_name);
    let dependencies = to_multi_wide(&snapshot.dependencies);
    let group_ptr = if snapshot.load_order_group.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR::from_raw(group.as_ptr())
    };
    let dependencies_ptr = if snapshot.dependencies.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR::from_raw(dependencies.as_ptr())
    };
    let account_ptr = if snapshot.service_start_name.is_empty() {
        PCWSTR::null()
    } else {
        PCWSTR::from_raw(account.as_ptr())
    };
    let created = unsafe {
        CreateServiceW(
            manager.0,
            PCWSTR::from_raw(name.as_ptr()),
            PCWSTR::from_raw(display.as_ptr()),
            SERVICE_ALL_ACCESS,
            ENUM_SERVICE_TYPE(snapshot.service_type),
            SERVICE_START_TYPE(snapshot.start_type),
            SERVICE_ERROR(snapshot.error_control),
            PCWSTR::from_raw(binary.as_ptr()),
            group_ptr,
            None,
            dependencies_ptr,
            account_ptr,
            PCWSTR::null(),
        )
    }
    .map_err(|error| {
        AppError::new(format!(
            "还原服务 {} 失败（服务可能仍处于待删除状态）：{error}",
            snapshot.service_name
        ))
    })?;
    let service = ServiceHandle(created);
    if !snapshot.security_descriptor.is_empty() {
        let mut descriptor = snapshot.security_descriptor.clone();
        let applied = unsafe {
            services::SetServiceObjectSecurity(
                service.0,
                DACL_SECURITY_INFORMATION,
                windows::Win32::Security::PSECURITY_DESCRIPTOR(
                    descriptor.as_mut_ptr().cast::<std::ffi::c_void>(),
                ),
            )
        };
        if !applied.as_bool() {
            let error = windows::core::Error::from_win32();
            let _ = unsafe { services::DeleteService(service.0) };
            return Err(AppError::new(format!("还原服务访问控制列表失败：{error}")));
        }
    }
    if let Err(error) = crate::restore_ccleaner_service_registry_snapshot(
        &snapshot.registry_snapshot,
        &snapshot.service_name,
    ) {
        let _ = unsafe { services::DeleteService(service.0) };
        return Err(error);
    }
    if snapshot.was_running && !unsafe { StartServiceW(service.0, None) }.as_bool() {
        return Err(AppError::new(format!(
            "服务配置和注册表已还原，但重新启动服务失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn restore_service_snapshot(
    _snapshot: &CcleanerServiceSnapshot,
    _registry_target: &str,
) -> Result<(), AppError> {
    Err(AppError::new("C Cleaner Plus 服务还原仅支持 Windows。"))
}

fn same_service_configuration(
    left: &CcleanerServiceSnapshot,
    right: &CcleanerServiceSnapshot,
) -> bool {
    left.service_name.eq_ignore_ascii_case(&right.service_name)
        && left.service_type == right.service_type
        && left.start_type == right.start_type
        && left.error_control == right.error_control
        && left.binary_path == right.binary_path
        && left.load_order_group == right.load_order_group
        && left.dependencies == right.dependencies
        && left
            .service_start_name
            .eq_ignore_ascii_case(&right.service_start_name)
        && left.display_name == right.display_name
        && left.security_descriptor == right.security_descriptor
        && left.registry_snapshot == right.registry_snapshot
}

fn validate_service_identity<'a>(
    service_name: &'a str,
    registry_target: &str,
) -> Result<&'a str, AppError> {
    if !is_safe_ccleaner_service_target(registry_target, service_name) {
        return Err(AppError::new(
            "服务名称或注册表目标不在 C Cleaner Plus 范围内。",
        ));
    }
    Ok(service_name)
}

#[cfg(windows)]
struct ServiceConfiguration {
    service_type: u32,
    start_type: u32,
    error_control: u32,
    binary_path: String,
    load_order_group: String,
    dependencies: Vec<String>,
    service_start_name: String,
    display_name: String,
}

#[cfg(windows)]
fn query_service_config(
    service: windows::Win32::Security::SC_HANDLE,
) -> Result<ServiceConfiguration, AppError> {
    use windows::Win32::System::Services::{QueryServiceConfigW, QUERY_SERVICE_CONFIGW};
    let mut required = 0u32;
    let first = unsafe { QueryServiceConfigW(service, None, 0, &mut required) };
    if first.as_bool() || required == 0 || required as usize > MAX_SERVICE_CONFIG_BYTES {
        return Err(AppError::new("读取服务配置长度失败或超出快照限制。"));
    }
    let mut buffer = vec![0u8; required as usize];
    if !unsafe {
        QueryServiceConfigW(
            service,
            Some(buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>()),
            buffer.len() as u32,
            &mut required,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "读取服务配置失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let config =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()) };
    Ok(ServiceConfiguration {
        service_type: config.dwServiceType.0,
        start_type: config.dwStartType.0,
        error_control: config.dwErrorControl.0,
        binary_path: read_wide_string(config.lpBinaryPathName),
        load_order_group: read_wide_string(config.lpLoadOrderGroup),
        dependencies: read_multi_string(config.lpDependencies),
        service_start_name: read_wide_string(config.lpServiceStartName),
        display_name: read_wide_string(config.lpDisplayName),
    })
}

#[cfg(windows)]
fn query_service_running(service: windows::Win32::Security::SC_HANDLE) -> Result<bool, AppError> {
    use windows::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
    };
    let mut buffer = vec![0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut required = 0u32;
    if !unsafe {
        QueryServiceStatusEx(
            service,
            SC_STATUS_PROCESS_INFO,
            Some(&mut buffer),
            &mut required,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "读取服务运行状态失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    let status =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
    Ok(status.dwCurrentState == SERVICE_RUNNING)
}

#[cfg(windows)]
fn query_service_dacl(service: windows::Win32::Security::SC_HANDLE) -> Result<Vec<u8>, AppError> {
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    let mut required = 0u32;
    let first = unsafe {
        services::QueryServiceObjectSecurity(
            service,
            DACL_SECURITY_INFORMATION.0,
            PSECURITY_DESCRIPTOR(std::ptr::null_mut()),
            0,
            &mut required,
        )
    };
    if first.as_bool() || required == 0 || required as usize > MAX_SERVICE_SECURITY_BYTES {
        return Err(AppError::new(
            "读取服务访问控制列表长度失败或超出快照限制。",
        ));
    }
    let mut buffer = vec![0u8; required as usize];
    if !unsafe {
        services::QueryServiceObjectSecurity(
            service,
            DACL_SECURITY_INFORMATION.0,
            PSECURITY_DESCRIPTOR(buffer.as_mut_ptr().cast()),
            buffer.len() as u32,
            &mut required,
        )
    }
    .as_bool()
    {
        return Err(AppError::new(format!(
            "读取服务访问控制列表失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    buffer.truncate(required as usize);
    Ok(buffer)
}

#[cfg(windows)]
fn stop_service(service: windows::Win32::Security::SC_HANDLE) -> Result<(), AppError> {
    use windows::Win32::System::Services::{
        ControlService, QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_CONTROL_STOP,
        SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOPPED,
    };
    let mut status = SERVICE_STATUS::default();
    if !unsafe { ControlService(service, SERVICE_CONTROL_STOP, &mut status) }.as_bool() {
        return Err(AppError::new(format!(
            "停止服务失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut buffer = vec![0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
        let mut required = 0u32;
        if !unsafe {
            QueryServiceStatusEx(
                service,
                SC_STATUS_PROCESS_INFO,
                Some(&mut buffer),
                &mut required,
            )
        }
        .as_bool()
        {
            return Err(AppError::new(format!(
                "等待服务停止失败：{}",
                windows::core::Error::from_win32()
            )));
        }
        let current =
            unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
        if current.dwCurrentState == SERVICE_STOPPED {
            return Ok(());
        }
    }
    Err(AppError::new("等待服务停止超时，未删除服务。"))
}

#[cfg(windows)]
fn open_service_manager(access: u32) -> Result<ServiceHandle, AppError> {
    unsafe { services::OpenSCManagerW(None, None, access) }
        .map(ServiceHandle)
        .map_err(|error| AppError::new(format!("打开服务控制管理器失败：{error}")))
}

#[cfg(windows)]
fn open_service(
    manager: windows::Win32::Security::SC_HANDLE,
    name: &str,
    access: u32,
) -> Result<ServiceHandle, AppError> {
    let wide = to_wide(name);
    unsafe {
        services::OpenServiceW(
            manager,
            windows::core::PCWSTR::from_raw(wide.as_ptr()),
            access,
        )
    }
    .map(ServiceHandle)
    .map_err(|error| AppError::new(format!("打开服务 {name} 失败：{error}")))
}

#[cfg(windows)]
struct ServiceHandle(windows::Win32::Security::SC_HANDLE);

#[cfg(windows)]
impl Drop for ServiceHandle {
    fn drop(&mut self) {
        let _ = unsafe { services::CloseServiceHandle(self.0) };
    }
}

#[cfg(windows)]
fn read_wide_string(value: windows::core::PWSTR) -> String {
    if value.is_null() {
        return String::new();
    }
    let mut length = 0usize;
    while length < 32_768 && unsafe { *value.0.add(length) } != 0 {
        length += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(value.0, length) })
}

#[cfg(windows)]
fn read_multi_string(value: windows::core::PWSTR) -> Vec<String> {
    if value.is_null() {
        return Vec::new();
    }
    let mut output = Vec::new();
    let mut start = 0usize;
    for index in 0..32_768usize {
        let unit = unsafe { *value.0.add(index) };
        if unit != 0 {
            continue;
        }
        if index == start {
            break;
        }
        output.push(String::from_utf16_lossy(unsafe {
            std::slice::from_raw_parts(value.0.add(start), index - start)
        }));
        start = index + 1;
    }
    output
}

fn to_wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn to_multi_wide(values: &[String]) -> Vec<u16> {
    if values.is_empty() {
        return vec![0, 0];
    }
    let mut output = Vec::new();
    for value in values {
        output.extend(value.encode_utf16());
        output.push(0);
    }
    output.push(0);
    output
}

#[cfg(test)]
mod tests {
    use super::{is_safe_ccleaner_service_target, supports_passwordless_restore};

    #[test]
    fn service_target_is_bound_to_one_service_name() {
        assert!(is_safe_ccleaner_service_target(
            r"HKLM\SYSTEM\CurrentControlSet\Services\CCleanerSvc",
            "CCleanerSvc"
        ));
        assert!(!is_safe_ccleaner_service_target(
            r"HKLM\SYSTEM\CurrentControlSet\Services\Other",
            "CCleanerSvc"
        ));
        assert!(!is_safe_ccleaner_service_target(
            r"HKLM\SYSTEM\CurrentControlSet\Services\CCleanerSvc\Nested",
            "CCleanerSvc"
        ));
        assert!(!is_safe_ccleaner_service_target(
            r"HKLM\SYSTEM\CurrentControlSet\Services\..",
            ".."
        ));
    }

    #[test]
    fn service_account_policy_only_accepts_passwordless_managed_accounts() {
        assert!(supports_passwordless_restore("LocalSystem"));
        assert!(supports_passwordless_restore(
            r"NT AUTHORITY\NetworkService"
        ));
        assert!(supports_passwordless_restore(r"NT SERVICE\Example"));
        assert!(supports_passwordless_restore(r"CONTOSO\worker$"));
        assert!(!supports_passwordless_restore(r"CONTOSO\User"));
    }
}
