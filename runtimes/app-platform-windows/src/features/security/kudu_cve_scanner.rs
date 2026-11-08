use app_core::kudu_cloud::{validated_saved_cloud_api_key, KuduCloudCredentials};
use app_core::kudu_cve_scanner::{
    filter_false_positives, summarize, KuduCvePageResult, KuduCveQuery, KuduCveScannerProvider,
    KuduCveSeverity, KuduCveVulnerability,
};
use serde_json::Value;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use url::Url;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
#[derive(Clone, Debug)]
pub struct KuduCveCloudCredentials {
    /// API base URL returned by authenticated Cloud discovery, e.g. `https://api.usekudu.com/api`.
    pub api_base_url: String,
    pub device_id: String,
    /// The caller must obtain this from the current secure credential store; never persist here.
    pub bearer_token: String,
}

#[derive(Clone, Debug)]
pub struct WindowsKuduCveScanner {
    credentials: KuduCveCloudCredentials,
}

impl WindowsKuduCveScanner {
    pub fn new(credentials: KuduCveCloudCredentials) -> Result<Self, String> {
        validate_credentials(&credentials)?;
        Ok(Self { credentials })
    }

    /// Discovers the API endpoint without registering the device or starting the Cloud worker.
    pub fn from_saved_credentials(credentials: KuduCloudCredentials) -> Result<Self, String> {
        let api_key = validated_saved_cloud_api_key(&credentials)?
            .map(str::to_owned)
            .ok_or_else(|| "No cloud API key configured. Link via Settings → Cloud.".to_owned())?;
        if credentials.machine_id.is_empty() {
            return Err(
                "No existing Kudu Cloud device ID. Link via Settings → Cloud before scanning."
                    .to_owned(),
            );
        }
        let api_base_url = super::discover_cloud_api_base_url_readonly(&api_key)?;
        Self::new(KuduCveCloudCredentials {
            api_base_url,
            device_id: credentials.machine_id,
            bearer_token: api_key,
        })
    }
}

impl KuduCveScannerProvider for WindowsKuduCveScanner {
    fn fetch(&self, query: &KuduCveQuery) -> Result<KuduCvePageResult, String> {
        let mut url = build_vulnerability_url(&self.credentials, query)?;
        let body = get_json(&mut url, &self.credentials.bearer_token)?;
        let raw = body
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let vulnerabilities = raw
            .iter()
            .filter_map(parse_vulnerability)
            .collect::<Vec<_>>();
        let vulnerabilities = filter_false_positives(vulnerabilities);
        let summary = summarize(&vulnerabilities);
        Ok(KuduCvePageResult {
            total: vulnerabilities.len(),
            has_next_page: body.get("next_page_url").and_then(Value::as_str).is_some(),
            library_size: body
                .get("library_size")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(usize::MAX as u64) as usize,
            vulnerabilities,
            summary,
        })
    }
}

fn validate_credentials(credentials: &KuduCveCloudCredentials) -> Result<(), String> {
    app_core::kudu_cloud::validate_cloud_api_key(&credentials.bearer_token)?;
    let url = Url::parse(&credentials.api_base_url)
        .map_err(|_| "Kudu Cloud API 地址无效。".to_owned())?;
    let host = url
        .host_str()
        .ok_or_else(|| "Kudu Cloud API 主机名缺失。".to_owned())?;
    let normalized_host = host.to_ascii_lowercase();
    let trusted_host =
        normalized_host == "usekudu.com" || normalized_host.ends_with(".usekudu.com");
    if url.scheme() != "https"
        || !trusted_host
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("CVE 扫描只允许访问 HTTPS 的 Kudu Cloud API 地址。".to_owned());
    }
    if credentials.device_id.is_empty()
        || credentials.device_id.len() > 200
        || credentials.device_id.chars().any(char::is_control)
    {
        return Err("Kudu Cloud 设备标识符无效。".to_owned());
    }
    Ok(())
}

fn build_vulnerability_url(
    credentials: &KuduCveCloudCredentials,
    query: &KuduCveQuery,
) -> Result<Url, String> {
    let mut url = Url::parse(&credentials.api_base_url)
        .map_err(|_| "Kudu Cloud API 地址无效。".to_owned())?;
    {
        let mut segments = url
            .path_segments_mut()
            .map_err(|_| "Kudu Cloud API 地址不能包含有效的路径段。".to_owned())?;
        segments.pop_if_empty();
        segments.push("devices");
        segments.push(&credentials.device_id);
        segments.push("vulnerabilities");
    }
    let mut parameters = url::form_urlencoded::Serializer::new(String::new());
    if query.page > 1 {
        parameters.append_pair("page", &query.page.min(10_000).to_string());
    }
    if matches!(query.severity.as_str(), "critical" | "high") {
        parameters.append_pair("severity", &query.severity);
    }
    let search = query
        .search
        .chars()
        .filter(|character| !character.is_control())
        .take(100)
        .collect::<String>();
    if !search.is_empty() {
        parameters.append_pair("search", &search);
    }
    let query = parameters.finish();
    if !query.is_empty() {
        url.set_query(Some(&query));
    }
    Ok(url)
}

fn parse_vulnerability(value: &Value) -> Option<KuduCveVulnerability> {
    let object = value.as_object()?;
    let cve_id = object.get("cve_id")?.as_str()?.trim();
    let app_name = object.get("app_name")?.as_str()?.trim();
    if cve_id.is_empty() || cve_id.len() > 128 || app_name.is_empty() || app_name.len() > 512 {
        return None;
    }
    let severity = object
        .get("severity")
        .and_then(Value::as_str)
        .map(KuduCveSeverity::parse)
        .unwrap_or(KuduCveSeverity::None);
    let cvss_score = object
        .get("cvss_score")
        .and_then(|score| match score {
            Value::Number(number) => number.as_f64(),
            Value::String(value) => value.parse::<f64>().ok(),
            _ => None,
        })
        .filter(|score| score.is_finite() && (0.0..=10.0).contains(score))
        .map(|score| score as f32);
    Some(KuduCveVulnerability {
        id: object.get("id").and_then(Value::as_i64).unwrap_or(0),
        cve_id: cve_id.to_owned(),
        app_name: app_name.to_owned(),
        installed_version: object
            .get("installed_version")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(256)
            .collect(),
        severity,
        cvss_score,
        fixed_in: bounded_optional_string(object.get("fixed_in"), 256),
        description: bounded_optional_string(object.get("description"), 20_000),
        first_detected_at: bounded_string(object.get("first_detected_at"), 128),
        last_scanned_at: bounded_string(object.get("last_scanned_at"), 128),
    })
}

fn bounded_optional_string(value: Option<&Value>, maximum: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(maximum).collect())
}

fn bounded_string(value: Option<&Value>, maximum: usize) -> String {
    bounded_optional_string(value, maximum).unwrap_or_default()
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn get_json(url: &mut Url, bearer_token: &str) -> Result<Value, String> {
    let host = url
        .host_str()
        .ok_or_else(|| "Kudu Cloud API 主机名缺失。".to_owned())?;
    let path = format!(
        "{}{}",
        url.path(),
        url.query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    );
    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let agent = wide("AntiDefender/1.0");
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
        return Err(last_http_error("启动 Kudu Cloud HTTPS 会话失败"));
    }
    unsafe {
        WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000)
            .ok()
            .map_err(|error| format!("设置 Kudu Cloud 请求超时失败：{error}"))?;
    }
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(host_wide.as_ptr()),
            url.port_or_known_default().unwrap_or(443),
            0,
        )
    });
    if connect.0.is_null() {
        return Err(last_http_error("连接 Kudu Cloud 失败"));
    }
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
        return Err(last_http_error("创建 Kudu Cloud HTTPS 请求失败"));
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
        return Err(last_http_error("禁用 Kudu Cloud 重定向失败"));
    }
    let headers = wide(&format!(
        "Accept: application/json\r\nAuthorization: Bearer {bearer_token}\r\n"
    ));
    unsafe {
        WinHttpSendRequest(
            request.0,
            Some(&headers[..headers.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .ok()
        .map_err(|error| format!("发送 Kudu Cloud 请求失败：{error}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .ok()
            .map_err(|error| format!("接收 Kudu Cloud 响应失败：{error}"))?;
    }
    let status = query_status(request.0)?;
    let started = Instant::now();
    let mut bytes = Vec::new();
    loop {
        if started.elapsed() > Duration::from_secs(30) {
            return Err("Kudu Cloud CVE 请求超过 30 秒。".to_owned());
        }
        let mut available = 0u32;
        unsafe {
            WinHttpQueryDataAvailable(request.0, &mut available)
                .ok()
                .map_err(|error| format!("读取 Kudu Cloud 响应长度失败：{error}"))?;
        }
        if available == 0 {
            break;
        }
        let count = (available as usize).min(64 * 1024);
        if bytes.len().saturating_add(count) > MAX_RESPONSE_BYTES {
            return Err("Kudu Cloud CVE 响应超过 10 MiB 安全上限。".to_owned());
        }
        let mut chunk = vec![0u8; count];
        let mut read = 0u32;
        unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast::<c_void>(),
                count as u32,
                &mut read,
            )
            .ok()
            .map_err(|error| format!("读取 Kudu Cloud 响应失败：{error}"))?;
        }
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    if !(200..300).contains(&status) {
        return Err(match status {
            401 => "Kudu Cloud 授权凭据无效（HTTP 401）。".to_owned(),
            402 | 403 => format!("CVE 扫描需要有效的 Kudu Cloud 订阅（HTTP {status}）。"),
            _ => format!("Kudu Cloud CVE 请求失败（HTTP {status}）。"),
        });
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("Kudu Cloud CVE 响应不是有效 JSON：{error}"))
}

fn query_status(handle: *mut c_void) -> Result<u32, String> {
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
        .map_err(|error| format!("读取 Kudu Cloud HTTP 状态失败：{error}"))?;
    }
    Ok(status)
}

fn last_http_error(action: &str) -> String {
    format!("{action}：{}", std::io::Error::last_os_error())
}
