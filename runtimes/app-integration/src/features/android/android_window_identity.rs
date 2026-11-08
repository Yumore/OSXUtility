use app_core::android_window_identity::{
    parse_android_window_identity, AndroidWindowIdentitySnapshot,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

/// Reads separate WindowManager focus hints for diagnostics only.
#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidWindowIdentityProvider;

impl AndroidWindowIdentityProvider {
    /// Reads `dumpsys window` without persisting stdout. The result is not a page identity proof and
    /// must never authorize UI automation or device changes.
    pub fn observe(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidWindowIdentitySnapshot, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 窗口观察已取消。"));
        }
        session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 窗口观察已取消。"));
            }
            let output = session.run_shell_locked(&["dumpsys", "window"])?;
            if output.cancelled || cancellation.is_cancelled() {
                return Err(AppError::new("Android 窗口观察已取消。"));
            }
            if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
                return Ok(AndroidWindowIdentitySnapshot::unknown());
            }
            Ok(parse_android_window_identity(&output.stdout))
        })
    }
}
