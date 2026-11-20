use sha2::{Digest, Sha256};
use std::ffi::{CStr, CString};
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
#[cfg(target_os = "linux")]
use std::os::unix::fs::FileTypeExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
#[path = "posix_cf_owned.rs"]
mod cf_owned;
#[cfg(target_os = "linux")]
#[path = "posix_linux_mount.rs"]
mod linux_mount;
#[path = "posix_mount_info.rs"]
mod mount_info;
#[cfg(target_os = "macos")]
use cf_owned::CfOwned;
#[cfg(target_os = "linux")]
use linux_mount::LinuxMount;
use mount_info::MountInfo;

#[cfg(target_os = "linux")]
const MAX_MOUNT_TABLE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PosixVolumeInfo {
    /// Persisted volume key derived from the platform-provided filesystem UUID.
    pub volume_id: String,
    /// Current mount identity; compare this during one scan to prevent crossing mounts.
    pub mount_id: String,
    pub root: PathBuf,
    pub device: u64,
    pub size: u64,
    pub free: u64,
}

pub(crate) fn volume_info(path: &Path) -> Result<PosixVolumeInfo, String> {
    if !path.is_absolute() {
        return Err("请选择本地文件夹。".to_owned());
    }
    let canonical =
        fs::canonicalize(path).map_err(|error| format!("解析文件系统路径失败：{error}"))?;
    if canonical != path {
        return Err("卷识别路径必须是规范路径，且不能经过符号链接。".to_owned());
    }
    let metadata = fs::symlink_metadata(&canonical)
        .map_err(|error| format!("读取文件系统信息失败：{error}"))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("请选择不含符号链接的本地文件夹。".to_owned());
    }
    #[cfg(target_os = "macos")]
    let mount = macos_mount_info(&canonical, metadata.dev())?;
    #[cfg(target_os = "linux")]
    let mount = linux_mount_info(&canonical)?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Err("此 POSIX 系统尚未实现本地卷识别。".to_owned());

    let (size, free) = filesystem_capacity(&canonical)?;
    if size == 0 || free > size {
        return Err("卷容量测量不可用。".to_owned());
    }
    Ok(PosixVolumeInfo {
        volume_id: mount.volume_id,
        mount_id: mount.mount_id,
        root: mount.root,
        device: metadata.dev(),
        size,
        free,
    })
}

#[cfg(target_os = "linux")]
fn linux_mount_info(path: &Path) -> Result<MountInfo, String> {
    use std::os::unix::ffi::OsStringExt;

    let table_path = Path::new("/proc/self/mountinfo");
    let metadata =
        fs::metadata(table_path).map_err(|error| format!("读取 Linux 挂载表失败：{error}"))?;
    if metadata.len() > MAX_MOUNT_TABLE_BYTES {
        return Err("Linux 挂载表超过安全读取上限。".to_owned());
    }
    let table = fs::read(table_path).map_err(|error| format!("读取 Linux 挂载表失败：{error}"))?;
    if table.len() as u64 > MAX_MOUNT_TABLE_BYTES {
        return Err("Linux 挂载表超过安全读取上限。".to_owned());
    }

    let path_bytes = path.as_os_str().as_bytes();
    let mut best: Option<LinuxMount> = None;
    for line in table
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let fields = line.split(|byte| *byte == b' ').collect::<Vec<_>>();
        let Some(separator) = fields.iter().position(|field| *field == b"-") else {
            continue;
        };
        if separator < 6 || fields.len() < separator + 4 {
            continue;
        }
        let Ok(mountpoint) = decode_mount_field(fields[4]) else {
            continue;
        };
        if !has_path_prefix(path_bytes, &mountpoint) {
            continue;
        }
        let candidate = LinuxMount {
            id: fields[0].to_vec(),
            device: fields[2].to_vec(),
            fs_root: decode_mount_field(fields[3])?,
            mountpoint,
            filesystem: fields[separator + 1].to_vec(),
        };
        if best
            .as_ref()
            .is_none_or(|current| candidate.mountpoint.len() > current.mountpoint.len())
        {
            best = Some(candidate);
        }
    }
    let mount = best.ok_or_else(|| "无法确定所选目录的 Linux 挂载点。".to_owned())?;
    if !supported_local_linux_filesystem(&mount.filesystem) {
        return Err("所选目录位于不支持的或非本地文件系统。".to_owned());
    }
    let filesystem_uuid = linux_filesystem_uuid(&mount.device)?;
    Ok(MountInfo {
        volume_id: digest_id(&[
            b"linux-volume-v2",
            &mount.filesystem,
            filesystem_uuid.as_bytes(),
            &mount.fs_root,
        ]),
        mount_id: format!("linux-mount:{}", String::from_utf8_lossy(&mount.id)),
        root: PathBuf::from(std::ffi::OsString::from_vec(mount.mountpoint)),
    })
}

#[cfg(target_os = "linux")]
fn linux_filesystem_uuid(device: &[u8]) -> Result<String, String> {
    let device = std::str::from_utf8(device).map_err(|_| "Linux 挂载设备身份无效。".to_owned())?;
    let (expected_major, expected_minor) = device
        .split_once(':')
        .ok_or_else(|| "Linux 挂载设备身份无效。".to_owned())?;
    let expected_major = expected_major
        .parse::<u64>()
        .map_err(|_| "Linux 挂载设备主编号无效。".to_owned())?;
    let expected_minor = expected_minor
        .parse::<u64>()
        .map_err(|_| "Linux 挂载设备次编号无效。".to_owned())?;
    let entries = fs::read_dir("/dev/disk/by-uuid")
        .map_err(|error| format!("读取 Linux 文件系统 UUID 映射失败：{error}"))?;
    let mut matches = Vec::new();
    for (index, entry) in entries.enumerate() {
        if index >= 4096 {
            return Err("Linux 文件系统 UUID 映射超过安全上限。".to_owned());
        }
        let entry = entry.map_err(|error| format!("读取 Linux UUID 映射项失败：{error}"))?;
        if !entry
            .file_type()
            .map_err(|error| format!("读取 Linux UUID 映射类型失败：{error}"))?
            .is_symlink()
        {
            continue;
        }
        let Ok(target) = fs::canonicalize(entry.path()) else {
            continue;
        };
        let Ok(metadata) = fs::metadata(&target) else {
            continue;
        };
        if !metadata.file_type().is_block_device() {
            continue;
        }
        let (major, minor) = linux_device_numbers(metadata.rdev());
        if (major, minor) != (expected_major, expected_minor) {
            continue;
        }
        let uuid = entry
            .file_name()
            .into_string()
            .map_err(|_| "Linux 文件系统 UUID 不是有效文本。".to_owned())?;
        if uuid.is_empty()
            || uuid.len() > 128
            || !uuid
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return Err("Linux 文件系统 UUID 格式无效。".to_owned());
        }
        matches.push(uuid);
    }
    if matches.len() != 1 {
        return Err("无法唯一确定 Linux 文件系统的持久 UUID。".to_owned());
    }
    Ok(matches.pop().expect("one UUID match was checked"))
}

#[cfg(target_os = "linux")]
fn linux_device_numbers(device: u64) -> (u64, u64) {
    let major = ((device >> 8) & 0x0fff) | ((device >> 32) & 0xffff_f000);
    let minor = (device & 0x00ff) | ((device >> 12) & 0xffff_ff00);
    (major, minor)
}

#[cfg(target_os = "linux")]
fn supported_local_linux_filesystem(filesystem: &[u8]) -> bool {
    matches!(
        filesystem,
        b"btrfs"
            | b"ext2"
            | b"ext3"
            | b"ext4"
            | b"exfat"
            | b"f2fs"
            | b"jfs"
            | b"nilfs2"
            | b"ntfs3"
            | b"reiserfs"
            | b"vfat"
            | b"xfs"
            | b"zfs"
    )
}

#[cfg(target_os = "linux")]
fn decode_mount_field(value: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut cursor = 0;
    while cursor < value.len() {
        if value[cursor] == b'\\' {
            let escape = value
                .get(cursor + 1..cursor + 4)
                .ok_or_else(|| "Linux 挂载表包含无效转义。".to_owned())?;
            if !escape.iter().all(|byte| (b'0'..=b'7').contains(byte)) {
                return Err("Linux 挂载表包含无效转义。".to_owned());
            }
            let number = escape.iter().fold(0u8, |number, digit| {
                number.saturating_mul(8).saturating_add(digit - b'0')
            });
            decoded.push(number);
            cursor += 4;
        } else {
            decoded.push(value[cursor]);
            cursor += 1;
        }
    }
    Ok(decoded)
}

#[cfg(target_os = "linux")]
fn has_path_prefix(path: &[u8], prefix: &[u8]) -> bool {
    path == prefix
        || (path.starts_with(prefix) && (prefix == b"/" || path.get(prefix.len()) == Some(&b'/')))
}

#[cfg(target_os = "macos")]
fn macos_mount_info(path: &Path, device: u64) -> Result<MountInfo, String> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStringExt;

    let mut mounts = std::ptr::null_mut();
    // SAFETY: `getmntinfo` fills a system-owned array valid until the next mount-table call.
    let count = unsafe { libc::getmntinfo(&mut mounts, libc::MNT_NOWAIT) };
    if count <= 0 || mounts.is_null() {
        return Err(format!(
            "读取 macOS 挂载表失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: getmntinfo returned a positive count for a non-null array.
    let entries = unsafe { std::slice::from_raw_parts(mounts, count as usize) };
    let path_bytes = path.as_os_str().as_bytes();
    let mut best: Option<(usize, Vec<u8>, Vec<u8>, Vec<u8>)> = None;
    for entry in entries {
        if entry.f_flags & (libc::MNT_LOCAL as u32) == 0 {
            continue;
        }
        let mountpoint = unsafe { CStr::from_ptr(entry.f_mntonname.as_ptr()) }.to_bytes();
        if !has_path_prefix(path_bytes, mountpoint) {
            continue;
        }
        let filesystem = unsafe { CStr::from_ptr(entry.f_fstypename.as_ptr()) }.to_bytes();
        let source = unsafe { CStr::from_ptr(entry.f_mntfromname.as_ptr()) }.to_bytes();
        if best
            .as_ref()
            .is_none_or(|(length, _, _, _)| mountpoint.len() > *length)
        {
            best = Some((
                mountpoint.len(),
                mountpoint.to_vec(),
                filesystem.to_vec(),
                source.to_vec(),
            ));
        }
    }
    let (_, mountpoint, filesystem, source) =
        best.ok_or_else(|| "所选目录不位于 macOS 本地文件系统。".to_owned())?;
    let persistent_uuid = macos_volume_uuid(path)?;
    let volume_id = digest_id(&[b"macos-volume-v2", persistent_uuid.as_bytes()]);
    let mount_id = digest_id(&[
        b"macos-mount-v2",
        &filesystem,
        &source,
        &device.to_be_bytes(),
        &mountpoint,
    ]);
    Ok(MountInfo {
        volume_id,
        mount_id,
        root: PathBuf::from(std::ffi::OsString::from_vec(mountpoint)),
    })
}

#[cfg(target_os = "macos")]
fn macos_volume_uuid(path: &Path) -> Result<String, String> {
    use core_foundation_sys::array::{kCFTypeArrayCallBacks, CFArrayCreate};
    use core_foundation_sys::base::{kCFAllocatorDefault, CFTypeRef};
    use core_foundation_sys::dictionary::CFDictionaryGetValue;
    use core_foundation_sys::error::CFErrorRef;
    use core_foundation_sys::string::{kCFStringEncodingUTF8, CFStringGetCString};
    use core_foundation_sys::url::{
        kCFURLVolumeUUIDStringKey, CFURLCopyResourcePropertiesForKeys,
        CFURLCreateFromFileSystemRepresentation,
    };
    use std::ffi::{c_char, c_void, CStr};

    let path_bytes = path.as_os_str().as_bytes();
    // SAFETY: Core Foundation copies the provided live path bytes into a file URL.
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            kCFAllocatorDefault,
            path_bytes.as_ptr(),
            path_bytes.len() as isize,
            1,
        )
    };
    if url.is_null() {
        return Err("创建 macOS 卷 URL 失败。".to_owned());
    }
    let _url = CfOwned(url as CFTypeRef);
    let key = unsafe { kCFURLVolumeUUIDStringKey };
    if key.is_null() {
        return Err("macOS 未提供卷 UUID 属性键。".to_owned());
    }
    let keys = [key as *const c_void];
    // SAFETY: the array contains one valid static CFString key and retains it.
    let array = unsafe {
        CFArrayCreate(
            kCFAllocatorDefault,
            keys.as_ptr(),
            1,
            &kCFTypeArrayCallBacks,
        )
    };
    if array.is_null() {
        return Err("创建 macOS 卷属性列表失败。".to_owned());
    }
    let _array = CfOwned(array as CFTypeRef);
    let mut error: CFErrorRef = std::ptr::null_mut();
    // SAFETY: the URL, key array, and writable error slot remain valid for the call.
    let properties = unsafe { CFURLCopyResourcePropertiesForKeys(url, array, &mut error) };
    let _error = CfOwned(error as CFTypeRef);
    if properties.is_null() {
        return Err("读取 macOS 持久卷 UUID 失败。".to_owned());
    }
    let _properties = CfOwned(properties as CFTypeRef);
    // SAFETY: `properties` is a live dictionary and `key` is a valid CFString.
    let value = unsafe { CFDictionaryGetValue(properties, key as *const c_void) };
    if value.is_null() {
        return Err("此 macOS 卷没有持久 UUID。".to_owned());
    }
    let mut buffer = [0 as c_char; 128];
    // SAFETY: `value` is the CFString property and `buffer` is writable storage of its size.
    if unsafe {
        CFStringGetCString(
            value as _,
            buffer.as_mut_ptr(),
            buffer.len() as isize,
            kCFStringEncodingUTF8,
        )
    } == 0
    {
        return Err("读取 macOS 持久卷 UUID 文本失败。".to_owned());
    }
    // SAFETY: CFStringGetCString wrote a NUL-terminated string into the buffer.
    let uuid = unsafe { CStr::from_ptr(buffer.as_ptr()) }
        .to_str()
        .map_err(|_| "macOS 持久卷 UUID 不是有效 UTF-8。".to_owned())?
        .to_ascii_lowercase();
    let bytes = uuid.as_bytes();
    if bytes.len() != 36
        || ![8, 13, 18, 23]
            .into_iter()
            .all(|index| bytes[index] == b'-')
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit())
    {
        return Err("macOS 持久卷 UUID 格式无效。".to_owned());
    }
    Ok(uuid)
}

pub(crate) fn mount_id_for_fd(fd: RawFd) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let empty = CString::new("").expect("empty CString is valid");
        // SAFETY: statx receives a live descriptor, a valid empty pathname, and writable result storage.
        let mut stats: libc::statx = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::syscall(
                libc::SYS_statx,
                fd,
                empty.as_ptr(),
                libc::AT_EMPTY_PATH | libc::AT_STATX_SYNC_AS_STAT,
                libc::STATX_MNT_ID,
                &mut stats,
            )
        };
        if result != 0 {
            return Err(format!(
                "读取 Linux 目录挂载身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        if stats.stx_mask & libc::STATX_MNT_ID == 0 {
            return Err("Linux 内核未提供目录挂载身份。".to_owned());
        }
        return Ok(format!("linux-mount:{}", stats.stx_mnt_id));
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CStr;

        // SAFETY: fstatfs writes one statfs structure for a live descriptor.
        let mut stats: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstatfs(fd, &mut stats) } != 0 {
            return Err(format!(
                "读取 macOS 目录挂载身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        if stats.f_flags & (libc::MNT_LOCAL as u32) == 0 {
            return Err("目录不在 macOS 本地文件系统上。".to_owned());
        }
        let mountpoint = unsafe { CStr::from_ptr(stats.f_mntonname.as_ptr()) }.to_bytes();
        let filesystem = unsafe { CStr::from_ptr(stats.f_fstypename.as_ptr()) }.to_bytes();
        let source = unsafe { CStr::from_ptr(stats.f_mntfromname.as_ptr()) }.to_bytes();
        // SAFETY: fstat writes one stat structure for this live directory descriptor.
        let mut file_stats: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut file_stats) } != 0 {
            return Err(format!(
                "读取 macOS 目录设备身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        return Ok(digest_id(&[
            b"macos-mount-v2",
            filesystem,
            source,
            &(file_stats.st_dev as u64).to_be_bytes(),
            mountpoint,
        ]));
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = fd;
        Err("此 POSIX 系统尚未实现目录挂载身份检测。".to_owned())
    }
}

pub(crate) fn mount_id_at(directory_fd: RawFd, name: &CStr) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: statx receives a live directory descriptor, a NUL-terminated child name,
        // and writable result storage.
        let mut stats: libc::statx = unsafe { std::mem::zeroed() };
        let result = unsafe {
            libc::syscall(
                libc::SYS_statx,
                directory_fd,
                name.as_ptr(),
                libc::AT_SYMLINK_NOFOLLOW | libc::AT_STATX_SYNC_AS_STAT,
                libc::STATX_MNT_ID,
                &mut stats,
            )
        };
        if result != 0 {
            return Err(format!(
                "读取 Linux 文件挂载身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        if stats.stx_mask & libc::STATX_MNT_ID == 0 {
            return Err("Linux 内核未提供文件挂载身份。".to_owned());
        }
        return Ok(format!("linux-mount:{}", stats.stx_mnt_id));
    }
    #[cfg(target_os = "macos")]
    {
        let fd = unsafe {
            libc::openat(
                directory_fd,
                name.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(format!(
                "打开 macOS 文件以检查挂载身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        if !file
            .metadata()
            .map_err(|error| format!("检查 macOS 文件类型失败：{error}"))?
            .is_file()
        {
            return Err("扫描项不再是普通文件。".to_owned());
        }
        return mount_id_for_fd(file.as_raw_fd());
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (directory_fd, name);
        Err("此 POSIX 系统尚未实现文件挂载身份检测。".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn has_path_prefix(path: &[u8], prefix: &[u8]) -> bool {
    path == prefix
        || (path.starts_with(prefix) && (prefix == b"/" || path.get(prefix.len()) == Some(&b'/')))
}

fn filesystem_capacity(path: &Path) -> Result<(u64, u64), String> {
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| "文件系统路径包含无效字符。".to_owned())?;
    // SAFETY: statvfs initializes the output structure for this NUL-terminated path.
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return Err(format!(
            "读取卷容量失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let block_size = if stats.f_frsize == 0 {
        stats.f_bsize
    } else {
        stats.f_frsize
    } as u128;
    let size = (stats.f_blocks as u128)
        .checked_mul(block_size)
        .and_then(|value| u64::try_from(value).ok())
        .ok_or_else(|| "卷总容量超出支持范围。".to_owned())?;
    let free = (stats.f_bavail as u128)
        .checked_mul(block_size)
        .and_then(|value| u64::try_from(value).ok())
        .ok_or_else(|| "卷可用空间超出支持范围。".to_owned())?;
    Ok((size, free))
}

fn digest_id(parts: &[&[u8]]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part);
    }
    format!("{:x}", digest.finalize())
}
