use app_core::cancellation::CancellationToken;
use app_core::component_store_cleanup::{
    ComponentStoreCleanupProvider, ComponentStoreCommandResult,
};
use app_core::error::AppError;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

const ANALYZE_ARGUMENTS: [&str; 3] = ["/Online", "/Cleanup-Image", "/AnalyzeComponentStore"];
const CLEANUP_ARGUMENTS: [&str; 3] = ["/Online", "/Cleanup-Image", "/StartComponentCleanup"];
const KUDU_CLEANUP_ARGUMENTS: [&str; 4] = [
    "/Online",
    "/Cleanup-Image",
    "/StartComponentCleanup",
    "/NoRestart",
];
const LEGACY_DISM_TIMEOUT: Duration = Duration::from_secs(4 * 60 * 60);
const KUDU_DISM_TIMEOUT: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsComponentStoreCleanup;

impl ComponentStoreCleanupProvider for WindowsComponentStoreCleanup {
    fn analyze(&self) -> Result<ComponentStoreCommandResult, AppError> {
        self.analyze_cancellable(&CancellationToken::default())
    }

    fn start_cleanup(&self) -> Result<ComponentStoreCommandResult, AppError> {
        self.start_cleanup_cancellable(&CancellationToken::default())
    }
}

impl WindowsComponentStoreCleanup {
    pub fn analyze_cancellable(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<ComponentStoreCommandResult, AppError> {
        run_dism(ANALYZE_ARGUMENTS, cancellation, LEGACY_DISM_TIMEOUT)
    }

    pub fn start_cleanup_cancellable(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<ComponentStoreCommandResult, AppError> {
        run_dism(CLEANUP_ARGUMENTS, cancellation, LEGACY_DISM_TIMEOUT)
    }

    pub fn analyze_kudu_cancellable(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<ComponentStoreCommandResult, AppError> {
        run_dism(ANALYZE_ARGUMENTS, cancellation, KUDU_DISM_TIMEOUT)
    }

    pub fn start_kudu_cleanup_cancellable(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<ComponentStoreCommandResult, AppError> {
        run_dism(KUDU_CLEANUP_ARGUMENTS, cancellation, KUDU_DISM_TIMEOUT)
    }
}

#[cfg(windows)]
fn run_dism<const N: usize>(
    arguments: [&str; N],
    cancellation: &CancellationToken,
    timeout: Duration,
) -> Result<ComponentStoreCommandResult, AppError> {
    if !is_elevated() {
        return Err(AppError::new("DISM 组件存储操作需要管理员权限。"));
    }
    let executable = system_dism_path()?;
    let command = crate::CommandSpec {
        executable,
        arguments: arguments.into_iter().map(OsString::from).collect(),
        working_directory: None,
        timeout,
        expected_sha256: None,
    };
    let result = crate::ProcessRunner.run(&command, cancellation)?;
    Ok(ComponentStoreCommandResult {
        exit_code: result.exit_code,
        stdout: result.stdout,
        stderr: result.stderr,
        elapsed_milliseconds: result.elapsed.as_millis(),
        timed_out: result.timed_out,
        cancelled: result.cancelled,
    })
}

#[cfg(not(windows))]
fn run_dism<const N: usize>(
    _arguments: [&str; N],
    _cancellation: &CancellationToken,
    _timeout: Duration,
) -> Result<ComponentStoreCommandResult, AppError> {
    Err(AppError::new("DISM 组件存储清理目前仅支持 Windows。"))
}

#[cfg(windows)]
fn system_dism_path() -> Result<PathBuf, AppError> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 32_768];
    let length = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(AppError::new("无法通过 Windows API 获取系统目录。"));
    }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length])).join("Dism.exe");
    if !path.is_file() {
        return Err(AppError::new(format!(
            "系统目录中没有找到 DISM：{}",
            path.display()
        )));
    }
    Ok(path)
}

#[cfg(windows)]
fn is_elevated() -> bool {
    use windows::Win32::UI::Shell::IsUserAnAdmin;
    unsafe { IsUserAnAdmin().as_bool() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn uses_only_the_legacy_dism_analysis_and_cleanup_arguments() {
        assert_eq!(
            super::ANALYZE_ARGUMENTS,
            ["/Online", "/Cleanup-Image", "/AnalyzeComponentStore"]
        );
        assert_eq!(
            super::CLEANUP_ARGUMENTS,
            ["/Online", "/Cleanup-Image", "/StartComponentCleanup"]
        );
        assert_eq!(
            super::KUDU_CLEANUP_ARGUMENTS,
            [
                "/Online",
                "/Cleanup-Image",
                "/StartComponentCleanup",
                "/NoRestart"
            ]
        );
        assert!(!super::CLEANUP_ARGUMENTS.contains(&"/ResetBase"));
        assert!(!super::KUDU_CLEANUP_ARGUMENTS.contains(&"/ResetBase"));
        assert_eq!(super::LEGACY_DISM_TIMEOUT.as_secs(), 4 * 60 * 60);
        assert_eq!(super::KUDU_DISM_TIMEOUT.as_secs(), 60 * 60);
    }
}
