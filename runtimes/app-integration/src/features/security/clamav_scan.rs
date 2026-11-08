use app_core::cancellation::CancellationToken;
use app_core::clamav_scan::{
    scan_status, validate_custom_path, ClamAvRuntimeUpdateResult, ClamAvScanRequest,
    ClamAvScanResult, ClamAvScanSummary, ClamAvScanner, ClamAvStatus, ClamAvUpdateResult,
};
use app_core::error::AppError;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{CommandSpec, ProcessRunner};

#[derive(Clone, Debug, Default)]
pub struct WindowsClamAvScanner {
    active_cancellation: Arc<Mutex<Option<CancellationToken>>>,
}

impl ClamAvScanner for WindowsClamAvScanner {
    fn scan(&self, request: &ClamAvScanRequest) -> Result<ClamAvScanResult, AppError> {
        #[cfg(windows)]
        {
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("ClamAV 扫描状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = scan_with_clamav(request, &cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            Err(AppError::new("ClamAV 扫描目前仅支持 Windows。"))
        }
    }

    fn update_database(&self) -> Result<ClamAvUpdateResult, AppError> {
        #[cfg(windows)]
        {
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("ClamAV 操作状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = update_clamav_database(&cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("ClamAV 病毒库更新目前仅支持 Windows。"))
        }
    }

    fn update_runtime(&self) -> Result<ClamAvRuntimeUpdateResult, AppError> {
        #[cfg(windows)]
        {
            let cancellation = CancellationToken::default();
            *self
                .active_cancellation
                .lock()
                .map_err(|_| AppError::new("ClamAV 操作状态锁不可用。"))? =
                Some(cancellation.clone());
            let result = crate::clamav_runtime::update_clamav_runtime(&cancellation);
            if let Ok(mut active) = self.active_cancellation.lock() {
                *active = None;
            }
            result
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("ClamAV 运行时更新目前仅支持 Windows。"))
        }
    }

    fn ensure_local_scan_ready(&self) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            let root = application_root()?;
            locate_scanner(&root)?;
            let database = root.join(r"databases\clamAv\current");
            if clamav_database_ready(&database) {
                Ok(())
            } else {
                Err(AppError::new(format!(
                    "ClamAV 病毒库不可用：{}",
                    database.display()
                )))
            }
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("ClamAV 扫描目前仅支持 Windows。"))
        }
    }

    fn cancel_scan(&self) -> Result<(), AppError> {
        if let Ok(active) = self.active_cancellation.lock() {
            if let Some(token) = active.as_ref() {
                token.cancel();
                return Ok(());
            }
        }
        Err(AppError::new("当前没有正在运行的 ClamAV 扫描。"))
    }
}

#[cfg(windows)]
fn scan_with_clamav(
    request: &ClamAvScanRequest,
    cancellation: &CancellationToken,
) -> Result<ClamAvScanResult, AppError> {
    let custom_path = validate_custom_path(request.custom_path.as_deref())?;
    let target = match custom_path.as_deref() {
        Some(path) => PathBuf::from(path),
        None => system_users_path()?,
    };
    let root = application_root()?;
    let scanner = locate_scanner(&root)?;
    let database = root.join(r"databases\clamAv\current");
    let mut update = None;
    if !clamav_database_ready(&database) {
        if request.skip_database_update {
            return Err(AppError::new(
                "ClamAV 病毒库未就绪；当前流程禁止重复下载数据库。",
            ));
        }
        let result = update_clamav_database_with_root(&root, cancellation)?;
        if result.status == ClamAvStatus::Cancelled {
            return Ok(ClamAvScanResult {
                status: ClamAvStatus::Cancelled,
                scan_level: if custom_path.is_some() {
                    "Custom"
                } else {
                    "Full"
                }
                .to_owned(),
                target_path: target.display().to_string(),
                scanner_path: scanner.display().to_string(),
                database_path: database.display().to_string(),
                update: Some(result.clone()),
                scan_exit_code: None,
                elapsed_milliseconds: result.elapsed_milliseconds,
                summary: ClamAvScanSummary::default(),
                output: result.output.clone(),
                message: "ClamAV 病毒库更新已取消；未启动扫描。".to_owned(),
            });
        }
        if !clamav_database_ready(&database) {
            return Ok(ClamAvScanResult {
                status: ClamAvStatus::Failure,
                scan_level: if custom_path.is_some() {
                    "Custom"
                } else {
                    "Full"
                }
                .to_owned(),
                target_path: target.display().to_string(),
                scanner_path: scanner.display().to_string(),
                database_path: database.display().to_string(),
                update: Some(result.clone()),
                scan_exit_code: None,
                elapsed_milliseconds: result.elapsed_milliseconds,
                summary: ClamAvScanSummary::default(),
                output: result.output.clone(),
                message: format!("ClamAV 病毒库仍未就绪，扫描已停止：{}", result.message),
            });
        }
        update = Some(result);
    }
    if cancellation.is_cancelled() {
        let elapsed = update
            .as_ref()
            .map_or(0, |result| result.elapsed_milliseconds);
        return Ok(ClamAvScanResult {
            status: ClamAvStatus::Cancelled,
            scan_level: if custom_path.is_some() {
                "Custom"
            } else {
                "Full"
            }
            .to_owned(),
            target_path: target.display().to_string(),
            scanner_path: scanner.display().to_string(),
            database_path: database.display().to_string(),
            update,
            scan_exit_code: None,
            elapsed_milliseconds: elapsed,
            summary: ClamAvScanSummary::default(),
            output: String::new(),
            message: "ClamAV 扫描已取消；扫描进程未启动。".to_owned(),
        });
    }
    let timeout = Duration::from_secs(24 * 60 * 60);
    let scan = ProcessRunner.run(
        &command(&scanner, scan_arguments(&database, &target), timeout),
        cancellation,
    )?;
    let scan_elapsed = scan.elapsed;
    let output = join_output(&scan.stdout, &scan.stderr);
    let summary = ClamAvScanSummary::parse(&output);
    let status = if scan.cancelled {
        ClamAvStatus::Cancelled
    } else {
        scan_status(
            scan.exit_code,
            summary.scanned_files,
            summary.infected_files,
            scan.timed_out,
        )
    };
    let message = if scan.cancelled {
        "ClamAV 扫描已取消。".to_owned()
    } else if scan.timed_out {
        format!(
            "ClamAV 扫描超时；已扫描 {} 个文件，发现 {} 个感染文件。",
            summary.scanned_files, summary.infected_files
        )
    } else if scan.exit_code == Some(1) {
        format!("ClamAV 扫描发现 {} 个感染文件。", summary.infected_files)
    } else if status == ClamAvStatus::Success {
        "ClamAV 扫描完成，未发现威胁。".to_owned()
    } else if summary.scanned_files == 0 {
        "ClamAV 扫描在开始处理文件前失败；请检查安装和病毒库目录。".to_owned()
    } else {
        format!(
            "ClamAV 扫描部分完成；退出代码 {:?}，扫描 {} 个文件，发现 {} 个感染文件。",
            scan.exit_code, summary.scanned_files, summary.infected_files
        )
    };
    let update_elapsed = update
        .as_ref()
        .map_or(0, |result| result.elapsed_milliseconds);
    Ok(ClamAvScanResult {
        status,
        scan_level: if custom_path.is_some() {
            "Custom"
        } else {
            "Full"
        }
        .to_owned(),
        target_path: target.display().to_string(),
        scanner_path: scanner.display().to_string(),
        database_path: database.display().to_string(),
        update,
        scan_exit_code: scan.exit_code,
        elapsed_milliseconds: scan_elapsed.as_millis().saturating_add(update_elapsed),
        summary,
        output,
        message,
    })
}

#[cfg(windows)]
fn update_clamav_database(
    cancellation: &CancellationToken,
) -> Result<ClamAvUpdateResult, AppError> {
    let root = application_root()?;
    update_clamav_database_with_root(&root, cancellation)
}

#[cfg(windows)]
fn update_clamav_database_with_root(
    root: &Path,
    cancellation: &CancellationToken,
) -> Result<ClamAvUpdateResult, AppError> {
    let updater = locate_freshclam(root)?;
    let database = root.join(r"databases\clamAv\current");
    ensure_directory_has_no_symlink(&database)?;
    std::fs::create_dir_all(&database)
        .map_err(|error| AppError::new(format!("创建 ClamAV 病毒库目录失败：{error}")))?;
    ensure_directory_has_no_symlink(&database)?;
    let config = database.join("FreshClam.conf");
    if config
        .symlink_metadata()
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(AppError::new("FreshClam.conf 不能是符号链接。"));
    }
    let configuration = format!(
        "DatabaseDirectory \"{}\"\r\nDatabaseMirror database.clamav.net\r\n",
        database.display()
    );
    std::fs::write(&config, configuration.as_bytes())
        .map_err(|error| AppError::new(format!("写入 FreshClam.conf 失败：{error}")))?;
    let result = ProcessRunner.run(
        &command(
            &updater,
            vec![OsString::from(format!(
                "--config-file={}",
                config.display()
            ))],
            Duration::from_secs(2 * 60 * 60),
        ),
        cancellation,
    )?;
    let output = join_output(&result.stdout, &result.stderr);
    let lower = output.to_ascii_lowercase();
    let up_to_date = lower.contains("database is up-to-date")
        || lower.contains("database is up to date")
        || lower.contains("is up-to-date");
    let rate_limited = lower.contains("rate limited")
        || lower.contains("blocked by the cdn")
        || lower.contains("cool-down until")
        || lower.contains("cooldown until");
    let status = if result.cancelled {
        ClamAvStatus::Cancelled
    } else if rate_limited {
        ClamAvStatus::Partial
    } else if result.succeeded() || (result.exit_code == Some(1) && up_to_date) {
        ClamAvStatus::Success
    } else {
        ClamAvStatus::Failure
    };
    let message = if result.cancelled {
        "ClamAV 病毒库更新已取消。"
    } else if rate_limited {
        "ClamAV CDN 正在限流；现有病毒库保持不变，请稍后重试。"
    } else if status == ClamAvStatus::Success && up_to_date {
        "ClamAV 病毒库已是最新版本。"
    } else if status == ClamAvStatus::Success {
        "ClamAV 病毒库更新完成。"
    } else if result.timed_out {
        "ClamAV 病毒库更新超过等待时限。"
    } else {
        "ClamAV 病毒库更新失败；请检查工具输出和网络连接。"
    };
    Ok(ClamAvUpdateResult {
        status,
        database_path: database.display().to_string(),
        updater_path: updater.display().to_string(),
        exit_code: result.exit_code,
        rate_limited,
        output: output.chars().take(2000).collect(),
        elapsed_milliseconds: result.elapsed.as_millis(),
        message: message.to_owned(),
    })
}

#[cfg(windows)]
fn application_root() -> Result<PathBuf, AppError> {
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取 AntiDefender 主程序路径失败：{error}")))?;
    let parent = executable
        .parent()
        .ok_or_else(|| AppError::new("无法确定 AntiDefender 主程序目录。"))?;
    Ok(
        if parent
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("runtimes"))
        {
            parent
                .parent()
                .ok_or_else(|| AppError::new("运行时目录缺少应用根目录。"))?
                .to_path_buf()
        } else {
            parent.to_path_buf()
        },
    )
}

#[cfg(windows)]
fn locate_scanner(root: &Path) -> Result<PathBuf, AppError> {
    let bundled = bundled_clamav_directory(root);
    let directories = env_directories();
    let installed = ["clamscan.exe", "clamdscan.exe"].iter().find_map(|name| {
        directories.iter().find_map(|directory| {
            let candidate = directory.join(name);
            candidate.is_file().then_some(candidate)
        })
    });
    if let Some(directory) = bundled {
        let candidate = directory.join("clamscan.exe");
        if candidate.is_file() {
            let bundled_version = probe_clamav_version(&candidate);
            if let Some(candidate) = installed {
                let installed_version = probe_clamav_version(&candidate);
                if bundled_version.as_deref().is_some_and(|version| {
                    installed_version.as_deref().map_or(true, |installed| {
                        compare_versions(version, installed).is_gt()
                    })
                }) {
                    return Ok(directory.join("clamscan.exe"));
                }
                return Ok(candidate);
            }
            return Ok(candidate);
        }
    }
    installed.ok_or_else(|| AppError::new("未找到 ClamAV 扫描器 clamscan.exe 或 clamdscan.exe。"))
}

#[cfg(windows)]
fn locate_freshclam(root: &Path) -> Result<PathBuf, AppError> {
    if let Some(directory) = bundled_clamav_directory(root) {
        let candidate = directory.join("freshclam.exe");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    for directory in env_directories() {
        let candidate = directory.join("freshclam.exe");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(AppError::new(
        "未找到 ClamAV 更新器 freshclam.exe。请安装 ClamAV 或将其加入 PATH。",
    ))
}

#[cfg(windows)]
fn env_directories() -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut directories = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    for variable in [
        "ProgramFiles",
        "ProgramW6432",
        "ProgramFiles(x86)",
        "ProgramData",
    ] {
        if let Some(root) = std::env::var_os(variable).map(PathBuf::from) {
            for name in ["ClamAV", "ClamWin", "ClamWin\\bin"] {
                directories.push(root.join(name));
            }
        }
    }
    directories.retain(|path| seen.insert(path.clone()));
    directories
}

#[cfg(windows)]
fn bundled_clamav_directory(root: &Path) -> Option<PathBuf> {
    let directory = root.join(r"runtimes\clamAv");
    let direct = directory.join("clamscan.exe");
    if direct.is_file() {
        return Some(directory);
    }
    let version = std::fs::read_to_string(directory.join("ActiveVersion.txt")).ok()?;
    let version = version.trim();
    if !valid_version(version) {
        return None;
    }
    let version_directory = directory.join("versions").join(version);
    version_directory
        .join("clamscan.exe")
        .is_file()
        .then_some(version_directory)
}

#[cfg(windows)]
fn probe_clamav_version(executable: &Path) -> Option<String> {
    let result = ProcessRunner
        .run(
            &command(
                executable,
                vec![OsString::from("--version")],
                Duration::from_secs(5),
            ),
            &CancellationToken::default(),
        )
        .ok()?;
    if !result.succeeded() {
        return None;
    }
    let output = join_output(&result.stdout, &result.stderr);
    let lower = output.to_ascii_lowercase();
    let start = lower.find("clamav")?.saturating_add("clamav".len());
    let tail = output.get(start..)?.trim_start();
    let version = tail
        .split(|character: char| !character.is_ascii_digit() && character != '.')
        .next()?;
    valid_version(version).then(|| version.to_owned())
}

fn valid_version(value: &str) -> bool {
    let parts = value.split('.').collect::<Vec<_>>();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left = left.split('.').map(|part| part.parse::<u64>().unwrap_or(0));
    let right = right
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    left.cmp(right)
}

#[cfg(windows)]
fn system_users_path() -> Result<PathBuf, AppError> {
    let drive = std::env::var_os("SystemDrive")
        .ok_or_else(|| AppError::new("无法读取 SystemDrive 环境变量。"))?;
    let drive = drive.to_string_lossy();
    let root = if drive.ends_with('\\') {
        drive.into_owned()
    } else {
        format!("{drive}\\")
    };
    Ok(PathBuf::from(root).join("Users"))
}

#[cfg(windows)]
fn clamav_database_ready(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    [
        "main.cvd",
        "main.cld",
        "daily.cvd",
        "daily.cld",
        "bytecode.cvd",
        "bytecode.cld",
    ]
    .iter()
    .any(|name| {
        std::fs::metadata(path.join(name))
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false)
    })
}

#[cfg(windows)]
fn ensure_directory_has_no_symlink(path: &Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(directory) = current {
        if directory
            .symlink_metadata()
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(AppError::new(format!(
                "ClamAV 数据目录路径不能经过符号链接：{}",
                directory.display()
            )));
        }
        current = directory.parent();
    }
    Ok(())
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

fn scan_arguments(database: &Path, target: &Path) -> Vec<OsString> {
    vec![
        OsString::from("-r"),
        OsString::from(format!("--database={}", database.display())),
        target.as_os_str().to_owned(),
    ]
}

fn join_output(stdout: &str, stderr: &str) -> String {
    match (stdout.trim(), stderr.trim()) {
        ("", _) => stderr.trim().to_owned(),
        (_, "") => stdout.trim().to_owned(),
        (stdout, stderr) => format!("{stdout}\n{stderr}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{compare_versions, join_output, scan_arguments, valid_version};
    use std::cmp::Ordering;
    use std::ffi::OsString;
    use std::path::Path;

    #[test]
    fn accepts_only_three_part_numeric_clamav_versions() {
        assert!(valid_version("1.2.3"));
        assert!(!valid_version("1.2"));
        assert!(!valid_version("1.2.3-rc1"));
    }

    #[test]
    fn compares_versions_numerically_and_joins_streams() {
        assert_eq!(compare_versions("1.10.0", "1.9.9"), Ordering::Greater);
        assert_eq!(join_output("scan", "errors"), "scan\nerrors");
    }

    #[test]
    fn scan_arguments_preserve_database_and_target_paths_as_single_arguments() {
        assert_eq!(
            scan_arguments(
                Path::new(r"C:\ProgramData\Anti Defender\db"),
                Path::new(r"C:\Users\Sample User"),
            ),
            [
                OsString::from("-r"),
                OsString::from(r"--database=C:\ProgramData\Anti Defender\db"),
                OsString::from(r"C:\Users\Sample User"),
            ]
        );
    }
}
