use serde::{Deserialize, Serialize};

pub const ANDROID_APP_RELEASE_PAGE: &str =
    "https://ahuamiao.com/sites/other/android-ad-removal-intro.html";
pub const ANDROID_CLEANAD_PACKAGE_ID: &str = "com.ahuamiao.adcleaner";
pub const ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION: &str = "0.3.1";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AndroidAppUpdateStatus {
    UpdateAvailable,
    UpToDate,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AndroidAppUpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub status: AndroidAppUpdateStatus,
    /// The fixed public release page is returned only when an update is available.
    pub release_url: Option<String>,
}

/// Compare strict three-part numeric versions and expose only the fixed public release page.
/// Remote URLs are deliberately not accepted here, so response data cannot redirect users.
pub fn evaluate_android_app_update(
    current_version: &str,
    latest_version: &str,
) -> Result<AndroidAppUpdateCheckResult, String> {
    let current = parse_version(current_version)
        .ok_or_else(|| "当前 Android 清理工具版本格式无效。".to_owned())?;
    let latest = parse_version(latest_version)
        .ok_or_else(|| "远程 Android 清理工具版本格式无效。".to_owned())?;
    let normalized_current = format_version(current);
    let normalized_latest = format_version(latest);
    let update_available = latest > current;

    Ok(AndroidAppUpdateCheckResult {
        current_version: normalized_current,
        latest_version: normalized_latest,
        status: if update_available {
            AndroidAppUpdateStatus::UpdateAvailable
        } else {
            AndroidAppUpdateStatus::UpToDate
        },
        release_url: update_available.then(|| ANDROID_APP_RELEASE_PAGE.to_owned()),
    })
}

fn parse_version(value: &str) -> Option<(u32, u32, u32)> {
    let value = value.trim().strip_prefix('v').unwrap_or(value.trim());
    let mut parts = value.split('.');
    let major = parse_version_part(parts.next()?)?;
    let minor = parse_version_part(parts.next()?)?;
    let patch = parse_version_part(parts.next()?)?;
    parts.next().is_none().then_some((major, minor, patch))
}

fn parse_version_part(value: &str) -> Option<u32> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn format_version(version: (u32, u32, u32)) -> String {
    format!("{}.{}.{}", version.0, version.1, version.2)
}
