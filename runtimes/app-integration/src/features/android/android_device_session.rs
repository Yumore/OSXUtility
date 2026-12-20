use crate::android_adb::{AndroidAdbCommandOutput, AndroidAdbProvider};
use crate::android_ui_hierarchy::{
    AndroidScreenSize, AndroidUiHierarchy, AndroidUiHierarchyReader,
};
use app_core::android_app_update::{
    evaluate_android_app_update, AndroidAppUpdateStatus, ANDROID_CLEANAD_PACKAGE_ID,
};
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::pause_token::PauseToken;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, TryLockError, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const UNLOCK_POLL_INTERVAL: Duration = Duration::from_secs(1);
const MAX_UNLOCK_WAIT: Duration = Duration::from_secs(10 * 60);
static DEVICE_SESSION_LOCKS: OnceLock<Mutex<HashMap<String, Weak<Mutex<()>>>>> = OnceLock::new();
static HIERARCHY_FILE_SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[derive(Clone)]
pub struct AndroidDeviceSession {
    adb: AndroidAdbProvider,
    serial: String,
    cancellation: CancellationToken,
    pause: PauseToken,
    device_lock: Arc<Mutex<()>>,
    hierarchy_reader: AndroidUiHierarchyReader,
}

impl AndroidDeviceSession {
    pub fn new(
        adb: AndroidAdbProvider,
        serial: impl Into<String>,
        cancellation: CancellationToken,
    ) -> Result<Self, AppError> {
        Self::new_with_pause(adb, serial, cancellation, PauseToken::default())
    }

    pub fn new_with_pause(
        adb: AndroidAdbProvider,
        serial: impl Into<String>,
        cancellation: CancellationToken,
        pause: PauseToken,
    ) -> Result<Self, AppError> {
        let serial = serial.into();
        if serial.is_empty()
            || serial.len() > 256
            || !serial
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
        {
            return Err(AppError::new("Android 设备标识无效；请重新选择设备。"));
        }
        Ok(Self {
            adb,
            device_lock: device_lock(&serial)?,
            serial,
            cancellation,
            pause,
            hierarchy_reader: AndroidUiHierarchyReader,
        })
    }

    pub fn read_hierarchy(&self) -> Result<AndroidUiHierarchy, AppError> {
        self.with_exclusive(Self::read_hierarchy_locked)
    }

    /// Reads only basic model properties from this explicitly selected serial.
    pub fn read_device_info(&self) -> Result<AndroidDeviceInfo, AppError> {
        self.with_exclusive(|session| {
            if !session
                .adb
                .is_device_ready(&session.serial, &session.cancellation)?
            {
                return Err(AppError::new(
                    "指定的 Android 设备未处于已连接状态；未读取设备信息。",
                ));
            }
            let brand = read_device_property_locked(session, "ro.product.brand")?;
            let model = read_device_property_locked(session, "ro.product.model")?;
            let android_release = read_device_property_locked(session, "ro.build.version.release")?;
            let build = read_device_property_locked(session, "ro.build.display.id")?;
            Ok(AndroidDeviceInfo {
                serial: session.serial.clone(),
                brand,
                model,
                android_release,
                build,
                connection_state: AndroidConnectionState::Device,
                ..AndroidDeviceInfo::default()
            })
        })
    }

    /// Reads the installed official CleanAD version on this explicitly selected device.
    pub(crate) fn read_cleanad_version(&self) -> Result<String, AppError> {
        self.with_exclusive(Self::read_cleanad_version_locked)
    }

    /// Rechecks the installed package, performs an in-place ADB update, and verifies the version
    /// reported by Android after installation. APK signer checks are enforced by Package Manager.
    pub(crate) fn install_cleanad_update(
        &self,
        apk_path: &Path,
        confirmed_version: &str,
        expected_version: &str,
    ) -> Result<String, AppError> {
        self.with_exclusive(|session| {
            let current_version = session.read_cleanad_version_locked()?;
            if current_version != confirmed_version {
                return Err(AppError::new(
                    "下载期间设备版本已变化，未安装，请重新检查并确认。",
                ));
            }
            let update = evaluate_android_app_update(&current_version, expected_version)
                .map_err(AppError::new)?;
            if update.status != AndroidAppUpdateStatus::UpdateAvailable {
                return Err(AppError::new(
                    "设备上的 Android CleanAD 已是目标版本或更新版本；未安装更新包。",
                ));
            }
            if !session
                .adb
                .is_device_ready(&session.serial, &session.cancellation)?
            {
                return Err(AppError::new("所选 Android 设备已断开；未执行应用更新。"));
            }
            let output =
                session
                    .adb
                    .install_apk(&session.serial, apk_path, &session.cancellation)?;
            if output.cancelled {
                return Err(AppError::new(
                    "Android CleanAD 更新已取消；请重新检查设备版本。",
                ));
            }
            if output.timed_out {
                return Err(AppError::new(
                    "Android CleanAD 更新等待超时；请重新检查设备版本后再决定是否重试。",
                ));
            }
            if output.exit_code != Some(0)
                || !output.stdout.lines().any(|line| line.trim() == "Success")
            {
                let detail = output
                    .stderr
                    .lines()
                    .chain(output.stdout.lines())
                    .map(str::trim)
                    .find(|line| !line.is_empty())
                    .unwrap_or("ADB 未确认安装成功。");
                return Err(AppError::new(format!("Android CleanAD 更新失败：{detail}")));
            }
            let installed_version = session.read_cleanad_version_locked()?;
            if installed_version != update.latest_version {
                return Err(AppError::new(format!(
                    "Android CleanAD 安装后版本为 {installed_version}，与目标版本 {} 不符。",
                    update.latest_version
                )));
            }
            Ok(installed_version)
        })
    }

    pub fn wait_unlocked(&self, timeout: Duration) -> Result<(), AppError> {
        if timeout.is_zero() {
            return Err(AppError::new("等待手机解锁的时长必须大于 0。"));
        }
        let timeout = timeout.min(MAX_UNLOCK_WAIT);
        self.with_exclusive(|session| session.wait_unlocked_locked(timeout))
    }

    pub(crate) fn with_exclusive<T>(
        &self,
        operation: impl FnOnce(&Self) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let _guard = self.lock_device()?;
        self.ensure_not_cancelled()?;
        operation(self)
    }

    pub(crate) fn with_exclusive_until<T>(
        &self,
        deadline: Instant,
        operation: impl FnOnce(&Self) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let _guard = self.lock_device_until(deadline)?;
        self.ensure_not_cancelled()?;
        operation(self)
    }

    fn lock_device(&self) -> Result<std::sync::MutexGuard<'_, ()>, AppError> {
        loop {
            if self.cancellation.is_cancelled() {
                return Err(AppError::new("Android 设备任务已取消。"));
            }
            match self.device_lock.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(TryLockError::Poisoned(_)) => {
                    return Err(AppError::new("Android 设备会话锁状态异常."));
                }
                Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(50)),
            }
        }
    }

    fn lock_device_until(
        &self,
        deadline: Instant,
    ) -> Result<std::sync::MutexGuard<'_, ()>, AppError> {
        loop {
            self.ensure_not_cancelled()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(AppError::new("Android 导航等待设备会话锁超时；已停止。"));
            }
            match self.device_lock.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(TryLockError::Poisoned(_)) => {
                    return Err(AppError::new("Android 设备会话锁状态异常."));
                }
                Err(TryLockError::WouldBlock) => {
                    thread::sleep(Duration::from_millis(50).min(remaining));
                }
            }
        }
    }

    pub(crate) fn read_hierarchy_locked(&self) -> Result<AndroidUiHierarchy, AppError> {
        self.ensure_not_cancelled()?;
        let screen = self.read_screen_size_locked()?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = HIERARCHY_FILE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let remote_path = format!("/sdcard/antidefender-ui-{nonce}-{sequence}.xml");
        let result = (|| {
            let dump =
                self.run_shell_locked(&["uiautomator", "dump", "--compressed", &remote_path])?;
            ensure_process_succeeded(&dump, "读取 Android 页面结构")?;
            let hierarchy = self.run_shell_locked(&["cat", &remote_path])?;
            ensure_process_succeeded(&hierarchy, "读取 Android 页面结构")?;
            if hierarchy.stdout_truncated {
                return Err(AppError::new(
                    "Android 页面结构输出被截断；未执行后续操作。",
                ));
            }
            self.hierarchy_reader
                .parse(&hierarchy.stdout, screen)
                .map_err(|message| AppError::new(message).at_stage("解析 Android 页面结构"))
        })();
        let cleanup_token = CancellationToken::default();
        let _ = self.adb.run_shell(
            &self.serial,
            &[
                OsString::from("rm"),
                OsString::from("-f"),
                OsString::from(&remote_path),
            ],
            &cleanup_token,
        );
        result
    }

    fn read_cleanad_version_locked(&self) -> Result<String, AppError> {
        if !self.adb.is_device_ready(&self.serial, &self.cancellation)? {
            return Err(AppError::new("所选 Android 设备已断开或未授权。"));
        }
        let package_path = self.run_shell_locked(&["pm", "path", ANDROID_CLEANAD_PACKAGE_ID])?;
        ensure_process_succeeded(&package_path, "检查 Android CleanAD 是否已安装")?;
        if !package_path.stdout.lines().any(|line| {
            line.trim()
                .strip_prefix("package:")
                .is_some_and(|path| !path.trim().is_empty())
        }) {
            return Err(AppError::new(
                "所选 Android 设备未安装官方 Android CleanAD；为避免新装应用，已停止更新。",
            ));
        }
        let details = self.run_shell_locked(&["dumpsys", "package", ANDROID_CLEANAD_PACKAGE_ID])?;
        ensure_process_succeeded(&details, "读取 Android CleanAD 当前版本")?;
        let version = details
            .stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("versionName="))
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .ok_or_else(|| AppError::new("Android 系统没有返回 CleanAD 的版本号。"))?;
        let update = evaluate_android_app_update(version, version).map_err(AppError::new)?;
        Ok(update.current_version)
    }

    /// Reads enough UI state for a compensating rollback after cancellation. This path is only
    /// used while the caller holds the device lock and deliberately ignores the task token.
    pub(crate) fn read_hierarchy_locked_for_recovery(
        &self,
        deadline: Instant,
    ) -> Result<AndroidUiHierarchy, AppError> {
        let screen = self
            .run_shell_locked_for_recovery_until(&["wm", "size"], deadline)
            .and_then(|output| {
                ensure_process_succeeded(&output, "回滚前读取 Android 屏幕尺寸")?;
                parse_screen_size(&output.stdout)
                    .ok_or_else(|| AppError::new("回滚时无法确认 Android 屏幕尺寸。"))
            })?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = HIERARCHY_FILE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let remote_path = format!("/sdcard/antidefender-recovery-ui-{nonce}-{sequence}.xml");
        let result = (|| {
            let dump = self.run_shell_locked_for_recovery_until(
                &["uiautomator", "dump", "--compressed", &remote_path],
                deadline,
            )?;
            ensure_process_succeeded(&dump, "回滚前读取 Android 页面结构")?;
            let hierarchy =
                self.run_shell_locked_for_recovery_until(&["cat", &remote_path], deadline)?;
            ensure_process_succeeded(&hierarchy, "回滚前读取 Android 页面结构")?;
            if hierarchy.stdout_truncated {
                return Err(AppError::new(
                    "回滚时 Android 页面结构被截断；未执行补偿点击。",
                ));
            }
            self.hierarchy_reader
                .parse(&hierarchy.stdout, screen)
                .map_err(|message| AppError::new(message).at_stage("解析回滚用 Android 页面结构"))
        })();
        let cleanup_timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(1));
        if !cleanup_timeout.is_zero() {
            let cleanup_token = CancellationToken::default();
            let _ = self.adb.run_shell_with_timeout(
                &self.serial,
                &[
                    OsString::from("rm"),
                    OsString::from("-f"),
                    OsString::from(&remote_path),
                ],
                &cleanup_token,
                cleanup_timeout,
            );
        }
        result
    }

    pub(crate) fn read_hierarchy_locked_until(
        &self,
        deadline: Instant,
    ) -> Result<AndroidUiHierarchy, AppError> {
        self.ensure_not_cancelled()?;
        let screen = self.read_screen_size_locked_until(deadline)?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = HIERARCHY_FILE_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let remote_path = format!("/sdcard/antidefender-ui-{nonce}-{sequence}.xml");
        let result = (|| {
            let dump = self.run_shell_locked_until(
                &["uiautomator", "dump", "--compressed", &remote_path],
                deadline,
            )?;
            ensure_process_succeeded(&dump, "读取 Android 页面结构")?;
            let hierarchy = self.run_shell_locked_until(&["cat", &remote_path], deadline)?;
            ensure_process_succeeded(&hierarchy, "读取 Android 页面结构")?;
            if hierarchy.stdout_truncated {
                return Err(AppError::new(
                    "Android 页面结构输出被截断；未执行后续操作。",
                ));
            }
            self.hierarchy_reader
                .parse(&hierarchy.stdout, screen)
                .map_err(|message| AppError::new(message).at_stage("解析 Android 页面结构"))
        })();
        let cleanup_timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(1));
        if !cleanup_timeout.is_zero() {
            let cleanup_token = CancellationToken::default();
            let _ = self.adb.run_shell_with_timeout(
                &self.serial,
                &[
                    OsString::from("rm"),
                    OsString::from("-f"),
                    OsString::from(&remote_path),
                ],
                &cleanup_token,
                cleanup_timeout,
            );
        }
        result
    }

    pub(crate) fn read_screen_size_locked(&self) -> Result<AndroidScreenSize, AppError> {
        self.ensure_not_cancelled()?;
        let output = self.run_shell_locked(&["wm", "size"])?;
        ensure_process_succeeded(&output, "读取 Android 屏幕尺寸")?;
        parse_screen_size(&output.stdout)
            .ok_or_else(|| AppError::new("无法安全识别 Android 屏幕尺寸。"))
    }

    fn read_screen_size_locked_until(
        &self,
        deadline: Instant,
    ) -> Result<AndroidScreenSize, AppError> {
        let output = self.run_shell_locked_until(&["wm", "size"], deadline)?;
        ensure_process_succeeded(&output, "读取 Android 屏幕尺寸")?;
        parse_screen_size(&output.stdout)
            .ok_or_else(|| AppError::new("无法安全识别 Android 屏幕尺寸。"))
    }

    pub(crate) fn wait_until_unlocked_locked(&self) -> Result<(), AppError> {
        self.wait_unlocked_locked(MAX_UNLOCK_WAIT)
    }

    pub(crate) fn run_shell_locked(
        &self,
        arguments: &[&str],
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        self.ensure_not_cancelled()?;
        let pause_complete =
            self.pause
                .wait_if_paused_with_cancel_and_check(&self.cancellation, || {
                    self.adb
                        .is_device_ready(&self.serial, &self.cancellation)
                        .unwrap_or(false)
                });
        if !pause_complete {
            self.pause.finish();
            self.ensure_not_cancelled()?;
            return Err(AppError::new(
                "Android 设备在暂停期间已断开或状态未知；暂停等待已结束，未执行后续命令。",
            )
            .at_stage("暂停等待"));
        }
        self.ensure_not_cancelled()?;
        let arguments = arguments
            .iter()
            .map(|argument| OsString::from(argument))
            .collect::<Vec<_>>();
        self.adb
            .run_shell(&self.serial, &arguments, &self.cancellation)
    }

    pub(crate) fn run_shell_locked_until(
        &self,
        arguments: &[&str],
        deadline: Instant,
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        self.run_shell_locked_until_on_dispatch(arguments, deadline, || {})
    }

    pub(crate) fn run_shell_locked_until_on_dispatch<F>(
        &self,
        arguments: &[&str],
        deadline: Instant,
        on_dispatch: F,
    ) -> Result<AndroidAdbCommandOutput, AppError>
    where
        F: FnOnce(),
    {
        self.ensure_not_cancelled()?;
        if self.pause.is_paused() {
            return Err(AppError::new("Android 导航任务已暂停；未执行后续命令。"));
        }
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(ADB_TIMEOUT_SECONDS));
        if timeout.is_zero() {
            return Err(AppError::new("Android 导航操作超时；已停止后续命令。"));
        }
        let arguments = arguments
            .iter()
            .map(|argument| OsString::from(argument))
            .collect::<Vec<_>>();
        self.adb.run_shell_with_timeout_on_dispatch(
            &self.serial,
            &arguments,
            &self.cancellation,
            timeout,
            on_dispatch,
        )
    }

    /// Runs a bounded compensation command while the caller holds the device session lock.
    /// This deliberately ignores task cancellation and pause state so a cancelled write can
    /// still be rolled back and verified before the device lock is released.
    pub(crate) fn run_shell_locked_for_recovery(
        &self,
        arguments: &[&str],
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        let arguments = arguments
            .iter()
            .map(|argument| OsString::from(argument))
            .collect::<Vec<_>>();
        self.adb
            .run_shell(&self.serial, &arguments, &CancellationToken::default())
    }

    pub(crate) fn run_shell_locked_for_recovery_until(
        &self,
        arguments: &[&str],
        deadline: Instant,
    ) -> Result<AndroidAdbCommandOutput, AppError> {
        let timeout = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(ADB_TIMEOUT_SECONDS));
        if timeout.is_zero() {
            return Err(AppError::new("Android 补偿回滚达到时限；停止后续命令。"));
        }
        let arguments = arguments
            .iter()
            .map(|argument| OsString::from(argument))
            .collect::<Vec<_>>();
        self.adb.run_shell_with_timeout(
            &self.serial,
            &arguments,
            &CancellationToken::default(),
            timeout,
        )
    }

    pub(crate) fn serial(&self) -> &str {
        &self.serial
    }

    fn wait_unlocked_locked(&self, timeout: Duration) -> Result<(), AppError> {
        let started = Instant::now();
        loop {
            self.ensure_not_cancelled()?;
            let is_unlocked = self.is_awake_and_unlocked_locked()?;
            if started.elapsed() >= timeout {
                return Err(AppError::new("等待手机解锁超时；未执行后续操作。"));
            }
            if is_unlocked {
                return Ok(());
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            thread::sleep(UNLOCK_POLL_INTERVAL.min(remaining));
        }
    }

    fn is_awake_and_unlocked_locked(&self) -> Result<bool, AppError> {
        let power = self.run_shell_locked(&["dumpsys", "power"])?;
        ensure_process_succeeded(&power, "检查手机屏幕状态")?;
        let policy = self.run_shell_locked(&["dumpsys", "window", "policy"])?;
        ensure_process_succeeded(&policy, "检查手机锁屏状态")?;
        let awake = power.stdout.contains("mWakefulness=Awake")
            || power.stdout.contains("Wakefulness: Awake");
        let unlocked = policy.stdout.contains("mShowingLockscreen=false")
            || policy.stdout.contains("mKeyguardShowing=false");
        Ok(awake && unlocked)
    }

    fn ensure_not_cancelled(&self) -> Result<(), AppError> {
        if self.cancellation.is_cancelled() {
            Err(AppError::new("Android 设备任务已取消。"))
        } else {
            Ok(())
        }
    }
}

fn read_device_property_locked(
    session: &AndroidDeviceSession,
    name: &str,
) -> Result<String, AppError> {
    let output = session.run_shell_locked(&["getprop", name])?;
    ensure_process_succeeded(&output, "读取 Android 设备型号信息")?;
    if output.stdout_truncated {
        return Err(AppError::new("Android 设备型号信息输出超限；未继续探路。"));
    }
    Ok(output.stdout.trim().to_owned())
}

const ADB_TIMEOUT_SECONDS: u64 = 5;

impl fmt::Debug for AndroidDeviceSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidDeviceSession")
            .field("serial", &"<redacted>")
            .finish()
    }
}

fn device_lock(serial: &str) -> Result<Arc<Mutex<()>>, AppError> {
    let locks = DEVICE_SESSION_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = locks
        .lock()
        .map_err(|_| AppError::new("Android 设备锁注册表状态异常。"))?;
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(serial).and_then(Weak::upgrade) {
        return Ok(lock);
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(serial.to_owned(), Arc::downgrade(&lock));
    Ok(lock)
}

fn ensure_process_succeeded(output: &AndroidAdbCommandOutput, stage: &str) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 设备任务已取消。").at_stage(stage));
    }
    if output.timed_out {
        return Err(AppError::new("Android 设备响应超时。未执行后续操作。").at_stage(stage));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 系统命令失败。未执行后续操作。").at_stage(stage));
    }
    Ok(())
}

fn parse_screen_size(output: &str) -> Option<AndroidScreenSize> {
    let mut physical = None;
    let mut override_size = None;
    for line in output.lines() {
        let Some((label, value)) = line.split_once(':') else {
            continue;
        };
        let size = value.trim();
        let Some((width, height)) = size.split_once('x') else {
            continue;
        };
        let Ok(width) = width.parse::<u32>() else {
            continue;
        };
        let Ok(height) = height.parse::<u32>() else {
            continue;
        };
        if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
            continue;
        }
        let parsed = AndroidScreenSize { width, height };
        if label.to_ascii_lowercase().contains("override") {
            override_size = Some(parsed);
        } else if label.to_ascii_lowercase().contains("physical") {
            physical = Some(parsed);
        }
    }
    override_size.or(physical)
}
