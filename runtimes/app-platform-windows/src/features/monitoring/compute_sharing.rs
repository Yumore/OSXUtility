use crate::hosts_update::{download_https_payload, download_https_to_writer};
use crate::sha256_file;
use crate::windows_platform::WindowsPlatform;
use app_core::cancellation::CancellationToken;
use app_core::compute_sharing::{
    ComputeSharingInstallPlan, ComputeSharingOutcome, ComputeSharingPreflight,
    ComputeSharingProvider, ComputeSharingRequest, HTCONDOR_WINDOWS_PACKAGE_NAME,
};
use app_core::error::AppError;
use app_core::platform::PlatformInfo;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_CHECKSUM_BYTES: usize = 2 * 1024 * 1024;
const MAX_INSTALLER_BYTES: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsComputeSharing;

impl ComputeSharingProvider for WindowsComputeSharing {
    fn preflight(&self) -> Result<ComputeSharingPreflight, AppError> {
        let platform = WindowsPlatform
            .snapshot()
            .map_err(|error| AppError::new(error.to_string()))?;
        let architecture = native_architecture();
        Ok(ComputeSharingPreflight {
            is_windows: platform.supported,
            is_supported_architecture: architecture == "x64",
            architecture,
            is_administrator: platform.elevated,
        })
    }

    fn install(
        &self,
        request: &ComputeSharingRequest,
        cancellation: &CancellationToken,
    ) -> Result<ComputeSharingOutcome, AppError> {
        self.install_with_log_path_override(request, cancellation, None)
    }
}

impl WindowsComputeSharing {
    pub fn install_with_log_path_override(
        &self,
        request: &ComputeSharingRequest,
        cancellation: &CancellationToken,
        log_path_override: Option<&Path>,
    ) -> Result<ComputeSharingOutcome, AppError> {
        if !cfg!(windows) {
            return Err(AppError::new("HTCondor Windows 安装流程仅支持 Windows。"));
        }
        request.validate()?;
        let preflight = self.preflight()?;
        if !preflight.is_supported_architecture {
            return Err(AppError::new(format!(
                "HTCondor 官方 Windows MSI 仅支持 x64；当前原生架构为 {}。",
                preflight.architecture
            )));
        }
        if !preflight.is_administrator {
            return Err(AppError::new("安装 HTCondor 需要管理员权限。"));
        }
        let computer_name = std::env::var("COMPUTERNAME").unwrap_or_default();
        let plan = request.install_plan(&preflight.architecture, &computer_name)?;
        check_cancelled(cancellation)?;

        let log_directory = program_data_path()?.join("AntiDefender").join("Logs");
        fs::create_dir_all(&log_directory)
            .map_err(|error| AppError::new(format!("创建 HTCondor 日志目录失败：{error}")))?;
        let stamp = timestamp();
        let log_path = if let Some(path) = log_path_override {
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent).map_err(|error| {
                    AppError::new(format!("创建 HTCondor 日志目录失败：{error}"))
                })?;
            }
            path.to_path_buf()
        } else {
            log_directory.join(format!("HTCondorInstall-{stamp}.log"))
        };
        let msi_log_path = log_directory.join(format!("HTCondor-MSI-{stamp}.log"));
        append_log(
            &log_path,
            &format!(
                "开始安装；角色={}；原生架构={}；通道={}",
                request.role.as_str(),
                plan.architecture,
                plan.channel
            ),
        )?;

        let download_root = create_download_root()?;
        let install_result = install_from_official_channel(
            &plan,
            cancellation,
            &download_root,
            &log_path,
            &msi_log_path,
        );
        let cleanup_result = fs::remove_dir_all(&download_root);
        match install_result {
            Ok((installer_sha256, exit_code, central_manager, installer_log_warning)) => {
                let mut warnings = Vec::new();
                if let Some(warning) = installer_log_warning {
                    warnings.push(warning);
                }
                if let Err(error) = cleanup_result {
                    warnings.push(format!("下载临时文件清理失败：{error}"));
                }
                let restart_message = match exit_code {
                    3010 => " 安装程序要求重新启动设备。",
                    1641 => " 安装程序已启动设备重新启动。",
                    _ => "",
                };
                let mut message = format!(
                    "HTCondor 安装成功，角色：{}。{}",
                    request.role.as_str(),
                    restart_message
                );
                if !warnings.is_empty() {
                    message.push_str(&format!(" 辅助操作提示：{}。", warnings.join("；")));
                }
                if let Err(error) = append_log(&log_path, &message) {
                    message.push_str(&format!(" 操作日志写入失败：{error}"));
                }
                Ok(ComputeSharingOutcome {
                    role: plan.role,
                    central_manager,
                    installer_sha256,
                    installer_version_channel: plan.channel.clone(),
                    exit_code,
                    log_path: log_path.display().to_string(),
                    msi_log_path: msi_log_path.display().to_string(),
                    message,
                })
            }
            Err(error) => {
                if let Err(cleanup_error) = cleanup_result {
                    let _ = append_log(
                        &log_path,
                        &format!("安装失败：{error}；下载临时文件清理失败：{cleanup_error}"),
                    );
                } else {
                    let _ = append_log(&log_path, &format!("安装失败：{error}"));
                }
                Err(error)
            }
        }
    }
}

fn install_from_official_channel(
    plan: &ComputeSharingInstallPlan,
    cancellation: &CancellationToken,
    download_root: &Path,
    log_path: &Path,
    msi_log_path: &Path,
) -> Result<(String, i32, String, Option<String>), AppError> {
    let checksums = download_https_payload(
        &plan.checksum_url,
        cancellation,
        MAX_CHECKSUM_BYTES,
        "HTCondor SHA-256 清单",
    )?;
    let expected_hash = parse_official_checksum(&checksums)?;
    check_cancelled(cancellation)?;
    let installer_path = download_root.join(HTCONDOR_WINDOWS_PACKAGE_NAME);
    let mut installer_options = OpenOptions::new();
    installer_options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        installer_options.share_mode(0);
    }
    let mut installer_file = installer_options
        .open(&installer_path)
        .map_err(|error| AppError::new(format!("创建 HTCondor MSI 临时文件失败：{error}")))?;
    download_https_to_writer(
        &plan.installer_url,
        cancellation,
        MAX_INSTALLER_BYTES,
        "HTCondor Windows 安装包",
        &mut installer_file,
    )?;
    installer_file
        .flush()
        .and_then(|_| installer_file.sync_all())
        .map_err(|error| AppError::new(format!("保存 HTCondor MSI 临时文件失败：{error}")))?;
    drop(installer_file);
    check_cancelled(cancellation)?;

    let mut verified_options = OpenOptions::new();
    verified_options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        verified_options.share_mode(1);
    }
    let _installer_lock = verified_options
        .open(&installer_path)
        .map_err(|error| AppError::new(format!("锁定 HTCondor MSI 临时文件失败：{error}")))?;
    let actual_hash = sha256_file(&installer_path)?;
    if !actual_hash.eq_ignore_ascii_case(&expected_hash) {
        return Err(AppError::new("HTCondor 安装包 SHA-256 校验失败。"));
    }
    append_log(
        log_path,
        &format!("官方安装包 SHA-256 校验通过：{actual_hash}"),
    )?;

    let msiexec_path = system_root_path()?.join("System32").join("msiexec.exe");
    let output = crate::run_hidden_output(
        Command::new(&msiexec_path)
            .arg("/i")
            .arg(&installer_path)
            .arg("/qn")
            .arg("/norestart")
            .arg("/l*v")
            .arg(msi_log_path)
            .args(&plan.msi_properties),
        &msiexec_path,
    )
    .map_err(|error| AppError::new(format!("启动 HTCondor MSI 安装程序失败：{error}")))?;
    let status = output.status;
    let exit_code = status
        .code()
        .ok_or_else(|| AppError::new("HTCondor MSI 安装程序未返回退出码。"))?;
    let installer_log_warning = append_log(
        log_path,
        &format!(
            "MSI 安装程序退出：code={exit_code}；详细日志={}",
            msi_log_path.display()
        ),
    )
    .err()
    .map(|error| format!("安装结果日志写入失败：{error}"));
    if !matches!(exit_code, 0 | 3010 | 1641) {
        return Err(AppError::new(format!(
            "HTCondor MSI 安装失败，退出代码 {exit_code}；详细日志：{}",
            msi_log_path.display()
        )));
    }
    Ok((
        actual_hash,
        exit_code,
        plan.central_manager.clone(),
        installer_log_warning,
    ))
}

fn parse_official_checksum(bytes: &[u8]) -> Result<String, AppError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AppError::new("HTCondor SHA-256 清单不是有效 UTF-8。"))?;
    let mut matches = text.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let digest = fields.next()?;
        let filename = fields.next()?.trim_start_matches('*');
        let basename = filename.rsplit(['/', '\\']).next()?;
        if digest.len() == 64
            && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            && basename.eq_ignore_ascii_case(HTCONDOR_WINDOWS_PACKAGE_NAME)
        {
            Some(digest.to_ascii_uppercase())
        } else {
            None
        }
    });
    let expected = matches
        .next()
        .ok_or_else(|| AppError::new("官方 SHA-256 清单中没有匹配的 Windows MSI 条目。"))?;
    if matches.next().is_some() {
        return Err(AppError::new(
            "官方 SHA-256 清单中有重复的 Windows MSI 条目。",
        ));
    }
    Ok(expected)
}

fn create_download_root() -> Result<PathBuf, AppError> {
    let mut root = std::env::temp_dir();
    root.push(format!("AntiDefender-HTCondor-{}", timestamp()));
    fs::create_dir(&root)
        .map_err(|error| AppError::new(format!("创建 HTCondor 临时目录失败：{error}")))?;
    Ok(root)
}

fn append_log(path: &Path, message: &str) -> Result<(), AppError> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| AppError::new(format!("打开 HTCondor 日志失败：{error}")))?;
    writeln!(file, "[{}] {message}", timestamp())
        .map_err(|error| AppError::new(format!("写入 HTCondor 日志失败：{error}")))
}

fn timestamp() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{:x}-{:x}", nanos, std::process::id())
}

fn program_data_path() -> Result<PathBuf, AppError> {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("无法读取 ProgramData 路径。"))
}

fn system_root_path() -> Result<PathBuf, AppError> {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("无法读取 SystemRoot 路径。"))
}

#[cfg(windows)]
fn native_architecture() -> String {
    use windows::Win32::System::SystemInformation::{GetNativeSystemInfo, SYSTEM_INFO};
    let mut info = SYSTEM_INFO::default();
    unsafe { GetNativeSystemInfo(&mut info) };
    let architecture = unsafe { info.Anonymous.Anonymous.wProcessorArchitecture.0 };
    match architecture {
        9 => "x64".to_owned(),
        12 => "arm64".to_owned(),
        0 => "x86".to_owned(),
        other => format!("unknown-{other}"),
    }
}

#[cfg(not(windows))]
fn native_architecture() -> String {
    std::env::consts::ARCH.to_owned()
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("HTCondor 安装已取消。"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::parse_official_checksum;

    #[test]
    fn parses_only_a_unique_official_windows_msi_checksum() {
        let checksum = format!(
            "{}  ./condor-Windows-x64.msi\n{}  condor-linux-x86_64.tar.gz\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(
            parse_official_checksum(checksum.as_bytes()).unwrap(),
            "A".repeat(64)
        );
        assert!(parse_official_checksum(
            format!(
                "{}  one/condor-Windows-x64.msi\n{}  condor-Windows-x64.msi",
                "a".repeat(64),
                "b".repeat(64)
            )
            .as_bytes()
        )
        .is_err());
        assert!(parse_official_checksum(
            format!("{}  condor-Windows-x86.msi", "a".repeat(64)).as_bytes()
        )
        .is_err());
    }
}
