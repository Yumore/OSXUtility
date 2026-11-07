use app_core::cancellation::CancellationToken;
use app_core::defender_scan::{
    DefenderScanRequest, DefenderScanResult, DefenderScanStatus, DefenderScanner,
};
use app_core::error::AppError;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{CommandSpec, ProcessRunner};

#[derive(Clone, Debug, Default)]
pub struct WindowsDefenderScanner {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderEngineInfo {
    pub executable: PathBuf,
    pub file_version: Option<String>,
}

/// Reports the first installed Defender command-line engine in the same order used by the
/// legacy diagnostic helper. It does not start a scan or modify Defender state.
pub fn inspect_defender_engine() -> Result<Option<DefenderEngineInfo>, AppError> {
    #[cfg(windows)]
    {
        let Some(executable) = find_mpcmdrun()? else {
            return Ok(None);
        };
        let file_version = windows_file_version(&executable);
        Ok(Some(DefenderEngineInfo {
            executable,
            file_version,
        }))
    }

    #[cfg(not(windows))]
    {
        Ok(None)
    }
}

impl DefenderScanner for WindowsDefenderScanner {
    fn ensure_available(&self) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            locate_mpcmdrun()?;
            let system_root = std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .ok_or_else(|| AppError::new("无法读取 Windows SystemRoot。"))?;
            let service_control = system_root.join(r"System32\sc.exe");
            let result = ProcessRunner.run(
                &CommandSpec {
                    executable: service_control,
                    arguments: vec!["query".into(), "WinDefend".into()],
                    working_directory: None,
                    timeout: Duration::from_secs(10),
                    expected_sha256: None,
                },
                &CancellationToken::default(),
            )?;
            let output = format!("{}\n{}", result.stdout, result.stderr);
            if result.succeeded() && output.to_ascii_uppercase().contains("RUNNING") {
                Ok(())
            } else {
                Err(AppError::new(format!(
                    "WinDefend 服务当前不可用：{}",
                    output.trim()
                )))
            }
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("Microsoft Defender 目前仅支持 Windows。"))
        }
    }

    fn scan(&self, request: &DefenderScanRequest) -> Result<DefenderScanResult, AppError> {
        #[cfg(windows)]
        {
            ensure_elevated()?;
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("Defender 扫描状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = scan_with_mpcmdrun(request, &cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Err(AppError::new("Microsoft Defender 扫描目前仅支持 Windows。"))
        }
    }

    fn update_signatures(
        &self,
        signature_source: &str,
        unc_path: Option<&str>,
    ) -> Result<DefenderScanResult, AppError> {
        #[cfg(windows)]
        {
            ensure_elevated()?;
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("Defender 更新状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = update_signatures_with_mpcmdrun(signature_source, unc_path, &cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = (signature_source, unc_path);
            Err(AppError::new("Microsoft Defender 更新目前仅支持 Windows。"))
        }
    }

    fn cancel(&self) -> Result<DefenderScanResult, AppError> {
        #[cfg(windows)]
        {
            ensure_elevated()?;
            if let Ok(active) = self.active_cancellation.lock() {
                if let Some(cancellation) = active.as_ref() {
                    cancellation.cancel();
                }
            }
            cancel_mpcmdrun_scan()
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("Microsoft Defender 扫描目前仅支持 Windows。"))
        }
    }
}

#[cfg(windows)]
fn update_signatures_with_mpcmdrun(
    signature_source: &str,
    unc_path: Option<&str>,
    cancellation: &CancellationToken,
) -> Result<DefenderScanResult, AppError> {
    use app_core::defender_scan::DefenderScanLevel;
    let request = DefenderScanRequest {
        signature_source: signature_source.to_owned(),
        unc_path: unc_path.map(str::to_owned),
        ..DefenderScanRequest::default()
    };
    validate_request(&request)?;
    let executable = locate_mpcmdrun()?;
    let result = ProcessRunner.run(
        &command(
            &executable,
            signature_update_arguments(&request)?,
            Duration::from_secs(2 * 60 * 60),
        ),
        cancellation,
    )?;
    let succeeded = result.succeeded();
    let output = format!("{}{}", result.stdout, result.stderr);
    let status = signature_update_status(succeeded, result.cancelled);
    Ok(DefenderScanResult {
        level: DefenderScanLevel::Default,
        status,
        signature_update_exit_code: result.exit_code,
        scan_exit_code: None,
        scan_already_in_progress: false,
        elapsed_milliseconds: result.elapsed.as_millis(),
        output,
        message: if result.cancelled {
            "Microsoft Defender 安全智能更新已取消。".to_owned()
        } else if succeeded {
            "Microsoft Defender 安全智能更新已完成。".to_owned()
        } else if result.timed_out {
            "Microsoft Defender 安全智能更新超过等待时限。".to_owned()
        } else {
            "Microsoft Defender 安全智能更新未成功；请检查工具输出。".to_owned()
        },
    })
}

fn signature_update_status(succeeded: bool, cancelled: bool) -> DefenderScanStatus {
    if cancelled {
        DefenderScanStatus::Cancelled
    } else if succeeded {
        DefenderScanStatus::Success
    } else {
        DefenderScanStatus::Partial
    }
}

#[cfg(windows)]
fn scan_with_mpcmdrun(
    request: &DefenderScanRequest,
    cancellation: &CancellationToken,
) -> Result<DefenderScanResult, AppError> {
    use app_core::defender_scan::DefenderScanLevel;
    validate_request(request)?;
    let executable = locate_mpcmdrun()?;
    let custom_path = if request.level == DefenderScanLevel::Custom {
        let expanded = app_core::path_expansion::expand_windows_environment_variables(
            request.custom_path.as_deref().unwrap_or_default(),
        );
        let path = Path::new(&expanded)
            .canonicalize()
            .map_err(|error| AppError::new(format!("解析自定义扫描路径失败：{error}")))?;
        Some(path)
    } else {
        None
    };
    let timeout = Duration::from_secs(if request.timeout_days == 0 {
        30 * 24 * 60 * 60
    } else {
        (u64::from(request.timeout_days) + 1) * 24 * 60 * 60
    });
    let mut output = String::new();
    let mut signature_update_exit_code = None;
    let mut elapsed = Duration::ZERO;
    if !request.skip_signature_update {
        let arguments = signature_update_arguments(request)?;
        let result = ProcessRunner.run(&command(&executable, arguments, timeout), cancellation)?;
        signature_update_exit_code = result.exit_code;
        elapsed = elapsed.saturating_add(result.elapsed);
        append_output(&mut output, &result.stdout);
        append_output(&mut output, &result.stderr);
        if result.cancelled {
            return Ok(DefenderScanResult {
                level: request.level,
                status: DefenderScanStatus::Cancelled,
                signature_update_exit_code: result.exit_code,
                scan_exit_code: None,
                scan_already_in_progress: false,
                elapsed_milliseconds: elapsed.as_millis(),
                output,
                message: "扫描前的 Microsoft Defender 签名更新已取消；未启动扫描。".to_owned(),
            });
        }
    }

    let arguments = scan_arguments(request, custom_path.as_deref());
    let scan = ProcessRunner.run(&command(&executable, arguments, timeout), cancellation)?;
    elapsed = elapsed.saturating_add(scan.elapsed);
    let scan_output = format!("{}{}", scan.stdout, scan.stderr);
    append_output(&mut output, &scan.stdout);
    append_output(&mut output, &scan.stderr);
    let scan_already_in_progress = scan_output.contains("0x8050111c")
        || scan_output
            .to_ascii_lowercase()
            .contains("another scan already in progress");
    let scan_succeeded = scan.exit_code == Some(0) && !scan.timed_out && !scan.cancelled;
    let update_succeeded = request.skip_signature_update || signature_update_exit_code == Some(0);
    let status = scan_status(scan_succeeded, scan.cancelled, update_succeeded);
    let message = if scan_already_in_progress {
        "Windows Defender 已有扫描正在运行；本次没有启动新扫描。"
    } else if scan.timed_out {
        "Windows Defender 扫描超过等待时限。"
    } else if scan.cancelled {
        "Windows Defender 扫描已取消。"
    } else if status == DefenderScanStatus::Success {
        "签名更新和 Microsoft Defender 扫描已完成。"
    } else if scan_succeeded {
        "扫描完成，但签名更新失败；请检查工具输出。"
    } else {
        "Microsoft Defender 扫描失败；请检查工具输出和 Windows 安全中心历史记录。"
    };
    Ok(DefenderScanResult {
        level: request.level,
        status,
        signature_update_exit_code,
        scan_exit_code: scan.exit_code,
        scan_already_in_progress,
        elapsed_milliseconds: elapsed.as_millis(),
        output,
        message: message.to_owned(),
    })
}

#[cfg(windows)]
fn cancel_mpcmdrun_scan() -> Result<DefenderScanResult, AppError> {
    use app_core::defender_scan::DefenderScanLevel;
    let executable = locate_mpcmdrun()?;
    let result = ProcessRunner.run(
        &command(
            &executable,
            vec![OsString::from("-Scan"), OsString::from("-Cancel")],
            Duration::from_secs(60),
        ),
        &Default::default(),
    )?;
    let status = if result.succeeded() {
        DefenderScanStatus::Success
    } else {
        DefenderScanStatus::Partial
    };
    Ok(DefenderScanResult {
        level: DefenderScanLevel::Quick,
        status,
        signature_update_exit_code: None,
        scan_exit_code: result.exit_code,
        scan_already_in_progress: false,
        elapsed_milliseconds: result.elapsed.as_millis(),
        output: format!("{}{}", result.stdout, result.stderr),
        message: if result.succeeded() {
            "已向 Microsoft Defender 发送取消当前扫描的命令。".to_owned()
        } else {
            "取消扫描命令未成功；请检查工具输出。".to_owned()
        },
    })
}

#[cfg(windows)]
fn validate_request(request: &DefenderScanRequest) -> Result<(), AppError> {
    use app_core::defender_scan::DefenderScanLevel;
    if request.level == DefenderScanLevel::Custom
        && request
            .custom_path
            .as_deref()
            .map_or(true, |path| path.trim().is_empty())
    {
        return Err(AppError::new("Custom 扫描必须提供 CustomPath。"));
    }
    if request.level != DefenderScanLevel::Custom && request.custom_path.is_some() {
        return Err(AppError::new("CustomPath 仅适用于 Custom 扫描。"));
    }
    if request.level != DefenderScanLevel::Custom
        && (request.boot_sector_scan || request.disable_remediation)
    {
        return Err(AppError::new(
            "BootSectorScan 与 DisableRemediation 仅适用于 Custom 扫描。",
        ));
    }
    if request.cpu_throttling > 100 || request.timeout_days > 30 {
        return Err(AppError::new(
            "CpuThrottling 范围为 0–100，TimeoutDays 范围为 0–30。",
        ));
    }
    if !matches!(
        request.signature_source.as_str(),
        "Default" | "UNC" | "MMPC"
    ) {
        return Err(AppError::new(
            "SignatureUpdateSource 必须是 Default、UNC 或 MMPC。",
        ));
    }
    if request.unc_path.is_some() && request.signature_source != "UNC" {
        return Err(AppError::new("UncPath 仅适用于 UNC 签名更新来源。"));
    }
    Ok(())
}

fn signature_update_arguments(request: &DefenderScanRequest) -> Result<Vec<OsString>, AppError> {
    let mut arguments = vec![OsString::from("-SignatureUpdate")];
    match request.signature_source.as_str() {
        "Default" => {}
        "UNC" => {
            arguments.push(OsString::from("-UNC"));
            if let Some(path) = request
                .unc_path
                .as_deref()
                .filter(|path| !path.trim().is_empty())
            {
                arguments.push(OsString::from(path));
            }
        }
        "MMPC" => arguments.push(OsString::from("-MMPC")),
        _ => return Err(AppError::new("签名更新来源无效。")),
    }
    Ok(arguments)
}

fn scan_arguments(request: &DefenderScanRequest, custom_path: Option<&Path>) -> Vec<OsString> {
    let mut arguments = vec![
        OsString::from("-Scan"),
        OsString::from("-ScanType"),
        OsString::from(request.level.scan_type()),
    ];
    if let Some(path) = custom_path {
        arguments.push(OsString::from("-File"));
        arguments.push(path.as_os_str().to_owned());
    }
    if request.level == app_core::defender_scan::DefenderScanLevel::Custom
        && request.boot_sector_scan
    {
        arguments.push(OsString::from("-BootSectorScan"));
    }
    if request.level == app_core::defender_scan::DefenderScanLevel::Custom
        && request.disable_remediation
    {
        arguments.push(OsString::from("-DisableRemediation"));
    }
    if request.cpu_throttling > 0 {
        arguments.extend([
            OsString::from("-CpuThrottling"),
            OsString::from(request.cpu_throttling.to_string()),
        ]);
    }
    if request.timeout_days > 0 {
        arguments.extend([
            OsString::from("-Timeout"),
            OsString::from(request.timeout_days.to_string()),
        ]);
    }
    if request.return_hresult {
        arguments.push(OsString::from("-ReturnHR"));
    }
    arguments
}

fn scan_status(
    scan_succeeded: bool,
    scan_cancelled: bool,
    update_succeeded: bool,
) -> DefenderScanStatus {
    if scan_cancelled {
        DefenderScanStatus::Cancelled
    } else if scan_succeeded && update_succeeded {
        DefenderScanStatus::Success
    } else {
        DefenderScanStatus::Partial
    }
}

#[cfg(windows)]
pub(super) fn ensure_elevated() -> Result<(), AppError> {
    use app_core::platform::PlatformInfo;
    if app_platform_windows::WindowsPlatform
        .snapshot()
        .map_err(|error| AppError::new(error.to_string()))?
        .elevated
    {
        Ok(())
    } else {
        Err(AppError::new(
            "Microsoft Defender 扫描需要以管理员身份运行。请使用管理员权限重启程序。",
        ))
    }
}

#[cfg(windows)]
fn command(executable: &Path, arguments: Vec<OsString>, timeout: Duration) -> CommandSpec {
    CommandSpec {
        executable: executable.to_path_buf(),
        arguments,
        working_directory: executable.parent().map(Path::to_path_buf),
        timeout,
        expected_sha256: None,
    }
}

#[cfg(windows)]
pub(super) fn locate_mpcmdrun() -> Result<PathBuf, AppError> {
    find_mpcmdrun_in_trusted_locations()?
        .ok_or_else(|| AppError::new("找不到 Microsoft Defender 的 MpCmdRun.exe。"))
}

#[cfg(windows)]
fn find_mpcmdrun() -> Result<Option<PathBuf>, AppError> {
    if let Some(path) = find_mpcmdrun_in_trusted_locations()? {
        return Ok(Some(path));
    }
    let program_files = std::env::var("ProgramFiles")
        .map_err(|error| AppError::new(format!("无法读取 ProgramFiles：{error}")))?;
    if let Some(program_files_x86) = std::env::var_os("ProgramFiles(x86)") {
        if !program_files_x86
            .to_string_lossy()
            .eq_ignore_ascii_case(&program_files)
        {
            let fallback = PathBuf::from(program_files_x86)
                .join(r"Windows Defender")
                .join("MpCmdRun.exe");
            if fallback.is_file() {
                return Ok(Some(fallback));
            }
        }
    }

    if let Some(search_path) = std::env::var_os("PATH") {
        for directory in std::env::split_paths(&search_path) {
            let candidate = directory.join("MpCmdRun.exe");
            if candidate.is_file() {
                return Ok(Some(candidate));
            }
        }
    }
    Ok(None)
}

#[cfg(windows)]
fn find_mpcmdrun_in_trusted_locations() -> Result<Option<PathBuf>, AppError> {
    let program_data = std::env::var("ProgramData")
        .map_err(|error| AppError::new(format!("无法读取 ProgramData：{error}")))?;
    let platform_root = Path::new(&program_data).join(r"Microsoft\Windows Defender\Platform");
    if let Ok(entries) = std::fs::read_dir(&platform_root) {
        let mut directories = entries
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .collect::<Vec<_>>();
        directories.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));
        for directory in directories {
            let executable = directory.path().join("MpCmdRun.exe");
            if executable.is_file() {
                return Ok(Some(executable));
            }
        }
    }
    let program_files = std::env::var("ProgramFiles")
        .map_err(|error| AppError::new(format!("无法读取 ProgramFiles：{error}")))?;
    let fallback = Path::new(&program_files)
        .join(r"Windows Defender")
        .join("MpCmdRun.exe");
    if fallback.is_file() {
        return Ok(Some(fallback));
    }
    Ok(None)
}

#[cfg(windows)]
fn windows_file_version(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO,
    };

    const MAX_VERSION_RESOURCE_BYTES: u32 = 16 * 1024 * 1024;
    let path = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut ignored = 0u32;
    let size =
        unsafe { GetFileVersionInfoSizeW(PCWSTR::from_raw(path.as_ptr()), Some(&mut ignored)) };
    if size == 0 || size > MAX_VERSION_RESOURCE_BYTES {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    if !unsafe {
        GetFileVersionInfoW(
            PCWSTR::from_raw(path.as_ptr()),
            0,
            size,
            data.as_mut_ptr().cast(),
        )
    }
    .as_bool()
    {
        return None;
    }

    if let Some((translations, translation_length)) =
        query_version_value(&data, "\\VarFileInfo\\Translation")
    {
        let translation_byte_length = translation_length as usize;
        if translation_byte_length % 4 == 0
            && version_value_in_bounds(&data, translations, translation_byte_length)
        {
            let translation_bytes = unsafe {
                std::slice::from_raw_parts(translations.cast::<u8>(), translation_byte_length)
            };
            for pair in translation_bytes.chunks_exact(4) {
                let language = u16::from_le_bytes([pair[0], pair[1]]);
                let code_page = u16::from_le_bytes([pair[2], pair[3]]);
                let key = format!("\\StringFileInfo\\{language:04x}{code_page:04x}\\FileVersion");
                if let Some((value, length)) = query_version_value(&data, &key) {
                    let Some(byte_length) =
                        (length as usize).checked_mul(std::mem::size_of::<u16>())
                    else {
                        continue;
                    };
                    if length == 0
                        || length > 4096
                        || (value as usize) % std::mem::align_of::<u16>() != 0
                        || !version_value_in_bounds(&data, value, byte_length)
                    {
                        continue;
                    }
                    let value =
                        unsafe { std::slice::from_raw_parts(value.cast::<u16>(), length as usize) };
                    let version = String::from_utf16_lossy(value)
                        .trim_end_matches('\0')
                        .trim()
                        .to_owned();
                    if !version.is_empty() {
                        return Some(version);
                    }
                }
            }
        }
    }

    let (fixed, length) = query_version_value(&data, "\\")?;
    let fixed_file_info_size = std::mem::size_of::<VS_FIXEDFILEINFO>();
    if (length as usize) < fixed_file_info_size
        || !version_value_in_bounds(&data, fixed, fixed_file_info_size)
    {
        return None;
    }
    let fixed = unsafe { std::ptr::read_unaligned(fixed.cast::<VS_FIXEDFILEINFO>()) };
    if fixed.dwSignature != 0xFEEF04BD {
        return None;
    }
    Some(format!(
        "{}.{}.{}.{}",
        fixed.dwFileVersionMS >> 16,
        fixed.dwFileVersionMS & 0xFFFF,
        fixed.dwFileVersionLS >> 16,
        fixed.dwFileVersionLS & 0xFFFF
    ))
}

#[cfg(windows)]
fn version_value_in_bounds(data: &[u8], value: *mut std::ffi::c_void, byte_length: usize) -> bool {
    if value.is_null() {
        return false;
    }
    let Some(offset) = (value as usize).checked_sub(data.as_ptr() as usize) else {
        return false;
    };
    offset
        .checked_add(byte_length)
        .is_some_and(|end| end <= data.len())
}

#[cfg(windows)]
fn query_version_value(data: &[u8], query: &str) -> Option<(*mut std::ffi::c_void, u32)> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::VerQueryValueW;

    let query = query
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let mut value = std::ptr::null_mut();
    let mut length = 0u32;
    let found = unsafe {
        VerQueryValueW(
            data.as_ptr().cast(),
            PCWSTR::from_raw(query.as_ptr()),
            &mut value,
            &mut length,
        )
    }
    .as_bool();
    (found && !value.is_null() && length > 0).then_some((value, length))
}

#[cfg(windows)]
fn append_output(destination: &mut String, output: &str) {
    if output.trim().is_empty() {
        return;
    }
    if !destination.is_empty() {
        destination.push('\n');
    }
    destination.push_str(output.trim());
}

#[cfg(test)]
mod tests {
    use super::{scan_arguments, scan_status, signature_update_arguments, signature_update_status};
    use app_core::defender_scan::{DefenderScanLevel, DefenderScanRequest, DefenderScanStatus};
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn custom_scan_arguments_preserve_options_and_path() {
        let request = DefenderScanRequest {
            level: DefenderScanLevel::Custom,
            boot_sector_scan: true,
            cpu_throttling: 25,
            disable_remediation: true,
            return_hresult: true,
            timeout_days: 4,
            ..DefenderScanRequest::default()
        };
        assert_eq!(
            scan_arguments(&request, Some(Path::new(r"C:\Users\Example Folder"))),
            [
                "-Scan",
                "-ScanType",
                "3",
                "-File",
                r"C:\Users\Example Folder",
                "-BootSectorScan",
                "-DisableRemediation",
                "-CpuThrottling",
                "25",
                "-Timeout",
                "4",
                "-ReturnHR",
            ]
            .map(OsString::from)
        );
    }

    #[test]
    fn unc_signature_arguments_include_optional_share_path() {
        let request = DefenderScanRequest {
            signature_source: "UNC".to_owned(),
            unc_path: Some(r"\\server\share".to_owned()),
            ..DefenderScanRequest::default()
        };
        assert_eq!(
            signature_update_arguments(&request).expect("UNC source supported"),
            ["-SignatureUpdate", "-UNC", r"\\server\share",].map(OsString::from)
        );
    }

    #[test]
    fn multi_stage_result_status_reflects_completed_steps() {
        assert_eq!(scan_status(true, false, true), DefenderScanStatus::Success);
        assert_eq!(scan_status(true, false, false), DefenderScanStatus::Partial);
        assert_eq!(scan_status(false, false, true), DefenderScanStatus::Partial);
        assert_eq!(
            scan_status(false, false, false),
            DefenderScanStatus::Partial
        );
        assert_eq!(
            scan_status(false, true, false),
            DefenderScanStatus::Cancelled
        );
    }

    #[test]
    fn signature_update_status_preserves_cancellation() {
        assert_eq!(
            signature_update_status(false, true),
            DefenderScanStatus::Cancelled
        );
        assert_eq!(
            signature_update_status(true, false),
            DefenderScanStatus::Success
        );
        assert_eq!(
            signature_update_status(false, false),
            DefenderScanStatus::Partial
        );
    }
}
