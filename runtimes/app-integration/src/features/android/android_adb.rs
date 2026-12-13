use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{CommandSpec, ProcessRunner};

const ADB_VERSION_TIMEOUT: Duration = Duration::from_secs(8);
const ADB_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const ADB_INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const MAX_ANDROID_APK_BYTES: u64 = 256 * 1024 * 1024;
const ADB_STDOUT_LIMIT: usize = 4 * 1024 * 1024;
const ADB_STDERR_LIMIT: usize = 128 * 1024;
const MINIMUM_ADB_VERSION: (u32, u32, u32) = (1, 0, 41);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AndroidAdbSource {
    UserConfigured,
    Environment,
    AdbutilsEnvironment,
    AndroidSdk,
    SystemPath,
    ManagedCopy,
}

impl AndroidAdbSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::UserConfigured => "用户指定路径",
            Self::Environment => "ADB 环境变量",
            Self::AdbutilsEnvironment => "ADBUTILS_ADB_PATH 环境变量",
            Self::AndroidSdk => "Android SDK",
            Self::SystemPath => "系统 PATH",
            Self::ManagedCopy => "AntiDefender 管理副本",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidAdbCandidate {
    pub path: PathBuf,
    pub source: AndroidAdbSource,
    pub version: Option<String>,
    pub usable: bool,
    pub issue: Option<String>,
}

/// Raw ADB output is available to the caller but deliberately omitted from Debug output.
#[derive(Clone, Eq, PartialEq)]
pub struct AndroidAdbCommandOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub elapsed: Duration,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl fmt::Debug for AndroidAdbCommandOutput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidAdbCommandOutput")
            .field("exit_code", &self.exit_code)
            .field("stdout", &"<redacted>")
            .field("stderr", &"<redacted>")
            .field("stdout_truncated", &self.stdout_truncated)
            .field("stderr_truncated", &self.stderr_truncated)
            .field("elapsed", &self.elapsed)
            .field("timed_out", &self.timed_out)
            .field("cancelled", &self.cancelled)
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct AndroidAdbProvider {
    app_root: PathBuf,
    user_configured_path: Option<PathBuf>,
    exact_user_configured_path: bool,
    runner: ProcessRunner,
}

impl AndroidAdbProvider {
    pub fn new(app_root: PathBuf, user_configured_path: Option<PathBuf>) -> Self {
        Self {
            app_root,
            user_configured_path,
            exact_user_configured_path: false,
            runner: ProcessRunner,
        }
    }

    /// Creates a provider that fails closed instead of falling back from the selected ADB path.
    pub fn new_with_explicit_path(app_root: PathBuf, path: PathBuf) -> Self {
        Self {
            app_root,
            user_configured_path: Some(path),
            exact_user_configured_path: true,
            runner: ProcessRunner,
        }
    }

    pub fn set_user_configured_path(&mut self, path: Option<PathBuf>) {
        self.user_configured_path = path;
    }

    /// Lists candidates in priority order and validates each one by running `adb version`.
    pub fn resolve_candidates(&self) -> Vec<AndroidAdbCandidate> {
        self.resolve_candidates_with_cancellation(&CancellationToken::default())
            .unwrap_or_default()
    }

    /// Resolves candidates in priority order and stops when the caller cancels the scan.
    pub fn resolve_candidates_with_cancellation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidAdbCandidate>, AppError> {
        let mut candidates = Vec::new();
        let mut seen = HashSet::new();
        let managed_path = self.managed_adb_path();
        for (path, source) in self.candidate_paths() {
            if cancellation.is_cancelled() {
                return Err(AppError::new("ADB 候选扫描已取消。"));
            }
            let path = normalize_candidate(path);
            let key = candidate_path_key(&path);
            if !seen.insert(key) {
                continue;
            }
            let is_managed_path = source == AndroidAdbSource::ManagedCopy
                || paths_refer_to_same_file(&path, &managed_path);
            let managed_copy_validation = if is_managed_path {
                validate_managed_candidate(&self.app_root, &path)
            } else {
                Ok(())
            };
            let (version, issue) = match managed_copy_validation.and_then(|()| {
                Self::validate_adb_path_with_timeout(
                    &self.runner,
                    &path,
                    ADB_VERSION_TIMEOUT,
                    cancellation,
                )
            }) {
                Ok(version) => (Some(version), None),
                Err(error) => (None, Some(error.to_string())),
            };
            candidates.push(AndroidAdbCandidate {
                path,
                source,
                usable: issue.is_none(),
                version,
                issue,
            });
        }
        if cancellation.is_cancelled() {
            return Err(AppError::new("ADB 候选扫描已取消。"));
        }
        Ok(candidates)
    }

    /// Returns all attached ADB devices. No device is selected implicitly.
    pub fn list_devices(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidDeviceInfo>, AppError> {
        let adb = if self.exact_user_configured_path {
            self.resolve_explicit_adb_path_until(
                Instant::now() + ADB_VERSION_TIMEOUT,
                cancellation,
            )?
        } else {
            self.resolve_adb_path()?
        };
        self.list_devices_at_path(&adb, cancellation)
    }

    /// Revalidates and uses only the explicitly supplied ADB executable.
    pub fn list_devices_with_path(
        &self,
        path: &Path,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidDeviceInfo>, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 设备枚举已取消。"));
        }
        let adb = normalize_candidate(path.to_owned());
        if !adb.is_absolute() || !adb.is_file() {
            return Err(AppError::new("所选 ADB 候选已不可用，请重新扫描。"));
        }
        if paths_refer_to_same_file(&adb, &self.managed_adb_path()) {
            validate_managed_candidate(&self.app_root, &adb)?;
        }
        Self::validate_adb_path_with_timeout(
            &self.runner,
            &adb,
            ADB_VERSION_TIMEOUT,
            cancellation,
        )?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 设备枚举已取消。"));
        }
        self.list_devices_at_path(&adb, cancellation)
    }

    fn list_devices_at_path(
        &self,
        adb: &Path,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidDeviceInfo>, AppError> {
        let output = run_adb(
            &self.runner,
            adb,
            [OsString::from("devices"), OsString::from("-l")],
            cancellation,
            Duration::from_secs(15),
        )?;
        if output.cancelled {
            return Err(AppError::new("Android 设备枚举已取消。"));
        }
        if output.timed_out || output.exit_code != Some(0) {
            return Err(
                AppError::new("ADB 无法读取设备列表；请检查 ADB 服务和连接状态。")
                    .at_stage("枚举 Android 设备"),
            );
        }
        Ok(parse_device_list(&output.stdout))
    }

    /// Checks whether one explicitly selected device remains in ADB's ready state.
    /// This bounded, read-only probe is used while a device operation is paused.
    pub fn is_device_ready(
        &self,
        serial: &str,
        cancellation: &CancellationToken,
    ) -> Result<bool, AppError> {
        validate_serial(serial)?;
        if cancellation.is_cancelled() {
            return Ok(false);
        }
        let adb = self.resolve_adb_path()?;
        let output = run_adb(
            &self.runner,
            &adb,
            [
                OsString::from("-s"),
                OsString::from(serial),
                OsString::from("get-state"),
            ],
            cancellation,
            Duration::from_secs(3),
        )?;
        Ok(!output.cancelled
            && !output.timed_out
            && output.exit_code == Some(0)
            && output.stdout.trim() == "device")
    }

    /// Runs a fixed, caller-constructed ADB shell argument list for one explicit device.
    /// Callers must build commands from typed actions; recipe data cannot supply shell fragments.
    pub fn run_shell(
        &self,
        serial: &str,
        arguments: &[OsString],
        cancellation: &CancellationToken,
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        validate_serial(serial)?;
        validate_shell_arguments(arguments)?;
        let adb = self.resolve_adb_path()?;
        let mut command_arguments = vec![
            OsString::from("-s"),
            OsString::from(serial),
            OsString::from("shell"),
        ];
        command_arguments.extend(arguments.iter().cloned());
        run_adb(
            &self.runner,
            &adb,
            command_arguments,
            cancellation,
            ADB_COMMAND_TIMEOUT,
        )
    }

    /// Installs one already-verified APK on the explicitly selected device while preserving app
    /// data. The Android package manager remains responsible for package and signer compatibility.
    pub(crate) fn install_apk(
        &self,
        serial: &str,
        apk_path: &Path,
        cancellation: &CancellationToken,
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        validate_serial(serial)?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 应用更新已取消。"));
        }
        if !apk_path.is_absolute()
            || !apk_path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("apk"))
        {
            return Err(AppError::new("Android 更新包路径无效。"));
        }
        let metadata = std::fs::symlink_metadata(apk_path)
            .map_err(|error| AppError::new(format!("读取 Android 更新包失败：{error}")))?;
        if !metadata.file_type().is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_ANDROID_APK_BYTES
        {
            return Err(AppError::new("Android 更新包类型或大小无效。"));
        }
        let apk_path = apk_path
            .canonicalize()
            .map_err(|error| AppError::new(format!("解析 Android 更新包路径失败：{error}")))?;
        let adb = self.resolve_adb_path()?;
        run_adb(
            &self.runner,
            &adb,
            [
                OsString::from("-s"),
                OsString::from(serial),
                OsString::from("install"),
                OsString::from("-r"),
                apk_path.into_os_string(),
            ],
            cancellation,
            ADB_INSTALL_TIMEOUT,
        )
    }

    pub(crate) fn run_shell_with_timeout(
        &self,
        serial: &str,
        arguments: &[OsString],
        cancellation: &CancellationToken,
        timeout: Duration,
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        self.run_shell_with_timeout_on_dispatch(serial, arguments, cancellation, timeout, || {})
    }

    pub(crate) fn run_shell_with_timeout_on_dispatch<F>(
        &self,
        serial: &str,
        arguments: &[OsString],
        cancellation: &CancellationToken,
        timeout: Duration,
        on_dispatch: F,
    ) -> Result<AndroidAdbCommandOutput, AppError>
    where
        F: FnOnce(),
    {
        validate_serial(serial)?;
        validate_shell_arguments(arguments)?;
        if timeout.is_zero() || timeout > ADB_COMMAND_TIMEOUT {
            return Err(AppError::new("ADB 单条命令时限超出安全范围。"));
        }
        let deadline = Instant::now() + timeout;
        let adb = self.resolve_adb_path_until(deadline, cancellation)?;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(AppError::new("ADB 路径检查超时；未执行命令。"));
        }
        let mut command_arguments = vec![
            OsString::from("-s"),
            OsString::from(serial),
            OsString::from("shell"),
        ];
        command_arguments.extend(arguments.iter().cloned());
        run_adb_with_dispatch(
            &self.runner,
            &adb,
            command_arguments,
            cancellation,
            remaining,
            on_dispatch,
        )
    }

    pub fn managed_adb_path(&self) -> PathBuf {
        self.app_root
            .join("runtimes")
            .join("android")
            .join("platform-tools")
            .join("37.0.1")
            .join(adb_executable_name())
    }

    fn resolve_adb_path(&self) -> Result<PathBuf, AppError> {
        if self.exact_user_configured_path {
            return self.resolve_explicit_adb_path_until(
                Instant::now() + ADB_VERSION_TIMEOUT,
                &CancellationToken::default(),
            );
        }
        self.resolve_candidates()
            .into_iter()
            .find(|candidate| candidate.usable)
            .map(|candidate| candidate.path)
            .ok_or_else(|| {
                AppError::new(
                    "没有找到可用的 ADB 1.0.41 或更新版本。请设置路径或安装 Platform-Tools.",
                )
                .at_stage("查找 ADB")
            })
    }

    fn resolve_adb_path_until(
        &self,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf, AppError> {
        if self.exact_user_configured_path {
            return self.resolve_explicit_adb_path_until(deadline, cancellation);
        }
        let mut seen = HashSet::new();
        let managed_path = self.managed_adb_path();
        for (path, source) in self.candidate_paths() {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 导航已取消；未执行后续命令。"));
            }
            if deadline.saturating_duration_since(Instant::now()).is_zero() {
                return Err(AppError::new("Android 导航检查 ADB 路径超时；已停止。"));
            }
            let path = normalize_candidate(path);
            let key = candidate_path_key(&path);
            if !seen.insert(key) {
                continue;
            }
            let is_managed_path = source == AndroidAdbSource::ManagedCopy
                || paths_refer_to_same_file(&path, &managed_path);
            let validation = if is_managed_path {
                validate_managed_candidate(&self.app_root, &path)
            } else {
                Ok(())
            };
            if validation.is_err() || !path.is_absolute() || !path.is_file() {
                continue;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(AppError::new("Android 导航检查 ADB 路径超时；已停止。"));
            }
            if Self::validate_adb_path_with_timeout(
                &self.runner,
                &path,
                remaining.min(ADB_VERSION_TIMEOUT),
                cancellation,
            )
            .is_ok()
            {
                return Ok(path);
            }
        }
        if cancellation.is_cancelled() {
            Err(AppError::new("Android 导航已取消；未执行后续命令。"))
        } else if deadline.saturating_duration_since(Instant::now()).is_zero() {
            Err(AppError::new("Android 导航检查 ADB 路径超时；已停止。"))
        } else {
            Err(AppError::new(
                "没有找到可用的 ADB 1.0.41 或更新版本。请设置路径或安装 Platform-Tools.",
            )
            .at_stage("查找 ADB"))
        }
    }

    fn resolve_explicit_adb_path_until(
        &self,
        deadline: Instant,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 导航已取消；未执行后续命令。"));
        }
        let path = self
            .user_configured_path
            .as_deref()
            .map(|path| normalize_candidate(path.to_owned()))
            .ok_or_else(|| AppError::new("未指定 ADB 路径；未执行 Android 命令。"))?;
        if !path.is_absolute() || !path.is_file() {
            return Err(AppError::new("所选 ADB 候选已不可用，请重新扫描。"));
        }
        if paths_refer_to_same_file(&path, &self.managed_adb_path()) {
            validate_managed_candidate(&self.app_root, &path)?;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(AppError::new(
                "检查所选 ADB 路径超时；未执行 Android 命令。",
            ));
        }
        Self::validate_adb_path_with_timeout(
            &self.runner,
            &path,
            remaining.min(ADB_VERSION_TIMEOUT),
            cancellation,
        )?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 导航已取消；未执行后续命令。"));
        }
        Ok(path)
    }

    fn candidate_paths(&self) -> Vec<(PathBuf, AndroidAdbSource)> {
        let mut paths = Vec::new();
        if let Some(path) = &self.user_configured_path {
            paths.push((path.clone(), AndroidAdbSource::UserConfigured));
        }
        if let Some(path) = std::env::var_os("ADB").filter(|value| !value.is_empty()) {
            paths.push((PathBuf::from(path), AndroidAdbSource::Environment));
        }
        if let Some(path) = std::env::var_os("ADBUTILS_ADB_PATH").filter(|value| !value.is_empty())
        {
            paths.push((PathBuf::from(path), AndroidAdbSource::AdbutilsEnvironment));
        }
        for variable in ["ANDROID_SDK_ROOT", "ANDROID_HOME"] {
            if let Some(root) = std::env::var_os(variable).filter(|value| !value.is_empty()) {
                paths.push((
                    PathBuf::from(root)
                        .join("platform-tools")
                        .join(adb_executable_name()),
                    AndroidAdbSource::AndroidSdk,
                ));
            }
        }
        #[cfg(windows)]
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            paths.push((
                PathBuf::from(local_app_data)
                    .join("Android")
                    .join("Sdk")
                    .join("platform-tools")
                    .join(adb_executable_name()),
                AndroidAdbSource::AndroidSdk,
            ));
        }
        #[cfg(target_os = "macos")]
        if let Some(home) = std::env::var_os("HOME") {
            paths.push((
                PathBuf::from(home)
                    .join("Library")
                    .join("Android")
                    .join("sdk")
                    .join("platform-tools")
                    .join(adb_executable_name()),
                AndroidAdbSource::AndroidSdk,
            ));
        }
        #[cfg(target_os = "linux")]
        if let Some(home) = std::env::var_os("HOME") {
            paths.push((
                PathBuf::from(home)
                    .join("Android")
                    .join("Sdk")
                    .join("platform-tools")
                    .join(adb_executable_name()),
                AndroidAdbSource::AndroidSdk,
            ));
        }
        if let Some(path) = std::env::var_os("PATH") {
            paths.extend(std::env::split_paths(&path).map(|directory| {
                (
                    directory.join(adb_executable_name()),
                    AndroidAdbSource::SystemPath,
                )
            }));
        }
        #[cfg(windows)]
        paths.push((self.managed_adb_path(), AndroidAdbSource::ManagedCopy));
        paths
    }

    fn validate_adb_path(runner: &ProcessRunner, path: &Path) -> Result<String, AppError> {
        Self::validate_adb_path_with_timeout(
            runner,
            path,
            ADB_VERSION_TIMEOUT,
            &CancellationToken::default(),
        )
    }

    fn validate_adb_path_with_timeout(
        runner: &ProcessRunner,
        path: &Path,
        timeout: Duration,
        cancellation: &CancellationToken,
    ) -> Result<String, AppError> {
        if !path.is_absolute() {
            return Err(AppError::new("ADB 候选路径必须是绝对路径。"));
        }
        if !path.is_file() {
            return Err(AppError::new("路径中没有 ADB 可执行文件。"));
        }
        let output = run_adb(
            runner,
            path,
            [OsString::from("version")],
            cancellation,
            timeout.min(ADB_VERSION_TIMEOUT),
        )?;
        if output.cancelled || output.timed_out || output.exit_code != Some(0) {
            return Err(AppError::new("ADB 版本探测失败。"));
        }
        let version = parse_adb_version(&output.stdout)
            .ok_or_else(|| AppError::new("无法识别 ADB 版本。"))?;
        if !is_supported_adb_version(&version) {
            return Err(AppError::new("ADB 版本过旧，需要 1.0.41 或更新版本。"));
        }
        Ok(version)
    }
}

fn adb_executable_name() -> &'static str {
    if cfg!(windows) {
        "adb.exe"
    } else {
        "adb"
    }
}

#[cfg(windows)]
fn validate_managed_candidate(app_root: &Path, path: &Path) -> Result<(), AppError> {
    crate::android_platform_tools::validate_managed_platform_tools_candidate(app_root, path)
}

#[cfg(not(windows))]
fn validate_managed_candidate(_app_root: &Path, _path: &Path) -> Result<(), AppError> {
    Err(AppError::new(
        "当前平台不支持 AntiDefender Windows ADB 管理副本。",
    ))
}

fn paths_refer_to_same_file(left: &Path, right: &Path) -> bool {
    let left = std::fs::canonicalize(left).unwrap_or_else(|_| left.to_owned());
    let right = std::fs::canonicalize(right).unwrap_or_else(|_| right.to_owned());
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

fn normalize_candidate(path: PathBuf) -> PathBuf {
    if path.is_dir() {
        path.join(adb_executable_name())
    } else {
        path
    }
}

fn candidate_path_key(path: &Path) -> String {
    let path = path.to_string_lossy();
    #[cfg(windows)]
    {
        path.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.into_owned()
    }
}

fn validate_serial(serial: &str) -> Result<(), AppError> {
    if serial.is_empty()
        || serial.len() > 256
        || !serial
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
    {
        return Err(AppError::new("ADB 设备标识无效；请重新选择已连接设备。"));
    }
    Ok(())
}

fn validate_shell_arguments(arguments: &[OsString]) -> Result<(), AppError> {
    if arguments.is_empty() || arguments.len() > 64 {
        return Err(AppError::new("ADB 操作参数数量无效。"));
    }
    let mut total_bytes = 0usize;
    for argument in arguments {
        let value = argument.to_string_lossy();
        if value.is_empty()
            || value.chars().any(|character| {
                matches!(
                    character,
                    '\0' | '\r' | '\n' | ';' | '|' | '&' | '<' | '>' | '\'' | '"' | '`' | '$'
                )
            })
        {
            return Err(AppError::new("ADB 操作参数包含空值或控制字符。"));
        }
        total_bytes = total_bytes.saturating_add(value.len());
        if total_bytes > 64 * 1024 {
            return Err(AppError::new("ADB 操作参数超过允许长度。"));
        }
    }
    Ok(())
}

fn parse_device_list(output: &str) -> Vec<AndroidDeviceInfo> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let serial = fields.next()?;
            let status = fields.next()?;
            if serial == "List" || serial == "*" {
                return None;
            }
            let mut device = AndroidDeviceInfo {
                serial: serial.to_owned(),
                connection_state: AndroidConnectionState::from_adb(status),
                ..AndroidDeviceInfo::default()
            };
            for field in fields {
                if let Some(model) = field.strip_prefix("model:") {
                    device.model = model.replace('_', " ");
                }
            }
            Some(device)
        })
        .collect()
}

fn parse_adb_version(output: &str) -> Option<String> {
    let value = output.split("Android Debug Bridge version ").nth(1)?;
    let version: String = value
        .chars()
        .take_while(|character| character.is_ascii_digit() || *character == '.')
        .collect();
    if version.is_empty() || version.starts_with('.') || version.ends_with('.') {
        None
    } else {
        Some(version)
    }
}

fn is_supported_adb_version(version: &str) -> bool {
    let Some((major, minor, patch)) = parse_version_tuple(version) else {
        return false;
    };
    (major, minor, patch) >= MINIMUM_ADB_VERSION
}

fn parse_version_tuple(version: &str) -> Option<(u32, u32, u32)> {
    let mut parts = version.split('.').map(str::parse::<u32>);
    Some((
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    ))
}

fn run_adb(
    runner: &ProcessRunner,
    executable: &Path,
    arguments: impl IntoIterator<Item = OsString>,
    cancellation: &CancellationToken,
    timeout: Duration,
) -> Result<AndroidAdbCommandOutput, AppError> {
    run_adb_with_dispatch(runner, executable, arguments, cancellation, timeout, || {})
}

fn run_adb_with_dispatch<F>(
    runner: &ProcessRunner,
    executable: &Path,
    arguments: impl IntoIterator<Item = OsString>,
    cancellation: &CancellationToken,
    timeout: Duration,
    on_dispatch: F,
) -> Result<AndroidAdbCommandOutput, AppError>
where
    F: FnOnce(),
{
    if !executable.is_absolute() {
        return Err(AppError::new("ADB 必须通过绝对路径启动。"));
    }
    let process = runner.run_with_output_limits_redacted_on_spawn(
        &CommandSpec {
            executable: executable.to_owned(),
            arguments: arguments.into_iter().collect(),
            working_directory: executable.parent().map(Path::to_owned),
            timeout,
            expected_sha256: None,
        },
        cancellation,
        ADB_STDOUT_LIMIT,
        ADB_STDERR_LIMIT,
        on_dispatch,
    )?;
    Ok(AndroidAdbCommandOutput {
        exit_code: process.exit_code,
        stdout: process.stdout,
        stderr: process.stderr,
        stdout_truncated: process.stdout_truncated,
        stderr_truncated: process.stderr_truncated,
        elapsed: process.elapsed,
        timed_out: process.timed_out,
        cancelled: process.cancelled,
    })
}

pub fn validate_adb_path(path: &Path) -> Result<String, AppError> {
    AndroidAdbProvider::validate_adb_path(&ProcessRunner, path)
}

pub fn validate_adb_path_with_cancellation(
    path: &Path,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    AndroidAdbProvider::validate_adb_path_with_timeout(
        &ProcessRunner,
        path,
        ADB_VERSION_TIMEOUT,
        cancellation,
    )
}
