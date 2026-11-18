use app_core::cancellation::CancellationToken;
use app_core::cleanup_audit::CleanupCandidate;
use app_core::invalid_shortcut_scan::{
    InvalidShortcutCandidate, InvalidShortcutScanAudit, InvalidShortcutScanner,
};
use std::io::Read;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsInvalidShortcutScanner;

impl InvalidShortcutScanner for WindowsInvalidShortcutScanner {
    fn scan(
        &self,
        drive_roots: &[String],
        cancellation: &CancellationToken,
    ) -> InvalidShortcutScanAudit {
        #[cfg(windows)]
        {
            scan_windows_shortcuts(drive_roots, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (drive_roots, cancellation);
            failure("无效快捷方式扫描目前仅支持 Windows。")
        }
    }
}

#[cfg(windows)]
fn scan_windows_shortcuts(
    drive_roots: &[String],
    cancellation: &CancellationToken,
) -> InvalidShortcutScanAudit {
    if drive_roots.is_empty() {
        return failure("请至少选择一个扫描磁盘。");
    }
    let mut combined = InvalidShortcutScanAudit {
        candidates: vec![],
        scan_errors: vec![],
        cancelled: false,
        configuration_error: None,
    };
    for root in drive_roots {
        let audit = scan_windows_shortcuts_one_root(root, cancellation);
        if audit.cancelled {
            return cancelled(combined.scan_errors);
        }
        combined.scan_errors.extend(audit.scan_errors);
        if let Some(error) = audit.configuration_error {
            combined.configuration_error = Some(error);
            combined.candidates.clear();
            return combined;
        }
        combined.candidates.extend(audit.candidates);
    }
    combined.candidates.sort_by(|left, right| {
        left.file
            .path
            .to_lowercase()
            .cmp(&right.file.path.to_lowercase())
    });
    combined
}

#[cfg(windows)]
fn scan_windows_shortcuts_one_root(
    system_drive_root: &str,
    cancellation: &CancellationToken,
) -> InvalidShortcutScanAudit {
    let Some(root) = normalize_drive_root(system_drive_root) else {
        return failure("快捷方式扫描根目录必须是本地盘符根目录。");
    };
    if !root.is_dir() {
        return failure("快捷方式扫描根目录不可用。");
    }
    if let Err(error) = super::portable_migration::ensure_no_reparse_ancestors(&root) {
        return InvalidShortcutScanAudit {
            candidates: vec![],
            scan_errors: vec![error],
            cancelled: false,
            configuration_error: Some("扫描根目录包含重解析路径。".into()),
        };
    }
    if let Err(error) = initialize_shortcut_com() {
        return InvalidShortcutScanAudit {
            candidates: vec![],
            scan_errors: vec![error],
            cancelled: false,
            configuration_error: Some("初始化 Windows 快捷方式解析失败。".into()),
        };
    }
    let _com = ComApartment;
    let exclusions = vec![
        root.join("Windows\\WinSxS"),
        root.join("Windows\\Installer"),
        root.join("Program Files"),
        root.join("Program Files (x86)"),
    ]
    .into_iter()
    .chain(
        ["ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(std::path::PathBuf::from),
    )
    .collect::<Vec<_>>();
    let mut pending = vec![root.clone()];
    let mut candidates = Vec::new();
    let mut scan_errors = Vec::new();
    while let Some(directory) = pending.pop() {
        if cancellation.is_cancelled() {
            return cancelled(scan_errors);
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                scan_errors.push(format!("读取目录 {} 失败：{error}", directory.display()));
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_cancelled() {
                return cancelled(scan_errors);
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    scan_errors.push(format!(
                        "读取目录项失败（{}）：{error}",
                        directory.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            if excluded(&path, &exclusions) {
                continue;
            }
            match reparse_attributes(&path) {
                Ok(true) => continue,
                Ok(false) => {}
                Err(error) => {
                    scan_errors.push(format!("读取属性失败 {}：{error}", path.display()));
                    continue;
                }
            }
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    scan_errors.push(format!("读取元数据失败 {}：{error}", path.display()));
                    continue;
                }
            };
            if metadata.is_dir() {
                pending.push(path);
                continue;
            }
            if !metadata.is_file()
                || !path.extension().is_some_and(|extension| {
                    extension.to_string_lossy().eq_ignore_ascii_case("lnk")
                })
            {
                continue;
            }
            match inspect_shortcut(&path) {
                Ok(Some((reason, target))) => {
                    let current = match std::fs::symlink_metadata(&path) {
                        Ok(current) => current,
                        Err(error) => {
                            scan_errors
                                .push(format!("复核快捷方式失败 {}：{error}", path.display()));
                            continue;
                        }
                    };
                    if current.len() != metadata.len()
                        || current.modified().ok() != metadata.modified().ok()
                        || reparse_attributes(&path) != Ok(false)
                    {
                        scan_errors.push(format!("快捷方式在扫描期间发生变化：{}", path.display()));
                        continue;
                    }
                    let sha256 =
                        match super::sha256::sha256_file_cancellable(&path, Some(cancellation)) {
                            Ok(Some(digest)) => digest,
                            Ok(None) => return cancelled(scan_errors),
                            Err(error) => {
                                scan_errors.push(format!(
                                    "计算快捷方式指纹失败 {}：{error}",
                                    path.display()
                                ));
                                continue;
                            }
                        };
                    let after_hash = match std::fs::symlink_metadata(&path) {
                        Ok(metadata) => metadata,
                        Err(error) => {
                            scan_errors.push(format!(
                                "哈希后复核快捷方式失败 {}：{error}",
                                path.display()
                            ));
                            continue;
                        }
                    };
                    if after_hash.len() != current.len()
                        || after_hash.modified().ok() != current.modified().ok()
                        || reparse_attributes(&path) != Ok(false)
                    {
                        scan_errors.push(format!(
                            "快捷方式在计算指纹期间发生变化：{}",
                            path.display()
                        ));
                        continue;
                    }
                    let path_text = path.to_string_lossy().into_owned();
                    let modified = current
                        .modified()
                        .unwrap_or(std::time::UNIX_EPOCH)
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                    candidates.push(InvalidShortcutCandidate {
                        file: CleanupCandidate {
                            category: "CCleanerInvalidShortcut".into(),
                            root_path: root.to_string_lossy().into_owned(),
                            relative_path: path
                                .strip_prefix(&root)
                                .unwrap_or(&path)
                                .to_string_lossy()
                                .trim_start_matches(['\\', '/'])
                                .into(),
                            path: path_text,
                            byte_count: current.len(),
                            last_modified_unix_seconds: modified,
                        },
                        reason,
                        target,
                        sha256,
                    });
                }
                Ok(None) => {}
                Err(error) => {
                    scan_errors.push(format!("解析快捷方式失败 {}：{error}", path.display()))
                }
            }
        }
    }
    candidates.sort_by(|left, right| {
        left.file
            .path
            .to_lowercase()
            .cmp(&right.file.path.to_lowercase())
    });
    InvalidShortcutScanAudit {
        candidates,
        scan_errors,
        cancelled: false,
        configuration_error: None,
    }
}

#[cfg(windows)]
fn windows_shortcut_target_root(target: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::path::{Component, PathBuf, Prefix};

    let mut components = target.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(_, _))
        || !matches!(components.next(), Some(Component::RootDir))
    {
        return None;
    }
    Some(PathBuf::from(format!(
        "{}\\",
        prefix.as_os_str().to_string_lossy()
    )))
}

#[cfg(windows)]
fn shortcut_target_is_definitely_missing(target: &str) -> bool {
    let target_path = std::path::Path::new(target);
    let Some(root) = windows_shortcut_target_root(target_path) else {
        return false;
    };
    // An unavailable drive/share or any non-NotFound error is inconclusive;
    // don't report a shortcut as broken just because the target can't be probed.
    if std::fs::metadata(root).is_err() {
        return false;
    }
    matches!(
        std::fs::metadata(target_path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound
    )
}

#[cfg(windows)]
fn inspect_shortcut(path: &std::path::Path) -> Result<Option<(String, String)>, String> {
    let mut file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut header = [0_u8; 20];
    let count = file.read(&mut header).map_err(|error| error.to_string())?;
    const SIGNATURE: [u8; 4] = *b"L\0\0\0";
    const CLSID: [u8; 16] = [
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ];
    if count < 20 || header[..4] != SIGNATURE || header[4..20] != CLSID {
        return Ok(Some(("快捷方式文件已损坏".into(), String::new())));
    }
    let (link, _com) = load_shell_link(path)?;
    let mut target = vec![0_u16; 32768];
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0) }
        .map_err(|error| format!("读取目标失败：{error}"))?;
    let target = String::from_utf16_lossy(
        &target[..target
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(target.len())],
    )
    .trim()
    .to_owned();
    if target.is_empty() {
        return Ok(None);
    }
    let target = expand_environment(&target);
    if shortcut_target_is_definitely_missing(&target) {
        return Ok(Some(("指向缺失的文件或目录".into(), target)));
    }
    Ok(None)
}

#[cfg(windows)]
fn load_shell_link(
    path: &std::path::Path,
) -> Result<(windows::Win32::UI::Shell::IShellLinkW, ComApartment), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{ComInterface, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .map_err(|error| format!("初始化 COM 失败：{error}"))?;
    let com = ComApartment;
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|error| format!("创建 ShellLink 失败：{error}"))?;
    let persist: IPersistFile = link
        .cast()
        .map_err(|error| format!("获取 IPersistFile 失败：{error}"))?;
    unsafe { persist.Load(PCWSTR::from_raw(wide.as_ptr()), STGM_READ) }
        .map_err(|error| format!("读取快捷方式失败：{error}"))?;
    Ok((link, com))
}

#[cfg(windows)]
fn initialize_shortcut_com() -> Result<(), String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .map(|_| ())
        .map_err(|error| format!("{error}"))
}

#[cfg(windows)]
struct ComApartment;
#[cfg(windows)]
impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

#[cfg(windows)]
fn expand_environment(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('%') {
        output.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        let Some(end) = tail.find('%') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let name = &tail[..end];
        if name.is_empty() {
            output.push('%');
            rest = &tail[1..];
        } else {
            if let Some(value) = std::env::var_os(name) {
                output.push_str(&value.to_string_lossy());
            } else {
                output.push_str(&rest[start..start + end + 2]);
            }
            rest = &tail[end + 1..];
        }
    }
    output.push_str(rest);
    output
}

#[cfg(windows)]
fn normalize_drive_root(value: &str) -> Option<std::path::PathBuf> {
    use std::path::{Component, Path, PathBuf, Prefix};
    let path = Path::new(value);
    let components = path.components().collect::<Vec<_>>();
    (path.is_absolute()
        && components.len() == 2
        && matches!(components.first(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        && matches!(components[1], Component::RootDir))
    .then(|| {
        PathBuf::from(
            path.to_string_lossy()
                .trim_end_matches(['\\', '/'])
                .to_owned()
                + "\\",
        )
    })
}

#[cfg(windows)]
fn excluded(path: &std::path::Path, exclusions: &[std::path::PathBuf]) -> bool {
    let value = path
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    exclusions.iter().any(|item| {
        let item = item
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase();
        value == item || value.starts_with(&(item + "\\"))
    })
}

#[cfg(windows)]
fn reparse_attributes(path: &std::path::Path) -> Result<bool, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};
    let wide = path
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
    if attributes == u32::MAX {
        Err("GetFileAttributesW failed".into())
    } else {
        Ok(attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
    }
}

#[cfg(windows)]
fn failure(message: &str) -> InvalidShortcutScanAudit {
    InvalidShortcutScanAudit {
        candidates: vec![],
        scan_errors: vec![],
        cancelled: false,
        configuration_error: Some(message.into()),
    }
}

#[cfg(windows)]
fn cancelled(scan_errors: Vec<String>) -> InvalidShortcutScanAudit {
    InvalidShortcutScanAudit {
        candidates: vec![],
        scan_errors,
        cancelled: true,
        configuration_error: None,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::inspect_shortcut;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn rejects_a_corrupt_shortcut_header_without_resolving_it_as_a_valid_link() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "AntiDefender-invalid-shortcut-{}-{nonce}.lnk",
            std::process::id()
        ));
        std::fs::write(&path, b"not a shell link").expect("write invalid shortcut");
        let result = inspect_shortcut(&path).expect("corrupt header is reportable");
        std::fs::remove_file(path).expect("remove temporary shortcut");
        assert_eq!(result, Some(("快捷方式文件已损坏".into(), String::new())));
    }
}
