use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::process_management::{OpenResourceMatch, OpenResourceSearcher};
use std::collections::{HashMap, HashSet};
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
static RESOURCE_SCAN_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsOpenResourceSearcher;

impl OpenResourceSearcher for WindowsOpenResourceSearcher {
    fn search(
        &self,
        keyword: &str,
        cancellation: &CancellationToken,
    ) -> Result<Vec<OpenResourceMatch>, AppError> {
        let keyword = keyword.trim();
        if keyword.is_empty() {
            return Err(AppError::new("资源搜索关键字不能为空。"));
        }
        #[cfg(windows)]
        {
            search_open_resources(keyword, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = cancellation;
            Err(AppError::new("已打开文件资源搜索目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy)]
struct SystemHandleEntry {
    object: *mut std::ffi::c_void,
    process_id: usize,
    handle_value: usize,
    granted_access: u32,
    creator_backtrace_index: u16,
    object_type_index: u16,
    handle_attributes: u32,
    reserved: u32,
}

#[cfg(windows)]
#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(
        information_class: i32,
        information: *mut std::ffi::c_void,
        information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(
        desired_access: u32,
        inherit_handle: i32,
        process_id: u32,
    ) -> *mut std::ffi::c_void;
    fn DuplicateHandle(
        source_process: *mut std::ffi::c_void,
        source_handle: *mut std::ffi::c_void,
        target_process: *mut std::ffi::c_void,
        target_handle: *mut *mut std::ffi::c_void,
        desired_access: u32,
        inherit_handle: i32,
        options: u32,
    ) -> i32;
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetFileType(handle: *mut std::ffi::c_void) -> u32;
    fn GetFinalPathNameByHandleW(
        handle: *mut std::ffi::c_void,
        file_path: *mut u16,
        file_path_length: u32,
        flags: u32,
    ) -> u32;
    fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
}

#[cfg(windows)]
struct OwnedWinHandle(*mut std::ffi::c_void);

#[cfg(windows)]
impl Drop for OwnedWinHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
struct ResourceScanGuard;

#[cfg(windows)]
impl Drop for ResourceScanGuard {
    fn drop(&mut self) {
        RESOURCE_SCAN_IN_PROGRESS.store(false, Ordering::Release);
    }
}

#[cfg(windows)]
fn search_open_resources(
    keyword: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<OpenResourceMatch>, AppError> {
    use std::os::windows::io::AsRawHandle;

    const SYSTEM_EXTENDED_HANDLE_INFORMATION: i32 = 64;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC0000004u32 as i32;
    const PROCESS_DUP_HANDLE: u32 = 0x0040;
    const DUPLICATE_SAME_ACCESS: u32 = 0x0000_0002;
    const FILE_TYPE_DISK: u32 = 1;
    const MAXIMUM_SNAPSHOT_BYTES: usize = 512 * 1024 * 1024;
    const SHARE_READ_WRITE_DELETE: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;

    RESOURCE_SCAN_IN_PROGRESS
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| AppError::new("另一个资源句柄扫描仍在运行，请稍后重试。"))?;
    let _scan_guard = ResourceScanGuard;
    if cancellation.is_cancelled() {
        return Ok(Vec::new());
    }
    let sample_file = open_sample_file(SHARE_READ_WRITE_DELETE)?;
    let snapshot = query_system_handle_snapshot(
        SYSTEM_EXTENDED_HANDLE_INFORMATION,
        STATUS_INFO_LENGTH_MISMATCH,
        MAXIMUM_SNAPSHOT_BYTES,
    )?;
    let entries = unsafe { parse_system_handle_snapshot(&snapshot)? };
    let current_process_id = std::process::id();
    let sample_handle = sample_file.as_raw_handle();
    let file_type_index = entries
        .iter()
        .find(|entry| {
            entry.process_id == current_process_id as usize
                && entry.handle_value == sample_handle as usize
        })
        .map(|entry| entry.object_type_index)
        .ok_or_else(|| AppError::new("无法从系统句柄快照识别磁盘文件句柄类型。"))?;

    let current_process = unsafe { GetCurrentProcess() };
    let mut process_handles = HashMap::<u32, OwnedWinHandle>::new();
    let mut matches = Vec::new();
    let mut seen_resources = HashSet::new();
    let keyword_lower = keyword.to_lowercase();
    for entry in entries {
        if cancellation.is_cancelled() {
            return Ok(Vec::new());
        }
        if entry.object_type_index != file_type_index {
            continue;
        }
        let owner_process_id = u32::try_from(entry.process_id).unwrap_or_default();
        if owner_process_id == 0 {
            continue;
        }
        let owner_process = process_handles.entry(owner_process_id).or_insert_with(|| {
            OwnedWinHandle(unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, owner_process_id) })
        });
        if owner_process.0.is_null() {
            continue;
        }
        let mut duplicated = std::ptr::null_mut();
        if unsafe {
            DuplicateHandle(
                owner_process.0,
                entry.handle_value as *mut std::ffi::c_void,
                current_process,
                &mut duplicated,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        } == 0
        {
            continue;
        }
        let duplicated_handle = OwnedWinHandle(duplicated);
        if unsafe { GetFileType(duplicated_handle.0) } != FILE_TYPE_DISK {
            continue;
        }
        let Some(resource_path) = resource_path(duplicated_handle.0) else {
            continue;
        };
        if !resource_path.to_lowercase().contains(&keyword_lower) {
            continue;
        }
        let key = format!("{owner_process_id}\n{}", resource_path.to_lowercase());
        if seen_resources.insert(key) {
            matches.push(OpenResourceMatch {
                process_id: owner_process_id,
                resource_path,
            });
        }
    }
    matches.sort_by(|left, right| {
        left.process_id
            .cmp(&right.process_id)
            .then(left.resource_path.cmp(&right.resource_path))
    });
    Ok(matches)
}

#[cfg(windows)]
fn open_sample_file(share_mode: u32) -> Result<std::fs::File, AppError> {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;

    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        candidates.push(executable);
    }
    if let Ok(windows_directory) = std::env::var("WINDIR") {
        candidates.push(
            std::path::PathBuf::from(windows_directory)
                .join("System32")
                .join("kernel32.dll"),
        );
    }
    let mut failures = Vec::new();
    for path in candidates {
        match OpenOptions::new()
            .read(true)
            .share_mode(share_mode)
            .open(&path)
        {
            Ok(file) => return Ok(file),
            Err(error) => failures.push(format!("{} ({error})", path.display())),
        }
    }
    Err(AppError::new(format!(
        "无法打开文件句柄类型识别样本：{}",
        failures.join("；")
    )))
}

#[cfg(windows)]
fn query_system_handle_snapshot(
    information_class: i32,
    status_length_mismatch: i32,
    maximum_bytes: usize,
) -> Result<Vec<usize>, AppError> {
    let word_size = std::mem::size_of::<usize>();
    let mut capacity = 1024 * 1024usize;
    while capacity <= maximum_bytes {
        let mut buffer = vec![0usize; capacity.div_ceil(word_size)];
        let mut required = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(
                information_class,
                buffer.as_mut_ptr() as *mut std::ffi::c_void,
                capacity as u32,
                &mut required,
            )
        };
        if status >= 0 {
            return Ok(buffer);
        }
        if status != status_length_mismatch {
            return Err(AppError::new(format!(
                "读取 Windows 系统句柄快照失败，NTSTATUS=0x{:08X}。",
                status as u32
            )));
        }
        let requested = if required as usize > capacity {
            required as usize + 65_536
        } else {
            capacity.saturating_mul(2)
        };
        if requested > maximum_bytes {
            break;
        }
        capacity = requested;
    }
    Err(AppError::new(
        "Windows 系统句柄快照超过 512 MiB 安全内存上限，未执行资源搜索。",
    ))
}

#[cfg(windows)]
unsafe fn parse_system_handle_snapshot(
    buffer: &[usize],
) -> Result<Vec<SystemHandleEntry>, AppError> {
    let bytes =
        std::slice::from_raw_parts(buffer.as_ptr() as *const u8, std::mem::size_of_val(buffer));
    let count = std::ptr::read_unaligned(bytes.as_ptr() as *const usize);
    let entries_offset = std::mem::size_of::<usize>() * 2;
    let entry_size = std::mem::size_of::<SystemHandleEntry>();
    let available = bytes.len().saturating_sub(entries_offset) / entry_size;
    if count > available {
        return Err(AppError::new("Windows 系统句柄快照长度与项目数量不匹配。"));
    }
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let entry = std::ptr::read_unaligned(
            bytes.as_ptr().add(entries_offset + index * entry_size) as *const SystemHandleEntry,
        );
        entries.push(entry);
    }
    Ok(entries)
}

#[cfg(windows)]
fn resource_path(handle: *mut std::ffi::c_void) -> Option<String> {
    let mut capacity = 512usize;
    while capacity <= 32_768 {
        let mut buffer = vec![0u16; capacity];
        let required =
            unsafe { GetFinalPathNameByHandleW(handle, buffer.as_mut_ptr(), capacity as u32, 0) }
                as usize;
        if required == 0 {
            return None;
        }
        if required < capacity {
            return Some(normalize_resource_path(String::from_utf16_lossy(
                &buffer[..required],
            )));
        }
        capacity = required.saturating_add(1);
    }
    None
}

#[cfg(windows)]
fn normalize_resource_path(path: String) -> String {
    const UNC_PREFIX: &str = "\\\\?\\UNC\\";
    const EXTENDED_PREFIX: &str = "\\\\?\\";
    if path
        .get(..UNC_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(UNC_PREFIX))
    {
        format!("\\\\{}", &path[UNC_PREFIX.len()..])
    } else if path
        .get(..EXTENDED_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(EXTENDED_PREFIX))
    {
        path[EXTENDED_PREFIX.len()..].to_owned()
    } else {
        path
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{OpenResourceSearcher, WindowsOpenResourceSearcher};
    use app_core::cancellation::CancellationToken;
    use std::fs::OpenOptions;
    use std::io::Write;

    #[test]
    fn finds_a_file_handle_owned_by_the_current_process() {
        let filename = format!("AntiDefender-ResourceSearch-{}.tmp", std::process::id());
        let path = std::env::temp_dir().join(&filename);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .expect("create temporary resource-search fixture");
        file.write_all(b"read-only resource search fixture")
            .expect("write resource-search fixture");
        let result = WindowsOpenResourceSearcher.search(&filename, &CancellationToken::default());
        drop(file);
        let _ = std::fs::remove_file(&path);
        let matches = result.expect("enumerate open file handles");
        assert!(matches.iter().any(|entry| {
            entry.process_id == std::process::id()
                && entry
                    .resource_path
                    .to_lowercase()
                    .contains(&filename.to_lowercase())
        }));
    }
}
