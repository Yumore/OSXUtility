#[cfg(windows)]
use app_core::android_app_update::evaluate_android_app_update;
use app_core::android_app_update::AndroidAppUpdateCheckResult;
#[cfg(windows)]
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
#[cfg(windows)]
use serde_json::Value;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
const VERSION_MANIFEST_URL: &str =
    "https://ahuamiao.com/sites/other/android-ad-cleaner-latest.json";
#[cfg(windows)]
const GITHUB_LATEST_URL: &str =
    "https://api.github.com/repos/rddmwmddr/android-ad-cleaner/releases/latest";
#[cfg(windows)]
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
#[cfg(windows)]
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidAppVersionChecker;

impl AndroidAppVersionChecker {
    /// Performs an explicit, read-only version query. It sends only fixed HTTP headers and does
    /// not download or install an update or include device, PC, or installation identifiers.
    pub fn check_latest(
        &self,
        current_version: &str,
    ) -> Result<AndroidAppUpdateCheckResult, AppError> {
        #[cfg(windows)]
        {
            let cancellation = CancellationToken::default();
            let latest_version = read_version(VERSION_MANIFEST_URL, &cancellation)
                .or_else(|_| read_version(GITHUB_LATEST_URL, &cancellation))
                .map_err(|_| AppError::new("无法读取 Android 清理工具的最新版本信息。"))?;
            evaluate_android_app_update(current_version, &latest_version).map_err(AppError::new)
        }
        #[cfg(not(windows))]
        {
            let _ = current_version;
            Err(AppError::new(
                "Android 清理工具版本检查目前仅支持 Windows。",
            ))
        }
    }
}

#[cfg(windows)]
fn read_version(uri: &str, cancellation: &CancellationToken) -> Result<String, AppError> {
    if uri != VERSION_MANIFEST_URL && uri != GITHUB_LATEST_URL {
        return Err(AppError::new("版本检查地址不在固定来源清单中。"));
    }
    let response = super::windows_http::get_bytes(
        uri,
        "AndroidAdCleaner",
        &[("Accept", "application/json")],
        MAX_RESPONSE_BYTES,
        REQUEST_TIMEOUT,
        cancellation,
    )?;
    if !(200..300).contains(&response.status) {
        return Err(AppError::new("版本检查请求失败。"));
    }
    let body: Value = serde_json::from_slice(&response.body)
        .map_err(|_| AppError::new("版本检查返回了无效 JSON。"))?;
    let version = body
        .get("version")
        .and_then(Value::as_str)
        .or_else(|| body.get("tag_name").and_then(Value::as_str))
        .ok_or_else(|| AppError::new("版本检查响应中没有受支持的版本字段。"))?;
    if version.len() > 64 {
        return Err(AppError::new("版本检查返回的版本字段超出限制。"));
    }
    Ok(version.to_owned())
}
