use crate::android_apk_manifest::read_identity;
use crate::AndroidDeviceSession;
use app_core::android_app_update::{
    evaluate_android_app_update, AndroidAppUpdateCheckResult, AndroidAppUpdateStatus,
    ANDROID_CLEANAD_PACKAGE_ID,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Write;
use std::time::Duration;

const RELEASE_MANIFEST_URL: &str =
    "https://ahuamiao.com/sites/other/android-ad-cleaner-latest.json";
const MANIFEST_LIMIT: u64 = 256 * 1024;
const APK_LIMIT: u64 = 256 * 1024 * 1024;
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);
const APK_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const APK_SUFFIX: &str = "android-arm64.apk";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AndroidCleanAdUpdateSource {
    #[default]
    Gitee,
    GitHub,
}

impl AndroidCleanAdUpdateSource {
    pub fn id(self) -> &'static str {
        match self {
            Self::Gitee => "gitee",
            Self::GitHub => "github",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AndroidCleanAdUpdateReceipt {
    pub previous_version: String,
    pub installed_version: String,
    pub source: AndroidCleanAdUpdateSource,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidCleanAdUpdateService;

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidCleanAdPlan {
    serial: String,
    check: AndroidAppUpdateCheckResult,
    asset: AndroidAsset,
}

impl AndroidCleanAdPlan {
    pub fn check(&self) -> &AndroidAppUpdateCheckResult {
        &self.check
    }

    fn validate(
        &self,
        serial: &str,
        installed: &str,
        manifest: &ValidatedReleaseManifest,
    ) -> Result<(), AppError> {
        if self.serial != serial
            || self.check.current_version != installed
            || self.check.latest_version != manifest.version
            || self.asset != manifest.android_asset
            || self.check.status != AndroidAppUpdateStatus::UpdateAvailable
        {
            return Err(AppError::new(
                "设备、版本或发布文件已变化，请重新检查并确认更新。",
            ));
        }
        Ok(())
    }
}

impl AndroidCleanAdUpdateService {
    /// Checks the fixed official release manifest against the app version on the selected device.
    pub fn check_device(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidCleanAdPlan, AppError> {
        let installed_version = session.read_cleanad_version()?;
        let manifest = load_release_manifest(cancellation)?;
        let check = evaluate_android_app_update(&installed_version, &manifest.version)
            .map_err(AppError::new)?;
        Ok(AndroidCleanAdPlan {
            serial: session.serial().to_owned(),
            check,
            asset: manifest.android_asset,
        })
    }

    /// Downloads the version-pinned official APK, checks its size and SHA-256, then updates only
    /// an already-installed CleanAD package on the session's explicitly selected device.
    pub fn update_device(
        &self,
        session: &AndroidDeviceSession,
        plan: &AndroidCleanAdPlan,
        source: AndroidCleanAdUpdateSource,
        cancellation: &CancellationToken,
    ) -> Result<AndroidCleanAdUpdateReceipt, AppError> {
        let previous_version = session.read_cleanad_version()?;
        let manifest = load_release_manifest(cancellation)?;
        plan.validate(session.serial(), &previous_version, &manifest)?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android CleanAD 更新已取消。"));
        }

        let asset = manifest.android_asset;
        let url = asset.url(source);
        let mut apk = tempfile::Builder::new()
            .prefix("osxutility-cleanad-update-")
            .suffix(".apk")
            .tempfile()
            .map_err(|error| AppError::new(format!("创建 Android 更新暂存文件失败：{error}")))?;
        let actual_hash = create_runtime()?.block_on(download_apk(
            &url,
            &asset,
            cancellation,
            apk.as_file_mut(),
        ))?;
        if !actual_hash.eq_ignore_ascii_case(&asset.sha256) {
            return Err(AppError::new("Android CleanAD APK 的 SHA-256 校验失败。"));
        }
        apk.as_file_mut()
            .flush()
            .map_err(|error| AppError::new(format!("写入 Android 更新暂存文件失败：{error}")))?;
        apk.as_file()
            .sync_all()
            .map_err(|error| AppError::new(format!("同步 Android 更新暂存文件失败：{error}")))?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android CleanAD 更新已取消；尚未安装 APK。"));
        }
        let identity = read_identity(apk.path())?;
        if identity.package_name != ANDROID_CLEANAD_PACKAGE_ID {
            return Err(AppError::new(format!(
                "官方 Android CleanAD APK 的包名为 {}，与预期包名不符；未安装。",
                identity.package_name
            )));
        }
        let apk_version =
            evaluate_android_app_update(&identity.version_name, &identity.version_name)
                .map_err(AppError::new)?
                .current_version;
        if apk_version != manifest.version {
            return Err(AppError::new(format!(
                "官方 Android CleanAD APK 的版本为 {apk_version}，与清单版本 {} 不符；未安装。",
                manifest.version
            )));
        }

        let installed_version =
            session.install_cleanad_update(apk.path(), &previous_version, &manifest.version)?;
        Ok(AndroidCleanAdUpdateReceipt {
            previous_version,
            installed_version,
            source,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseManifest {
    schema: u32,
    version: String,
    artifacts: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct AndroidAsset {
    size: u64,
    sha256: String,
    gitee_url: String,
    github_url: String,
}

impl AndroidAsset {
    fn url(&self, source: AndroidCleanAdUpdateSource) -> String {
        match source {
            AndroidCleanAdUpdateSource::Gitee => self.gitee_url.clone(),
            AndroidCleanAdUpdateSource::GitHub => self.github_url.clone(),
        }
    }
}

#[derive(Debug)]
struct ValidatedReleaseManifest {
    version: String,
    android_asset: AndroidAsset,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AndroidAssetFields {
    file: String,
    size: u64,
    sha256: String,
    sources: serde_json::Map<String, serde_json::Value>,
}

fn load_release_manifest(
    cancellation: &CancellationToken,
) -> Result<ValidatedReleaseManifest, AppError> {
    let bytes = create_runtime()?.block_on(fetch_manifest(cancellation))?;
    let manifest: ReleaseManifest = serde_json::from_slice(&bytes)
        .map_err(|_| AppError::new("Android CleanAD 官方更新清单格式无效。"))?;
    if manifest.schema != 1 {
        return Err(AppError::new("Android CleanAD 更新清单版本不受支持。"));
    }
    let latest = evaluate_android_app_update("1.0.0", &manifest.version)
        .map_err(AppError::new)?
        .latest_version;
    let expected_file = format!("AndroidAdCleaner-{latest}-{APK_SUFFIX}");
    let artifact = manifest
        .artifacts
        .get("android-arm64")
        .cloned()
        .ok_or_else(|| AppError::new("官方更新清单没有 Android ARM64 APK。"))?;
    let artifact: AndroidAssetFields = serde_json::from_value(artifact)
        .map_err(|_| AppError::new("Android CleanAD APK 清单字段无效。"))?;
    if artifact.file != expected_file {
        return Err(AppError::new("Android CleanAD APK 文件名与版本号不匹配。"));
    }
    if artifact.size == 0 || artifact.size > APK_LIMIT {
        return Err(AppError::new("Android CleanAD APK 大小超出允许范围。"));
    }
    if artifact.sha256.len() != 64
        || !artifact
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(AppError::new("Android CleanAD APK SHA-256 字段无效。"));
    }
    let gitee_url = format!(
        "https://gitee.com/rddmw/android-ad-cleaner/releases/download/v{latest}/{expected_file}"
    );
    let github_url = format!(
        "https://github.com/rddmwmddr/android-ad-cleaner/releases/download/v{latest}/{expected_file}"
    );
    if artifact.sources.len() != 2
        || artifact
            .sources
            .get("gitee")
            .and_then(serde_json::Value::as_str)
            != Some(gitee_url.as_str())
        || artifact
            .sources
            .get("github")
            .and_then(serde_json::Value::as_str)
            != Some(github_url.as_str())
    {
        return Err(AppError::new(
            "Android CleanAD APK 来源地址不符合官方固定清单。",
        ));
    }
    Ok(ValidatedReleaseManifest {
        version: latest.clone(),
        android_asset: AndroidAsset {
            size: artifact.size,
            sha256: artifact.sha256,
            gitee_url,
            github_url,
        },
    })
}

async fn fetch_manifest(cancellation: &CancellationToken) -> Result<Vec<u8>, AppError> {
    let client = reqwest::Client::builder()
        .timeout(MANIFEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("OSXUtility Android CleanAD updater")
        .build()
        .map_err(|error| AppError::new(format!("创建 Android 更新请求失败：{error}")))?;
    let mut response = tokio::select! {
        result = client.get(RELEASE_MANIFEST_URL).header(reqwest::header::ACCEPT, "application/json").send() => {
            result.map_err(|error| AppError::new(format!("读取 Android CleanAD 更新清单失败：{error}")))?
        }
        _ = wait_for_cancellation(cancellation) => return Err(AppError::new("Android CleanAD 更新检查已取消。")),
    };
    if response.status() != reqwest::StatusCode::OK
        || response.url().as_str() != RELEASE_MANIFEST_URL
        || response
            .content_length()
            .is_some_and(|length| length > MANIFEST_LIMIT)
    {
        return Err(AppError::new("Android CleanAD 官方更新清单请求无效。"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = tokio::select! {
        result = response.chunk() => result.map_err(|error| AppError::new(format!("读取 Android CleanAD 更新清单失败：{error}")))?,
        _ = wait_for_cancellation(cancellation) => return Err(AppError::new("Android CleanAD 更新检查已取消。")),
    } {
        if bytes.len().saturating_add(chunk.len()) as u64 > MANIFEST_LIMIT {
            return Err(AppError::new("Android CleanAD 更新清单超过大小限制。"));
        }
        bytes.extend_from_slice(&chunk);
    }
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android CleanAD 更新检查已取消。"));
    }
    Ok(bytes)
}

async fn download_apk(
    url: &str,
    asset: &AndroidAsset,
    cancellation: &CancellationToken,
    output: &mut File,
) -> Result<String, AppError> {
    if url != asset.url(AndroidCleanAdUpdateSource::Gitee)
        && url != asset.url(AndroidCleanAdUpdateSource::GitHub)
    {
        return Err(AppError::new(
            "Android CleanAD APK 地址不在官方来源清单中。",
        ));
    }
    let client = reqwest::Client::builder()
        .timeout(APK_TIMEOUT)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 || attempt.url().scheme() != "https" {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .user_agent("OSXUtility Android CleanAD updater")
        .build()
        .map_err(|error| AppError::new(format!("创建 Android APK 下载请求失败：{error}")))?;
    let mut response = tokio::select! {
        result = client.get(url).send() => {
            result.map_err(|error| AppError::new(format!("下载 Android CleanAD APK 失败：{error}")))?
        }
        _ = wait_for_cancellation(cancellation) => return Err(AppError::new("Android CleanAD APK 下载已取消。")),
    };
    if response.status() != reqwest::StatusCode::OK
        || response.url().scheme() != "https"
        || response
            .content_length()
            .is_some_and(|length| length != asset.size)
    {
        return Err(AppError::new("Android CleanAD APK 下载响应无效。"));
    }
    let mut digest = Sha256::new();
    let mut received = 0u64;
    while let Some(chunk) = tokio::select! {
        result = response.chunk() => result.map_err(|error| AppError::new(format!("读取 Android CleanAD APK 失败：{error}")))?,
        _ = wait_for_cancellation(cancellation) => return Err(AppError::new("Android CleanAD APK 下载已取消。")),
    } {
        received = received
            .checked_add(chunk.len() as u64)
            .ok_or_else(|| AppError::new("Android CleanAD APK 大小溢出。"))?;
        if received > asset.size || received > APK_LIMIT {
            return Err(AppError::new("Android CleanAD APK 超过清单声明的大小。"));
        }
        digest.update(&chunk);
        output
            .write_all(&chunk)
            .map_err(|error| AppError::new(format!("写入 Android CleanAD APK 失败：{error}")))?;
    }
    if received != asset.size {
        return Err(AppError::new("Android CleanAD APK 下载不完整。"));
    }
    Ok(format!("{:x}", digest.finalize()))
}

async fn wait_for_cancellation(cancellation: &CancellationToken) {
    while !cancellation.is_cancelled() {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn create_runtime() -> Result<tokio::runtime::Runtime, AppError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| AppError::new(format!("启动 Android 更新任务失败：{error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanad_confirmation_binds_device_versions_and_artifact() {
        let mut manifest = ValidatedReleaseManifest {
            version: "2.0.0".into(),
            android_asset: AndroidAsset {
                size: 123,
                sha256: "a".repeat(64),
                gitee_url: "source-a".into(),
                github_url: "source-b".into(),
            },
        };
        let plan = AndroidCleanAdPlan {
            serial: "device".into(),
            check: evaluate_android_app_update("1.0.0", "2.0.0").unwrap(),
            asset: manifest.android_asset.clone(),
        };
        assert!(plan.validate("device", "1.0.0", &manifest).is_ok());
        assert!(plan.validate("other", "1.0.0", &manifest).is_err());
        assert!(plan.validate("device", "1.1.0", &manifest).is_err());
        manifest.version = "3.0.0".into();
        assert!(plan.validate("device", "1.0.0", &manifest).is_err());
        manifest.version = "2.0.0".into();
        manifest.android_asset.sha256 = "b".repeat(64);
        assert!(plan.validate("device", "1.0.0", &manifest).is_err());
    }
}
