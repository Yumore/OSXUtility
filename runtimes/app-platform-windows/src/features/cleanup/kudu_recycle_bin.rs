use app_core::cancellation::CancellationToken;
use app_core::kudu_recycle_bin::{
    validate_recycle_bin_clean_request, KuduRecycleBinCleanRequest, KuduRecycleBinCleanResult,
    KuduRecycleBinProvider, KuduRecycleBinStats,
};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Memory::LocalFree;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

const MAX_TOKEN_INFO_BYTES: u32 = 64 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduRecycleBinProvider;

impl KuduRecycleBinProvider for WindowsKuduRecycleBinProvider {
    fn scan(&self, cancellation: &CancellationToken) -> Result<KuduRecycleBinStats, String> {
        let directories = recycle_bin_directories()?;
        let mut total = KuduRecycleBinStats::default();
        for directory in directories {
            if cancellation.is_cancelled() {
                return Err("Kudu 回收站扫描已取消。".to_owned());
            }
            match scan_bin_directory(&directory, cancellation) {
                Ok(stats) => {
                    total.item_count = total.item_count.saturating_add(stats.item_count);
                    total.total_size_bytes = total
                        .total_size_bytes
                        .saturating_add(stats.total_size_bytes);
                    total.inaccessible_bins = total
                        .inaccessible_bins
                        .saturating_add(stats.inaccessible_bins);
                }
                Err(error) if cancellation.is_cancelled() => return Err(error),
                Err(_) => total.inaccessible_bins = total.inaccessible_bins.saturating_add(1),
            }
        }
        if cancellation.is_cancelled() {
            return Err("Kudu 回收站扫描已取消。".to_owned());
        }
        Ok(total)
    }

    fn empty(
        &self,
        request: &KuduRecycleBinCleanRequest,
        cancellation: &CancellationToken,
    ) -> Result<KuduRecycleBinCleanResult, String> {
        validate_recycle_bin_clean_request(request)?;
        if cancellation.is_cancelled() {
            return Ok(KuduRecycleBinCleanResult {
                cancelled: true,
                mutation_not_performed_reason: Some("取消信号在清理开始前到达。".to_owned()),
                ..KuduRecycleBinCleanResult::default()
            });
        }
        // Path-based std::fs operations cannot keep the SID directory identity anchored between
        // validation and deletion. `remove_dir_all` does not follow reparse entries inside a tree,
        // but it does not close the ancestor replacement race. Until deletion is implemented with
        // handle-relative Windows APIs, refuse every scheduled mutation rather than risk deleting
        // data outside the current user's recycle bin.
        Ok(KuduRecycleBinCleanResult {
            mutation_not_performed_reason: Some(
                "自动清空已禁用：当前路径 API 无法消除 SID 目录替换的 TOCTOU 风险。".to_owned(),
            ),
            ..KuduRecycleBinCleanResult::default()
        })
    }
}

fn recycle_bin_directories() -> Result<Vec<PathBuf>, String> {
    let sid = current_user_sid()?;
    let drives = unsafe { GetLogicalDrives() };
    if drives == 0 {
        return Err("无法枚举 Windows 驱动器。".to_owned());
    }
    let mut directories = Vec::new();
    for index in 0..26_u32 {
        if drives & (1 << index) == 0 {
            continue;
        }
        if !is_supported_recycle_drive(index) {
            continue;
        }
        let drive = char::from(b'A' + index as u8);
        let directory = PathBuf::from(format!("{drive}:\\$Recycle.Bin\\{sid}"));
        if fs::symlink_metadata(&directory).is_ok() {
            directories.push(directory);
        }
    }
    Ok(directories)
}

fn is_supported_recycle_drive(index: u32) -> bool {
    if index >= 26 {
        return false;
    }
    let drive = char::from(b'A' + index as u8);
    let root = format!("{drive}:\\\0");
    let wide = root.encode_utf16().collect::<Vec<_>>();
    is_supported_recycle_drive_type(unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) })
}

fn is_supported_recycle_drive_type(drive_type: u32) -> bool {
    drive_type == DRIVE_FIXED || drive_type == DRIVE_REMOVABLE
}

fn current_user_sid() -> Result<String, String> {
    let mut token = HANDLE::default();
    if !unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.as_bool() {
        return Err("读取当前 Windows 用户令牌失败。".to_owned());
    }
    let _token = TokenHandle(token);

    let mut required = 0_u32;
    unsafe {
        GetTokenInformation(token, TokenUser, None, 0, &mut required);
    }
    if required == 0 || required > MAX_TOKEN_INFO_BYTES {
        return Err("当前 Windows 用户令牌信息无效。".to_owned());
    }
    let mut buffer = vec![0_usize; required.div_ceil(std::mem::size_of::<usize>() as u32) as usize];
    if !unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            required,
            &mut required,
        )
    }
    .as_bool()
    {
        return Err("读取当前 Windows 用户 SID 失败。".to_owned());
    }

    let token_user = unsafe { &*(buffer.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_string = PWSTR::null();
    if !unsafe { ConvertSidToStringSidW(token_user.User.Sid, &mut sid_string) }.as_bool() {
        return Err("转换当前 Windows 用户 SID 失败。".to_owned());
    }
    let _sid_string = LocalString(sid_string);
    let sid = unsafe { sid_string.to_string() }
        .map_err(|_| "当前 Windows 用户 SID 编码无效。".to_owned())?;
    if !valid_sid(&sid) {
        return Err("当前 Windows 用户 SID 格式无效。".to_owned());
    }
    Ok(sid)
}

struct TokenHandle(HANDLE);

impl Drop for TokenHandle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

struct LocalString(PWSTR);

impl Drop for LocalString {
    fn drop(&mut self) {
        let _ = unsafe { LocalFree(HLOCAL(self.0 .0 as isize)) };
    }
}

fn valid_sid(value: &str) -> bool {
    value.starts_with("S-1-")
        && value.len() <= 184
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

fn scan_bin_directory(
    directory: &Path,
    cancellation: &CancellationToken,
) -> Result<KuduRecycleBinStats, String> {
    if !is_safe_bin_directory(directory) {
        return Err("回收站目录不是普通目录。".to_owned());
    }
    let entries = fs::read_dir(directory).map_err(|_| "读取回收站目录失败。".to_owned())?;
    let mut items = Vec::new();
    let mut paired_payloads = HashSet::new();
    let mut result = KuduRecycleBinStats::default();
    for entry in entries {
        if cancellation.is_cancelled() {
            return Err("Kudu 回收站扫描已取消。".to_owned());
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                result.inaccessible_bins = result.inaccessible_bins.saturating_add(1);
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_metadata_name(&name) || is_payload_name(&name) {
            items.push((name, entry.path()));
        }
    }

    for (name, metadata_path) in &items {
        if !is_metadata_name(name) {
            continue;
        }
        let payload_name = format!("$R{}", &name[2..]);
        let Some(payload_path) = find_name(&items, &payload_name) else {
            continue;
        };
        if fs::symlink_metadata(payload_path).is_err() {
            continue;
        }
        let Some(size) = recycle_metadata_size(metadata_path) else {
            continue;
        };
        result.item_count = result.item_count.saturating_add(1);
        if size > 0 {
            result.total_size_bytes = result.total_size_bytes.saturating_add(size as u64);
        }
        paired_payloads.insert(normalize_name(&payload_name));
    }

    for (name, payload_path) in &items {
        if !is_payload_name(name) || paired_payloads.contains(&normalize_name(name)) {
            continue;
        }
        result.item_count = result.item_count.saturating_add(1);
        if let Ok(metadata) = fs::symlink_metadata(payload_path) {
            if metadata.is_file() {
                result.total_size_bytes = result.total_size_bytes.saturating_add(metadata.len());
            }
        }
    }
    Ok(result)
}

fn is_safe_bin_directory(directory: &Path) -> bool {
    let is_plain_directory = |path: &Path| {
        fs::symlink_metadata(path).is_ok_and(|metadata| {
            metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata)
        })
    };
    // Both the per-user SID directory and its `$Recycle.Bin` parent must be ordinary
    // directories. A reparse point at either level could redirect a scan or deletion outside
    // the current user's bin even though the final path has the expected textual shape.
    directory
        .parent()
        .is_some_and(|parent| is_plain_directory(parent) && is_plain_directory(directory))
}

fn find_name<'a>(entries: &'a [(String, PathBuf)], expected: &str) -> Option<&'a Path> {
    entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(expected))
        .map(|(_, path)| path.as_path())
}

fn recycle_metadata_size(path: &Path) -> Option<i64> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file()
        || super::downloads_review::is_reparse_point(&metadata)
        || metadata.len() < 16
    {
        return None;
    }
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(8)).ok()?;
    let mut bytes = [0_u8; 8];
    file.read_exact(&mut bytes).ok()?;
    Some(i64::from_le_bytes(bytes))
}

fn is_metadata_name(name: &str) -> bool {
    has_prefix_and_suffix(name, "$I")
}

fn is_payload_name(name: &str) -> bool {
    has_prefix_and_suffix(name, "$R")
}

fn has_prefix_and_suffix(name: &str, prefix: &str) -> bool {
    name.len() >= 3
        && name
            .get(..2)
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

fn normalize_name(name: &str) -> String {
    name.to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::{
        is_metadata_name, is_payload_name, is_supported_recycle_drive_type, scan_bin_directory,
        WindowsKuduRecycleBinProvider,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_recycle_bin::{KuduRecycleBinCleanRequest, KuduRecycleBinProvider};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn recycle_bin_drive_filter_accepts_only_fixed_and_removable_volumes() {
        use windows::Win32::System::WindowsProgramming::{
            DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOTE, DRIVE_REMOVABLE,
        };

        assert!(is_supported_recycle_drive_type(DRIVE_FIXED));
        assert!(is_supported_recycle_drive_type(DRIVE_REMOVABLE));
        assert!(!is_supported_recycle_drive_type(DRIVE_REMOTE));
        assert!(!is_supported_recycle_drive_type(DRIVE_CDROM));
        assert!(!is_supported_recycle_drive_type(DRIVE_RAMDISK));
        assert!(!is_supported_recycle_drive_type(0));
    }

    #[test]
    fn recognizes_only_top_level_recycle_payload_and_metadata_names() {
        assert!(is_payload_name("$R123"));
        assert!(is_payload_name("$r123"));
        assert!(!is_payload_name("$R"));
        assert!(!is_payload_name("ordinary.txt"));
        assert!(is_metadata_name("$I123"));
        assert!(!is_metadata_name("$I"));
    }

    #[test]
    fn scan_counts_paired_items_and_orphan_payloads_without_walking_directories() {
        let root = test_directory();
        fs::create_dir_all(&root).unwrap();
        let metadata = root.join("$Ipaired");
        let payload = root.join("$Rpaired");
        let orphan_payload = root.join("$Rorphan");
        let orphan_metadata = root.join("$Imissing");
        let mut record = vec![0_u8; 16];
        record[8..16].copy_from_slice(&1234_i64.to_le_bytes());
        fs::write(metadata, record).unwrap();
        fs::write(payload, b"payload").unwrap();
        fs::write(&orphan_payload, b"12345").unwrap();
        fs::write(orphan_metadata, vec![0_u8; 16]).unwrap();
        fs::create_dir(root.join("$Rfolder")).unwrap();

        let result = scan_bin_directory(&root, &CancellationToken::default()).unwrap();
        assert_eq!(result.item_count, 3);
        assert_eq!(result.total_size_bytes, 1239);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_rejects_reparse_point_metadata_when_symlinks_are_available() {
        let root = test_directory();
        fs::create_dir_all(&root).unwrap();
        let external_metadata = test_directory().with_extension("metadata");
        let mut record = vec![0_u8; 16];
        record[8..16].copy_from_slice(&4096_i64.to_le_bytes());
        fs::write(&external_metadata, record).unwrap();
        let metadata_link = root.join("$Ipair");
        if let Err(error) = create_file_symlink(&external_metadata, &metadata_link) {
            let _ = fs::remove_file(&external_metadata);
            fs::remove_dir_all(&root).unwrap();
            if error.kind() == std::io::ErrorKind::PermissionDenied
                || error.raw_os_error() == Some(1314)
            {
                eprintln!("SKIP: 当前环境没有创建文件符号链接的权限：{error}");
                return;
            }
            panic!("创建回收站元数据符号链接失败：{error}");
        }
        fs::write(root.join("$Rpair"), b"payload").unwrap();

        let stats = scan_bin_directory(&root, &CancellationToken::default()).unwrap();
        assert_eq!(stats.item_count, 1);
        assert_eq!(stats.total_size_bytes, 7);

        fs::remove_file(metadata_link).unwrap();
        let _ = fs::remove_file(external_metadata);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn automatic_empty_fails_closed_before_accessing_or_mutating_recycle_bins() {
        let request = KuduRecycleBinCleanRequest {
            schedule_auto_apply: true,
            record_deletions: false,
        };

        let result = WindowsKuduRecycleBinProvider
            .empty(&request, &CancellationToken::default())
            .unwrap();

        assert!(result
            .mutation_not_performed_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("TOCTOU")));
        assert_eq!(result.payloads_deleted, 0);
    }

    #[cfg(windows)]
    fn create_file_symlink(
        target: &std::path::Path,
        link: &std::path::Path,
    ) -> std::io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[cfg(unix)]
    fn create_file_symlink(
        target: &std::path::Path,
        link: &std::path::Path,
    ) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    fn test_directory() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("anti-defender-recycle-bin-test-{nanos}"))
    }
}
