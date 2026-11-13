#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use app_core::android_app_update::evaluate_android_app_update;
use app_core::android_app_update::AndroidAppUpdateCheckResult;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use serde_json::Value;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::io::Read;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
use std::time::Duration;

const VERSION_MANIFEST_URL: &str =
    "https://ahuamiao.com/sites/other/android-ad-cleaner-latest.json";
const GITHUB_LATEST_URL: &str =
    "https://api.github.com/repos/rddmwmddr/android-ad-cleaner/releases/latest";
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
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
        self.check_latest_with_cancellation(current_version, &CancellationToken::default())
    }

    /// Performs the same fixed-source query while allowing the caller to cancel an active request.
    pub fn check_latest_with_cancellation(
        &self,
        current_version: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidAppUpdateCheckResult, AppError> {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            let latest_version = read_version(VERSION_MANIFEST_URL, cancellation)
                .or_else(|_| read_version(GITHUB_LATEST_URL, cancellation))
                .map_err(|_| AppError::new("无法读取 Android 清理工具的最新版本信息。"))?;
            evaluate_android_app_update(current_version, &latest_version).map_err(AppError::new)
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (current_version, cancellation);
            Err(AppError::new(
                "Android 清理工具版本检查目前仅支持 Windows、macOS 和 Linux。",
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
    parse_version_response(&response.body)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn read_version(uri: &str, cancellation: &CancellationToken) -> Result<String, AppError> {
    if uri != VERSION_MANIFEST_URL && uri != GITHUB_LATEST_URL {
        return Err(AppError::new("版本检查地址不在固定来源清单中。"));
    }
    if cancellation.is_cancelled() {
        return Err(AppError::new("版本检查已取消。"));
    }

    let mut last_error = None;
    for executable in curl_candidates() {
        if !std::path::Path::new(executable).is_file() {
            continue;
        }
        match read_curl_response(executable, uri, cancellation) {
            Ok(body) => return parse_version_response(&body),
            Err(error) => last_error = Some(error),
        }
        if cancellation.is_cancelled() {
            break;
        }
    }
    Err(last_error.unwrap_or_else(|| AppError::new("未找到可用的 HTTPS 请求工具。")))
}

#[cfg(target_os = "macos")]
fn curl_candidates() -> &'static [&'static str] {
    &[
        "/usr/bin/curl",
        "/opt/homebrew/bin/curl",
        "/usr/local/bin/curl",
    ]
}

#[cfg(target_os = "linux")]
fn curl_candidates() -> &'static [&'static str] {
    &["/usr/bin/curl", "/bin/curl", "/usr/local/bin/curl"]
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn read_curl_response(
    executable: &str,
    uri: &str,
    cancellation: &CancellationToken,
) -> Result<Vec<u8>, AppError> {
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::thread;
    use std::time::Instant;

    const STATUS_MARKER: &[u8] = b"\n__OSXUTILITY_HTTP_STATUS__";
    const MAX_OUTPUT_BYTES: usize = MAX_RESPONSE_BYTES + 128;

    let mut child = Command::new(executable)
        .arg("--disable")
        .arg("--silent")
        .arg("--show-error")
        .arg("--location")
        .arg("--max-time")
        .arg(REQUEST_TIMEOUT.as_secs().to_string())
        .arg("--connect-timeout")
        .arg("4")
        .arg("--max-redirs")
        .arg("3")
        .arg("--max-filesize")
        .arg(MAX_RESPONSE_BYTES.to_string())
        .arg("--proto")
        .arg("=https")
        .arg("--proto-redir")
        .arg("=https")
        .arg("--header")
        .arg("Accept: application/json")
        .arg("--user-agent")
        .arg("OSXUtility")
        .arg("--write-out")
        .arg("\\n__OSXUTILITY_HTTP_STATUS__%{http_code}")
        .arg(uri)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| AppError::new("启动 HTTPS 请求工具失败。"))?;
    let Some(stdout) = child.stdout.take() else {
        terminate_child(&mut child);
        return Err(AppError::new("读取 HTTPS 响应失败。"));
    };
    let output_too_large = Arc::new(AtomicBool::new(false));
    let reader_overflow = Arc::clone(&output_too_large);
    let reader = thread::spawn(move || {
        let mut bytes = Vec::with_capacity(MAX_OUTPUT_BYTES.min(8 * 1024));
        let mut bounded = stdout.take((MAX_OUTPUT_BYTES + 1) as u64);
        let result = bounded.read_to_end(&mut bytes);
        if bytes.len() > MAX_OUTPUT_BYTES {
            reader_overflow.store(true, Ordering::Release);
        }
        result.map(|_| bytes)
    });

    let started = Instant::now();
    let process_status = loop {
        if cancellation.is_cancelled() {
            terminate_child(&mut child);
            let _ = reader.join();
            return Err(AppError::new("版本检查已取消。"));
        }
        if output_too_large.load(Ordering::Acquire) {
            terminate_child(&mut child);
            let _ = reader.join();
            return Err(AppError::new("版本检查响应超出大小限制。"));
        }
        if started.elapsed() >= REQUEST_TIMEOUT {
            terminate_child(&mut child);
            let _ = reader.join();
            return Err(AppError::new("版本检查请求超时。"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(_) => {
                terminate_child(&mut child);
                let _ = reader.join();
                return Err(AppError::new("等待 HTTPS 请求工具失败。"));
            }
        }
    };
    let output = reader
        .join()
        .map_err(|_| AppError::new("读取 HTTPS 响应失败。"))?
        .map_err(|_| AppError::new("读取 HTTPS 响应失败。"))?;
    if output.len() > MAX_OUTPUT_BYTES || output_too_large.load(Ordering::Acquire) {
        return Err(AppError::new("版本检查响应超出大小限制。"));
    }
    if !process_status.success() {
        return Err(AppError::new("版本检查请求失败。"));
    }

    let marker = output
        .windows(STATUS_MARKER.len())
        .rposition(|window| window == STATUS_MARKER)
        .ok_or_else(|| AppError::new("版本检查响应状态缺失。"))?;
    let status_bytes = &output[marker + STATUS_MARKER.len()..];
    let status_text =
        std::str::from_utf8(status_bytes).map_err(|_| AppError::new("版本检查响应状态无效。"))?;
    let status = status_text
        .parse::<u16>()
        .map_err(|_| AppError::new("版本检查响应状态无效。"))?;
    if !(200..300).contains(&status) {
        return Err(AppError::new("版本检查请求失败。"));
    }
    let body = &output[..marker];
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(AppError::new("版本检查响应超出大小限制。"));
    }
    Ok(body.to_vec())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn terminate_child(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn parse_version_response(bytes: &[u8]) -> Result<String, AppError> {
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(AppError::new("版本检查响应超出大小限制。"));
    }
    let body: Value =
        serde_json::from_slice(bytes).map_err(|_| AppError::new("版本检查返回了无效 JSON。"))?;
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
