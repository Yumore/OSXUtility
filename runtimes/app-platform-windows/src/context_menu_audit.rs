use app_core::cancellation::CancellationToken;
use app_core::context_menu_audit::{
    classify_context_menu_entry, ContextMenuAudit, ContextMenuEntry,
    ContextMenuMaintenanceProvider, ContextMenuRemovalRequest, ContextMenuRemovalResult,
    ContextMenuScanner, RESTORE_CONTEXT_MENU_CONFIRMATION,
};
use app_core::error::AppError;
#[cfg(windows)]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsContextMenuScanner;

impl ContextMenuScanner for WindowsContextMenuScanner {
    fn scan(&self) -> ContextMenuAudit {
        #[cfg(windows)]
        {
            scan_windows_context_menu()
        }
        #[cfg(not(windows))]
        {
            ContextMenuAudit {
                scan_errors: vec!["右键菜单注册表扫描目前仅支持 Windows。".into()],
                ..ContextMenuAudit::default()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsContextMenuMaintenance;

impl ContextMenuMaintenanceProvider for WindowsContextMenuMaintenance {
    fn remove_selected(
        &self,
        request: &ContextMenuRemovalRequest,
        cancellation: &CancellationToken,
    ) -> Result<ContextMenuRemovalResult, AppError> {
        #[cfg(windows)]
        {
            remove_windows_context_menu_entries(request, cancellation)
        }
        #[cfg(not(windows))]
        {
            let _ = (request, cancellation);
            Err(AppError::new("右键菜单项处置目前仅支持 Windows。"))
        }
    }

    fn restore_backup(&self, backup_file: &str, confirmation: &str) -> Result<String, AppError> {
        #[cfg(windows)]
        {
            restore_windows_context_menu_backup(backup_file, confirmation)
        }
        #[cfg(not(windows))]
        {
            let _ = (backup_file, confirmation);
            Err(AppError::new("右键菜单备份恢复目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn remove_windows_context_menu_entries(
    request: &ContextMenuRemovalRequest,
    cancellation: &CancellationToken,
) -> Result<ContextMenuRemovalResult, AppError> {
    if request.entries.is_empty()
        || request.confirmation != app_core::context_menu_audit::REMOVE_CONTEXT_MENU_CONFIRMATION
    {
        return Err(AppError::new("右键菜单处置请求缺少有效选择或确认短语。"));
    }
    if request
        .entries
        .iter()
        .any(|entry| entry.category == app_core::context_menu_audit::ContextMenuCategory::System)
        && !request.system_entries_confirmed
    {
        return Err(AppError::new("系统右键菜单项缺少独立风险确认。"));
    }
    let mut unique_paths = std::collections::BTreeSet::new();
    let subkeys = request
        .entries
        .iter()
        .map(|entry| {
            if !unique_paths.insert(entry.registry_path.to_lowercase()) {
                return Err(AppError::new("右键菜单处置请求包含重复注册表路径。"));
            }
            parse_context_menu_registry_path(&entry.registry_path).map(str::to_owned)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut result = ContextMenuRemovalResult::default();
    if cancellation.is_cancelled() {
        result.cancelled = true;
        return Ok(result);
    }
    let fresh = scan_windows_context_menu();
    if !fresh.scan_errors.is_empty() {
        return Err(AppError::new(
            "执行前重新扫描右键菜单时出现错误，未删除任何项目。",
        ));
    }
    let backup_directory = context_menu_backup_directory()?;
    ensure_context_menu_backup_directory(&backup_directory)?;
    for (index, (expected, subkey)) in request.entries.iter().zip(subkeys).enumerate() {
        if cancellation.is_cancelled() {
            result.cancelled = true;
            break;
        }
        let Some(current) = fresh.entries.iter().find(|entry| {
            entry
                .registry_path
                .eq_ignore_ascii_case(&expected.registry_path)
        }) else {
            result.failures.push(format!(
                "右键菜单项已变化或不存在，跳过：{}",
                expected.registry_path
            ));
            continue;
        };
        if current != expected {
            result.failures.push(format!(
                "右键菜单项内容与预览不同，跳过：{}",
                expected.registry_path
            ));
            continue;
        }
        let backup_file = unique_context_menu_backup_path(&backup_directory, index);
        let export = match run_reg_command(&[
            "export".into(),
            format!("HKCR\\{subkey}"),
            backup_file.to_string_lossy().into_owned(),
            "/y".into(),
        ]) {
            Ok(output) => output,
            Err(error) => {
                if std::fs::symlink_metadata(&backup_file).is_ok() {
                    result
                        .backup_files
                        .push(backup_file.to_string_lossy().into_owned());
                }
                result.failures.push(format!(
                    "导出 {} 的注册表备份时失败，未继续删除：{error}",
                    expected.registry_path
                ));
                continue;
            }
        };
        if !export.succeeded {
            result.failures.push(format!(
                "导出注册表备份失败，未删除 {}：{}",
                expected.registry_path,
                command_error_text(&export)
            ));
            let _ = std::fs::remove_file(&backup_file);
            continue;
        }
        let backup_metadata = match std::fs::symlink_metadata(&backup_file) {
            Ok(metadata) => metadata,
            Err(error) => {
                result
                    .backup_files
                    .push(backup_file.to_string_lossy().into_owned());
                result.failures.push(format!(
                    "已导出注册表备份，但无法读取备份文件 {}：{error}。未继续删除。",
                    backup_file.display()
                ));
                continue;
            }
        };
        if !backup_metadata.is_file() || backup_metadata.len() == 0 {
            result.failures.push(format!(
                "注册表备份为空或不是普通文件，未删除 {}。",
                expected.registry_path
            ));
            let _ = std::fs::remove_file(&backup_file);
            continue;
        }
        if let Err(error) = ensure_no_reparse_ancestors(&backup_file) {
            result
                .backup_files
                .push(backup_file.to_string_lossy().into_owned());
            result.failures.push(format!(
                "备份路径校验失败，未删除 {}；备份已保留：{error}",
                expected.registry_path
            ));
            continue;
        }
        match read_current_context_menu_entry(expected) {
            Ok(Some(current)) if current == *expected => {}
            Ok(_) => {
                result
                    .backup_files
                    .push(backup_file.to_string_lossy().into_owned());
                result.failures.push(format!(
                    "导出备份后右键菜单项发生变化，未删除；备份已保留：{}",
                    expected.registry_path
                ));
                continue;
            }
            Err(error) => {
                result
                    .backup_files
                    .push(backup_file.to_string_lossy().into_owned());
                result.failures.push(format!(
                    "导出备份后复核 {} 失败，未删除；备份已保留：{error}",
                    expected.registry_path
                ));
                continue;
            }
        }
        match delete_context_menu_registry_key(&subkey) {
            Ok(()) => {
                result
                    .removed_registry_paths
                    .push(expected.registry_path.clone());
                result
                    .backup_files
                    .push(backup_file.to_string_lossy().into_owned());
            }
            Err(error) => {
                result
                    .backup_files
                    .push(backup_file.to_string_lossy().into_owned());
                result.failures.push(format!(
                    "删除 {} 失败；备份已保留于 {}：{error}",
                    expected.registry_path,
                    backup_file.display()
                ));
            }
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn read_current_context_menu_entry(
    expected: &ContextMenuEntry,
) -> Result<Option<ContextMenuEntry>, AppError> {
    let subkey = parse_context_menu_registry_path(&expected.registry_path)?;
    let target = expected
        .detail
        .split_once(" | 来源: ")
        .map(|(target, _)| target)
        .ok_or_else(|| AppError::new("右键菜单预览详情格式无效。"))?;
    if !subkey.eq_ignore_ascii_case(&format!(r"{target}\{}", expected.name)) {
        return Err(AppError::new("右键菜单预览名称与注册表路径不一致。"));
    }
    if !registry_key_exists(subkey)? {
        return Ok(None);
    }
    let mut scan_errors = Vec::new();
    let source = query_context_menu_source(target, &expected.name, &mut scan_errors);
    if !scan_errors.is_empty() {
        return Err(AppError::new(scan_errors.join("；")));
    }
    let category = classify_context_menu_entry(
        target,
        &expected.name,
        source.as_deref(),
        &std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()),
    );
    let source_detail = source
        .as_deref()
        .filter(|source| !source.trim().is_empty())
        .unwrap_or("来源未识别");
    Ok(Some(ContextMenuEntry {
        category,
        name: expected.name.clone(),
        detail: format!("{target} | 来源: {source_detail}"),
        registry_path: expected.registry_path.clone(),
    }))
}

#[cfg(windows)]
fn registry_key_exists(subkey: &str) -> Result<bool, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegOpenKeyExW, HKEY_CLASSES_ROOT, KEY_READ};

    let key_path = to_wide(subkey);
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR::from_raw(key_path.as_ptr()),
            0,
            KEY_READ,
            &mut key,
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return Ok(false);
    }
    if status.0 != 0 {
        return Err(AppError::new(format!(
            "复核右键菜单注册表项失败（错误码 {}）。",
            status.0
        )));
    }
    unsafe {
        windows::Win32::System::Registry::RegCloseKey(key);
    }
    Ok(true)
}

#[cfg(windows)]
fn restore_windows_context_menu_backup(
    backup_file: &str,
    confirmation: &str,
) -> Result<String, AppError> {
    if confirmation != RESTORE_CONTEXT_MENU_CONFIRMATION {
        return Err(AppError::new("右键菜单备份还原确认短语不匹配。"));
    }
    let backup_directory = context_menu_backup_directory()?;
    let requested = PathBuf::from(backup_file);
    if !requested.is_absolute() {
        return Err(AppError::new("注册表备份路径必须为绝对路径。"));
    }
    let parent = requested
        .parent()
        .ok_or_else(|| AppError::new("注册表备份路径无父目录。"))?;
    if !paths_equal(parent, &backup_directory) {
        return Err(AppError::new(
            "只允许导入 AntiDefender 管理的右键菜单备份目录中的文件。",
        ));
    }
    let name = requested
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| AppError::new("注册表备份文件名无效。"))?;
    if !name.starts_with("context-menu-backup-")
        || !requested
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("reg"))
    {
        return Err(AppError::new("所选文件不是受支持的右键菜单备份。"));
    }
    let metadata = std::fs::symlink_metadata(&requested)
        .map_err(|error| AppError::new(format!("读取注册表备份失败：{error}")))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 16 * 1024 * 1024 {
        return Err(AppError::new(
            "注册表备份必须是 1 字节至 16 MiB 的普通文件。",
        ));
    }
    ensure_no_reparse_ancestors(&requested)?;
    validate_context_menu_reg_file(&requested)?;
    let import = run_reg_command(&["import".into(), requested.to_string_lossy().into_owned()])
        .map_err(|error| {
            AppError::new(format!(
                "导入右键菜单备份失败或超时；注册表可能已部分恢复，请重新扫描：{error}"
            ))
        })?;
    if !import.succeeded {
        return Err(AppError::new(format!(
            "导入右键菜单备份失败或超时；注册表可能已部分恢复，请重新扫描：{}",
            command_error_text(&import)
        )));
    }
    Ok(format!("已导入右键菜单注册表备份：{}", requested.display()))
}

#[cfg(windows)]
fn validate_context_menu_reg_file(path: &Path) -> Result<(), AppError> {
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::new(format!("读取注册表备份内容失败：{error}")))?;
    let text = if bytes.starts_with(&[0xff, 0xfe]) {
        if (bytes.len() - 2) % 2 != 0 {
            return Err(AppError::new("注册表备份 UTF-16 内容长度无效。"));
        }
        let words = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        String::from_utf16(&words)
            .map_err(|error| AppError::new(format!("注册表备份 UTF-16 内容无效：{error}")))?
    } else {
        String::from_utf8(bytes)
            .map_err(|error| AppError::new(format!("注册表备份文本编码无效：{error}")))?
    };
    let mut section_count = 0usize;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            if line.starts_with("[-") {
                return Err(AppError::new("注册表备份包含删除指令，拒绝导入。"));
            }
            let key = &line[1..line.len() - 1];
            let key = key
                .get(.."HKEY_CLASSES_ROOT\\".len())
                .filter(|prefix| prefix.eq_ignore_ascii_case("HKEY_CLASSES_ROOT\\"))
                .map(|_| &key["HKEY_CLASSES_ROOT\\".len()..])
                .or_else(|| {
                    key.get(.."HKCR\\".len())
                        .filter(|prefix| prefix.eq_ignore_ascii_case("HKCR\\"))
                        .map(|_| &key["HKCR\\".len()..])
                })
                .ok_or_else(|| AppError::new("注册表备份包含 HKCR 以外的路径，拒绝导入。"))?;
            parse_context_menu_registry_path(&format!("HKCR\\{key}"))?;
            section_count = section_count.saturating_add(1);
        }
    }
    if section_count == 0 {
        return Err(AppError::new("注册表备份中没有允许的右键菜单项。"));
    }
    Ok(())
}

#[cfg(windows)]
fn parse_context_menu_registry_path(path: &str) -> Result<&str, AppError> {
    const ALLOWED_ROOTS: [&str; 6] = [
        r"*\shell\",
        r"*\shellex\ContextMenuHandlers\",
        r"Directory\shell\",
        r"Directory\Background\shell\",
        r"Folder\shell\",
        r"Folder\shellex\ContextMenuHandlers\",
    ];
    let subkey = path
        .strip_prefix("HKCR\\")
        .ok_or_else(|| AppError::new("右键菜单注册表路径必须位于 HKCR。"))?;
    if subkey.contains('\0')
        || subkey.contains('/')
        || subkey.split('\\').any(|component| component.is_empty())
        || !ALLOWED_ROOTS.iter().any(|root| {
            subkey
                .get(..root.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(root))
        })
    {
        return Err(AppError::new("右键菜单注册表路径不在允许的扫描根目录中。"));
    }
    Ok(subkey)
}

#[cfg(windows)]
fn delete_context_menu_registry_key(subkey: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW, HKEY_CLASSES_ROOT};

    let wide = to_wide(subkey);
    let status = unsafe { RegDeleteTreeW(HKEY_CLASSES_ROOT, PCWSTR::from_raw(wide.as_ptr())) };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return Ok(());
    }
    if status.0 != 0 {
        return Err(format!("清除右键菜单子项失败（错误码 {}）。", status.0));
    }
    let status = unsafe { RegDeleteKeyW(HKEY_CLASSES_ROOT, PCWSTR::from_raw(wide.as_ptr())) };
    if status.0 == 0 || status.0 == ERROR_FILE_NOT_FOUND.0 {
        Ok(())
    } else {
        Err(format!("删除右键菜单项失败（错误码 {}）。", status.0))
    }
}

#[cfg(windows)]
fn context_menu_backup_directory() -> Result<PathBuf, AppError> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法备份右键菜单注册表项。"))?;
    let path = PathBuf::from(local)
        .join("AntiDefender")
        .join("context-menu-backups");
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 不是绝对路径，拒绝保存右键菜单备份。",
        ));
    }
    Ok(path)
}

#[cfg(windows)]
fn ensure_context_menu_backup_directory(path: &Path) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        ensure_no_reparse_ancestors(parent)?;
    }
    std::fs::create_dir_all(path)
        .map_err(|error| AppError::new(format!("创建右键菜单备份目录失败：{error}")))?;
    ensure_no_reparse_ancestors(path)
}

#[cfg(windows)]
fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT};

    if !path.is_absolute() {
        return Err(AppError::new("右键菜单备份路径必须为绝对路径。"));
    }
    for ancestor in path.ancestors() {
        let wide = ancestor
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
        if attributes == u32::MAX {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound
                || error.raw_os_error() == Some(ERROR_PATH_NOT_FOUND.0 as i32)
            {
                continue;
            }
            return Err(AppError::new(format!(
                "读取右键菜单备份路径属性失败：{}",
                ancestor.display()
            )));
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(AppError::new(format!(
                "右键菜单备份路径包含重解析点，拒绝访问：{}",
                ancestor.display()
            )));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn paths_equal(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[cfg(windows)]
fn unique_context_menu_backup_path(directory: &Path, index: usize) -> PathBuf {
    static NEXT_BACKUP_ID: AtomicU64 = AtomicU64::new(1);
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let id = NEXT_BACKUP_ID.fetch_add(1, Ordering::Relaxed);
    directory.join(format!(
        "context-menu-backup-{timestamp}-{}-{index}-{id}.reg",
        std::process::id()
    ))
}

#[cfg(windows)]
fn run_reg_command(arguments: &[String]) -> Result<RegCommandOutput, AppError> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    let system_root = std::env::var("SystemRoot")
        .map_err(|error| AppError::new(format!("读取 SystemRoot 失败：{error}")))?;
    let executable = Path::new(&system_root).join("System32").join("reg.exe");
    if !executable.is_absolute() || !executable.is_file() {
        return Err(AppError::new("找不到系统目录中的 reg.exe。"));
    }
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
    let mut child = command
        .spawn()
        .map_err(|error| AppError::new(format!("启动系统 reg.exe 失败：{error}")))?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let stdout_reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout
            .take(1_048_577)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let stderr_reader = thread::spawn(move || {
        let mut output = Vec::new();
        stderr
            .take(1_048_577)
            .read_to_end(&mut output)
            .map(|_| output)
    });
    let started = Instant::now();
    let status = loop {
        if started.elapsed() >= Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(AppError::new("reg.exe 操作超过 60 秒，已终止当前命令。"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::new(format!("读取 reg.exe 状态失败：{error}")));
            }
        }
    };
    let stdout = stdout_reader
        .join()
        .map_err(|_| AppError::new("读取 reg.exe 输出线程异常退出。"))?
        .map_err(|error| AppError::new(format!("读取 reg.exe 输出失败：{error}")))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| AppError::new("读取 reg.exe 错误输出线程异常退出。"))?
        .map_err(|error| AppError::new(format!("读取 reg.exe 错误输出失败：{error}")))?;
    Ok(RegCommandOutput {
        succeeded: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

#[cfg(windows)]
struct RegCommandOutput {
    succeeded: bool,
    stdout: String,
    stderr: String,
}

#[cfg(windows)]
fn command_error_text(output: &RegCommandOutput) -> String {
    [output.stderr.trim(), output.stdout.trim()]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(windows)]
fn scan_windows_context_menu() -> ContextMenuAudit {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS};
    use windows::Win32::System::Registry::{
        RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT, KEY_READ,
    };

    const TARGETS: [&str; 6] = [
        r"*\shell",
        r"*\shellex\ContextMenuHandlers",
        r"Directory\shell",
        r"Directory\Background\shell",
        r"Folder\shell",
        r"Folder\shellex\ContextMenuHandlers",
    ];
    let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut audit = ContextMenuAudit::default();
    for target in TARGETS {
        let target_wide = to_wide(target);
        let mut target_handle = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CLASSES_ROOT,
                PCWSTR::from_raw(target_wide.as_ptr()),
                0,
                KEY_READ,
                &mut target_handle,
            )
        };
        if status.0 == ERROR_FILE_NOT_FOUND.0 {
            continue;
        }
        if status.0 != 0 {
            audit.scan_errors.push(format!(
                "打开右键菜单注册表目录 HKCR\\{target} 失败（错误码 {}）。",
                status.0
            ));
            continue;
        }
        let target_key = RegistryKey(target_handle);
        let mut index = 0u32;
        loop {
            let mut name = vec![0u16; 4096];
            let mut name_length = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    target_key.0,
                    index,
                    PWSTR::from_raw(name.as_mut_ptr()),
                    &mut name_length,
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
                audit.scan_errors.push(format!(
                    "枚举 HKCR\\{target} 第 {index} 项失败（错误码 {}）。",
                    status.0
                ));
                continue;
            }
            let name = String::from_utf16_lossy(&name[..name_length as usize]);
            let entry_path = format!(r"{target}\{name}");
            let source = query_context_menu_source(target, &name, &mut audit.scan_errors);
            let category =
                classify_context_menu_entry(target, &name, source.as_deref(), &system_root);
            let source_detail = source
                .as_deref()
                .filter(|source| !source.trim().is_empty())
                .unwrap_or("来源未识别");
            audit.entries.push(ContextMenuEntry {
                category,
                name,
                detail: format!("{target} | 来源: {source_detail}"),
                registry_path: format!("HKCR\\{entry_path}"),
            });
        }
    }
    audit.entries.sort_by(|left, right| {
        left.registry_path
            .to_lowercase()
            .cmp(&right.registry_path.to_lowercase())
    });
    audit
}

#[cfg(windows)]
fn query_context_menu_source(
    target: &str,
    name: &str,
    scan_errors: &mut Vec<String>,
) -> Option<String> {
    let entry_path = format!(r"{target}\{name}");
    if let Some(command) = read_registry_default(&format!(r"{entry_path}\command"), scan_errors) {
        if !command.trim().is_empty() {
            return Some(command.trim().to_owned());
        }
    }
    let clsid = read_registry_default(&entry_path, scan_errors)
        .filter(|value| !value.trim().is_empty())
        .or_else(|| is_clsid(name).then(|| name.to_owned()))?;
    read_registry_default(
        &format!(r"CLSID\{}\InprocServer32", clsid.trim()),
        scan_errors,
    )
}

#[cfg(windows)]
fn read_registry_default(subkey: &str, scan_errors: &mut Vec<String>) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        RegGetValueW, RegOpenKeyExW, HKEY_CLASSES_ROOT, KEY_READ, RRF_RT_REG_EXPAND_SZ,
        RRF_RT_REG_SZ,
    };

    let subkey_wide = to_wide(subkey);
    let mut key_handle = windows::Win32::System::Registry::HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR::from_raw(subkey_wide.as_ptr()),
            0,
            KEY_READ,
            &mut key_handle,
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return None;
    }
    if status.0 != 0 {
        scan_errors.push(format!(
            "打开右键菜单来源 {subkey} 失败（错误码 {}）。",
            status.0
        ));
        return None;
    }
    let key = RegistryKey(key_handle);
    let accepted = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            key.0,
            PCWSTR::null(),
            PCWSTR::null(),
            accepted,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status.0 == ERROR_FILE_NOT_FOUND.0 {
        return None;
    }
    if status.0 != 0 {
        scan_errors.push(format!(
            "读取右键菜单来源 {subkey} 默认值失败（错误码 {}）。",
            status.0
        ));
        return None;
    }
    if bytes > 1_048_576 {
        scan_errors.push(format!("右键菜单来源 {subkey} 默认值超过安全长度。"));
        return None;
    }
    let mut value = vec![0u16; bytes.div_ceil(2) as usize];
    let status = unsafe {
        RegGetValueW(
            key.0,
            PCWSTR::null(),
            PCWSTR::null(),
            accepted,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.0 != 0 {
        scan_errors.push(format!(
            "读取右键菜单来源 {subkey} 默认值数据失败（错误码 {}）。",
            status.0
        ));
        return None;
    }
    let end = value
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(value.len());
    Some(String::from_utf16_lossy(&value[..end]))
}

#[cfg(windows)]
fn is_clsid(value: &str) -> bool {
    let Some(guid) = value
        .strip_prefix('{')
        .and_then(|value| value.strip_suffix('}'))
    else {
        return false;
    };
    guid.len() == 36
        && guid
            .chars()
            .enumerate()
            .all(|(index, character)| match index {
                8 | 13 | 18 | 23 => character == '-',
                _ => character.is_ascii_hexdigit(),
            })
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
            windows::Win32::System::Registry::RegCloseKey(self.0);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{parse_context_menu_registry_path, validate_context_menu_reg_file};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn registry_path_validation_limits_deletion_to_the_six_scanned_roots() {
        assert_eq!(
            parse_context_menu_registry_path(r"HKCR\*\shell\vendor")
                .expect("scanned shell root is allowed"),
            r"*\shell\vendor"
        );
        assert_eq!(
            parse_context_menu_registry_path(r"HKCR\Folder\shellex\ContextMenuHandlers\vendor")
                .expect("scanned folder handler root is allowed"),
            r"Folder\shellex\ContextMenuHandlers\vendor"
        );
        assert!(parse_context_menu_registry_path(r"HKCR\CLSID\{vendor}").is_err());
        assert!(parse_context_menu_registry_path(r"HKCU\Software\Vendor").is_err());
    }

    #[test]
    fn registry_backup_import_rejects_paths_outside_context_menu_roots() {
        let path = std::env::temp_dir().join(format!(
            "antidefender-context-menu-backup-validation-{}-{}.reg",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock is after epoch")
                .as_nanos()
        ));
        std::fs::write(
            &path,
            "Windows Registry Editor Version 5.00\n[HKEY_CLASSES_ROOT\\*\\shell\\vendor]\n\"Test\"=\"ok\"\n",
        )
        .expect("write allowed registry backup fixture");
        assert!(validate_context_menu_reg_file(&path).is_ok());
        std::fs::write(
            &path,
            "Windows Registry Editor Version 5.00\n[hkey_classes_root\\*\\shell\\vendor]\n\"Test\"=\"ok\"\n",
        )
        .expect("write case-insensitive allowed registry backup fixture");
        assert!(validate_context_menu_reg_file(&path).is_ok());
        std::fs::write(
            &path,
            "Windows Registry Editor Version 5.00\n[HKEY_LOCAL_MACHINE\\Software\\Vendor]\n",
        )
        .expect("write disallowed registry backup fixture");
        assert!(validate_context_menu_reg_file(&path).is_err());
        std::fs::write(
            &path,
            "Windows Registry Editor Version 5.00\n[-HKEY_CLASSES_ROOT\\*\\shell\\vendor]\n",
        )
        .expect("write deletion directive fixture");
        assert!(validate_context_menu_reg_file(&path).is_err());
        std::fs::remove_file(path).expect("remove registry backup fixture");
    }
}
