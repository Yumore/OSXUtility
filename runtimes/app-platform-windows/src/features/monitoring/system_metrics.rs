use app_core::error::AppError;
use app_core::system_audit::{DriveCapacity, SystemMetrics, SystemMetricsProvider};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives};
use windows::Win32::System::SystemInformation::{
    GetNativeSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsSystemMetrics;

impl SystemMetricsProvider for WindowsSystemMetrics {
    fn collect(&self) -> Result<SystemMetrics, AppError> {
        #[cfg(windows)]
        {
            collect_windows_metrics()
        }

        #[cfg(not(windows))]
        {
            Err(AppError::new("系统资源采集目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn collect_windows_metrics() -> Result<SystemMetrics, AppError> {
    let mut system_info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut system_info) };
    let architecture_id = unsafe { system_info.Anonymous.Anonymous.wProcessorArchitecture.0 };
    let architecture = match architecture_id {
        0 => "x86",
        5 => "ARM",
        9 => "x86_64",
        12 => "ARM64",
        _ => "unknown",
    }
    .to_owned();

    let mut memory = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if !unsafe { GlobalMemoryStatusEx(&mut memory) }.as_bool() {
        let code = unsafe { windows::Win32::Foundation::GetLastError() }.0;
        return Err(AppError::new("读取物理内存状态失败。").with_native_code(code as i64));
    }

    let drive_mask = unsafe { GetLogicalDrives() };
    if drive_mask == 0 {
        let code = unsafe { windows::Win32::Foundation::GetLastError() }.0;
        return Err(AppError::new("枚举逻辑驱动器失败。").with_native_code(code as i64));
    }
    let system_root = std::env::var("SystemDrive")
        .map_err(|error| AppError::new(format!("读取 SystemDrive 环境变量失败：{error}")))?;
    let system_letter = parse_drive_letter(&system_root)?;
    if drive_mask & (1 << (system_letter - b'A')) == 0 {
        return Err(AppError::new("SystemDrive 未出现在逻辑驱动器列表中。"));
    }
    let system_drive = query_drive_capacity(system_letter)?;
    let destination_drive = if drive_mask & (1 << (b'D' - b'A')) != 0 {
        Some(query_drive_capacity(b'D')?)
    } else {
        None
    };

    Ok(SystemMetrics {
        architecture,
        logical_processors: system_info.dwNumberOfProcessors,
        total_memory_bytes: memory.ullTotalPhys,
        available_memory_bytes: memory.ullAvailPhys,
        system_drive,
        destination_drive,
    })
}

#[cfg(windows)]
fn parse_drive_letter(system_root: &str) -> Result<u8, AppError> {
    let bytes = system_root.as_bytes();
    if bytes.len() != 2 || bytes[1] != b':' || !bytes[0].is_ascii_alphabetic() {
        return Err(AppError::new("SystemDrive 环境变量不是有效的盘符。"));
    }
    Ok(bytes[0].to_ascii_uppercase())
}

#[cfg(windows)]
fn query_drive_capacity(letter: u8) -> Result<DriveCapacity, AppError> {
    let root = format!("{}:\\", letter as char);
    let wide_root = root
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut available_bytes = 0u64;
    let mut total_bytes = 0u64;
    if !unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(wide_root.as_ptr()),
            Some(&mut available_bytes),
            Some(&mut total_bytes),
            None,
        )
    }
    .as_bool()
    {
        let code = unsafe { windows::Win32::Foundation::GetLastError() }.0;
        return Err(AppError::new(format!("读取 {root} 容量失败。")).with_native_code(code as i64));
    }
    Ok(DriveCapacity {
        root,
        total_bytes,
        available_bytes,
    })
}
