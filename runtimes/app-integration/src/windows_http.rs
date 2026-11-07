use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::time::{Duration, Instant};
use url::Url;

const MAX_URL_CHARS: usize = 2_048;
const MAX_READ_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) struct WindowsHttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
}

/// Performs one bounded HTTPS GET without following redirects or starting a child process.
/// Callers must constrain the URL to their own fixed or otherwise validated source list.
pub(crate) fn get_bytes(
    value: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    maximum_bytes: usize,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<WindowsHttpResponse, AppError> {
    let url = validate_https_url(value)?;
    validate_request_headers(user_agent, headers)?;
    if maximum_bytes == 0 || maximum_bytes > 64 * 1024 * 1024 {
        return Err(AppError::new("HTTPS 响应字节上限无效。"));
    }
    if timeout.is_zero() || timeout > Duration::from_secs(15 * 60) {
        return Err(AppError::new("HTTPS 请求超时范围无效。"));
    }
    #[cfg(windows)]
    {
        get_bytes_windows(
            &url,
            user_agent,
            headers,
            maximum_bytes,
            timeout,
            cancellation,
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (
            url,
            user_agent,
            headers,
            maximum_bytes,
            timeout,
            cancellation,
        );
        Err(AppError::new("Windows HTTPS 请求目前仅支持 Windows。"))
    }
}

fn validate_https_url(value: &str) -> Result<Url, AppError> {
    if value.chars().count() > MAX_URL_CHARS {
        return Err(AppError::new("HTTPS 来源 URL 超过 2048 个字符。"));
    }
    let url = Url::parse(value).map_err(|_| AppError::new("HTTPS 来源 URL 无效。"))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(AppError::new("来源仅允许不含凭据和片段的 HTTPS URL。"));
    }
    Ok(url)
}

fn validate_request_headers(user_agent: &str, headers: &[(&str, &str)]) -> Result<(), AppError> {
    if user_agent.is_empty()
        || user_agent.len() > 256
        || user_agent
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b'\r' || byte == b'\n')
        || headers.len() > 16
        || headers.iter().any(|(name, value)| {
            name.is_empty()
                || name.len() > 128
                || !name.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric()
                        || matches!(
                            byte,
                            b'!' | b'#'
                                | b'$'
                                | b'%'
                                | b'&'
                                | b'\''
                                | b'*'
                                | b'+'
                                | b'-'
                                | b'.'
                                | b'^'
                                | b'_'
                                | b'`'
                                | b'|'
                                | b'~'
                        )
                })
                || value.len() > 4_096
                || value
                    .bytes()
                    .any(|byte| byte == b'\r' || byte == b'\n' || byte == 0)
        })
    {
        return Err(AppError::new("HTTPS 请求头无效。"));
    }
    Ok(())
}

#[cfg(windows)]
fn get_bytes_windows(
    url: &Url,
    user_agent: &str,
    headers: &[(&str, &str)],
    maximum_bytes: usize,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> Result<WindowsHttpResponse, AppError> {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;

    let host = url
        .host_str()
        .ok_or_else(|| AppError::new("HTTPS 主机名缺失。"))?;
    let path = format!(
        "{}{}",
        url.path(),
        url.query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    );
    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let agent = wide(user_agent);
    let host_wide = wide(host);
    let path_wide = wide(&path);
    let get = wide("GET");
    let version = wide("HTTP/1.1");
    let empty = wide("");
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err(last_http_error("启动 HTTPS 会话失败"));
    }
    let started = Instant::now();
    set_remaining_timeout(session.0, started, timeout)?;
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(host_wide.as_ptr()),
            url.port_or_known_default().unwrap_or(443),
            0,
        )
    });
    if connect.0.is_null() {
        return Err(last_http_error("连接 HTTPS 主机失败"));
    }
    set_remaining_timeout(session.0, started, timeout)?;
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(get.as_ptr()),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR(version.as_ptr()),
            PCWSTR(empty.as_ptr()),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        return Err(last_http_error("创建 HTTPS 请求失败"));
    }
    let no_redirects = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
    if unsafe {
        !WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&no_redirects),
        )
        .as_bool()
    } {
        return Err(last_http_error("禁用 HTTPS 自动重定向失败"));
    }
    check_cancelled(cancellation)?;
    set_remaining_timeout(session.0, started, timeout)?;
    let headers_wide = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect::<String>();
    let headers_wide = wide(&headers_wide);
    let headers_ptr = if headers_wide.len() > 1 {
        Some(&headers_wide[..headers_wide.len() - 1])
    } else {
        None
    };
    unsafe {
        WinHttpSendRequest(request.0, headers_ptr, None, 0, 0, 0)
            .ok()
            .map_err(|error| AppError::new(format!("发送 HTTPS 请求失败：{error}")))?;
    }
    check_cancelled(cancellation)?;
    set_remaining_timeout(session.0, started, timeout)?;
    unsafe {
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .ok()
            .map_err(|error| AppError::new(format!("接收 HTTPS 响应失败：{error}")))?;
    }
    let status = query_status(request.0)?;
    if !(200..300).contains(&status) {
        return Ok(WindowsHttpResponse {
            status,
            body: Vec::new(),
        });
    }

    let mut body = Vec::new();
    loop {
        check_cancelled(cancellation)?;
        set_remaining_timeout(session.0, started, timeout)?;
        let mut available = 0u32;
        unsafe {
            WinHttpQueryDataAvailable(request.0, &mut available)
                .ok()
                .map_err(|error| AppError::new(format!("读取 HTTPS 响应长度失败：{error}")))?;
        }
        if available == 0 {
            break;
        }
        let remaining = maximum_bytes.saturating_add(1).saturating_sub(body.len());
        if remaining == 0 {
            return Err(AppError::new("HTTPS 响应超过配置的字节上限。"));
        }
        let count = (available as usize)
            .min(remaining)
            .min(MAX_READ_CHUNK_BYTES);
        let mut buffer = vec![0u8; count];
        let mut read = 0u32;
        set_remaining_timeout(session.0, started, timeout)?;
        unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast::<c_void>(),
                count as u32,
                &mut read,
            )
            .ok()
            .map_err(|error| AppError::new(format!("读取 HTTPS 响应失败：{error}")))?;
        }
        if read == 0 {
            return Err(AppError::new("HTTPS 响应读取提前结束。"));
        }
        body.extend_from_slice(&buffer[..read as usize]);
        if body.len() > maximum_bytes {
            return Err(AppError::new("HTTPS 响应超过配置的字节上限。"));
        }
    }
    Ok(WindowsHttpResponse { status, body })
}

#[cfg(windows)]
struct WinHttpHandle(*mut std::ffi::c_void);

#[cfg(windows)]
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
fn set_remaining_timeout(
    session: *mut std::ffi::c_void,
    started: Instant,
    timeout: Duration,
) -> Result<(), AppError> {
    use windows::Win32::Networking::WinHttp::WinHttpSetTimeouts;
    let Some(remaining) = timeout.checked_sub(started.elapsed()) else {
        return Err(AppError::new("HTTPS 请求超时。"));
    };
    let milliseconds = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
    unsafe {
        WinHttpSetTimeouts(
            session,
            milliseconds,
            milliseconds,
            milliseconds,
            milliseconds,
        )
    }
    .ok()
    .map_err(|error| AppError::new(format!("设置 HTTPS 请求超时失败：{error}")))
}

#[cfg(windows)]
fn query_status(handle: *mut std::ffi::c_void) -> Result<u32, AppError> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;
    let mut status = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            handle,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut length,
            std::ptr::null_mut(),
        )
        .ok()
        .map_err(|error| AppError::new(format!("读取 HTTPS 状态码失败：{error}")))?;
    }
    Ok(status)
}

#[cfg(windows)]
fn check_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("HTTPS 请求已取消。"))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn last_http_error(action: &str) -> AppError {
    AppError::new(format!("{action}：{}", std::io::Error::last_os_error()))
}

#[cfg(test)]
mod tests {
    use super::{validate_https_url, validate_request_headers};

    #[test]
    fn https_validation_rejects_credentials_fragments_and_plain_http() {
        assert!(validate_https_url("https://example.com/path").is_ok());
        assert!(validate_https_url("http://example.com/path").is_err());
        assert!(validate_https_url("https://user@example.com/path").is_err());
        assert!(validate_https_url("https://example.com/path#fragment").is_err());
    }

    #[test]
    fn request_header_values_reject_injection() {
        assert!(
            validate_request_headers("AntiDefender/1.0", &[("Accept", "application/json")]).is_ok()
        );
        assert!(validate_request_headers(
            "AntiDefender/1.0",
            &[("Accept", "application/json\r\nX: y")]
        )
        .is_err());
        assert!(validate_request_headers("Agent\nInjected", &[]).is_err());
    }
}
