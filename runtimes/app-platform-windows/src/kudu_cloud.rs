use crate::kudu_telemetry::{
    apply_latest_capability_preferences, assemble_and_send_telemetry, TelemetryPreferences,
    TelemetrySchedule, WindowsKuduTelemetryProvider,
};
use app_core::kudu_cloud::{
    classify_pusher_event, telemetry_watchdog_expired, validate_cloud_api_key,
    validated_saved_cloud_api_key, KuduCloudConnectionState, KuduCloudCredentials,
    KuduCloudPusherEvent, KuduCloudStatus, ThreatMonitorCommand,
};
use app_core::kudu_config::{resolve_settings, KuduSettingsProvider};
use app_core::kudu_threat_monitor::{ThreatAlertLimiter, ThreatMonitorEngine, ThreatSnapshot};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::{form_urlencoded, Url};
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

const SERVER_URL: &str = "https://cloud.usekudu.com";
const KUDU_APP_VERSION: &str = "3.8.0";
const MAX_HTTP_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_WS_MESSAGE_BYTES: usize = 512 * 1024;
const RECONNECT_DELAYS: [Duration; 3] = [
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
];

#[derive(Clone)]
pub struct WindowsKuduCloudAgent {
    settings: Arc<dyn KuduSettingsProvider>,
    shared: Arc<SharedState>,
}

struct SharedState {
    status: Mutex<KuduCloudStatus>,
    worker_control: Mutex<Option<WorkerControl>>,
    threat_engine: Mutex<ThreatMonitorEngine>,
    threat_alert_limiter: Mutex<ThreatAlertLimiter>,
    threat_monitor_enabled: AtomicBool,
    threat_notification: Mutex<Option<String>>,
    blacklist_generation: AtomicU64,
    last_telemetry_success_ms: AtomicU64,
    telemetry_reconnect_requested: AtomicBool,
}

struct WorkerControl {
    stop: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

#[derive(Clone, Debug, Deserialize)]
struct ConnectConfig {
    ws: WebSocketConfig,
    api: String,
    broadcasting: String,
}

#[derive(Clone, Debug, Deserialize)]
struct WebSocketConfig {
    host: String,
    port: u16,
    key: String,
    tls: bool,
}

impl WindowsKuduCloudAgent {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>) -> Self {
        Self {
            settings,
            shared: Arc::new(SharedState {
                status: Mutex::new(KuduCloudStatus::default()),
                worker_control: Mutex::new(None),
                threat_engine: Mutex::new(ThreatMonitorEngine::default()),
                threat_alert_limiter: Mutex::new(ThreatAlertLimiter::default()),
                threat_monitor_enabled: AtomicBool::new(false),
                threat_notification: Mutex::new(None),
                blacklist_generation: AtomicU64::new(0),
                last_telemetry_success_ms: AtomicU64::new(0),
                telemetry_reconnect_requested: AtomicBool::new(false),
            }),
        }
    }

    pub fn threat_monitor_active(&self) -> bool {
        self.shared.threat_monitor_enabled.load(Ordering::Acquire)
    }

    pub fn threat_snapshot(&self) -> Option<ThreatSnapshot> {
        if !self.threat_monitor_active() {
            return None;
        }
        self.shared
            .threat_engine
            .lock()
            .ok()
            .and_then(|engine| engine.snapshot())
    }

    pub fn latest_threat_notification(&self) -> Option<String> {
        self.shared
            .threat_notification
            .lock()
            .ok()
            .and_then(|message| message.clone())
    }

    pub fn status(&self) -> KuduCloudStatus {
        self.shared
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_else(|_| KuduCloudStatus {
                state: KuduCloudConnectionState::Error,
                error: Some("Kudu Cloud 状态锁不可用。".to_owned()),
                ..KuduCloudStatus::default()
            })
    }

    /// Mirrors Kudu's existing app-start behavior: a persisted key starts the agent automatically.
    pub fn start_if_linked(&self) -> Result<(), String> {
        self.stop_worker(true);
        let credentials = match self.settings.read_cloud_credentials() {
            Ok(credentials) => credentials,
            Err(error) => {
                self.set_status(KuduCloudStatus {
                    state: KuduCloudConnectionState::Error,
                    error: Some(error.clone()),
                    ..KuduCloudStatus::default()
                });
                return Err(error);
            }
        };
        let api_key = match validated_saved_cloud_api_key(&credentials) {
            Ok(Some(api_key)) => api_key.to_owned(),
            Ok(None) => {
                self.set_status(KuduCloudStatus {
                    device_id: Some(credentials.machine_id),
                    ..KuduCloudStatus::default()
                });
                return Ok(());
            }
            Err(error) => {
                self.set_status(KuduCloudStatus {
                    state: KuduCloudConnectionState::Error,
                    device_id: Some(credentials.machine_id),
                    has_saved_key: false,
                    error: Some(error.clone()),
                    ..KuduCloudStatus::default()
                });
                return Err(error);
            }
        };
        self.start_worker(credentials, api_key, None);
        Ok(())
    }

    /// Discovers and registers the device before storing the key, then starts the real Pusher
    /// private-channel connection. The key is not persisted if the upstream link request fails.
    pub fn link(&self, api_key: &str) -> Result<(), String> {
        validate_cloud_api_key(api_key)?;
        self.stop_worker(true);
        let credentials = self.settings.read_cloud_credentials()?;
        self.set_status(KuduCloudStatus {
            state: KuduCloudConnectionState::Connecting,
            device_id: Some(credentials.machine_id.clone()),
            has_saved_key: credentials.api_key.is_some(),
            error: None,
            ..KuduCloudStatus::default()
        });
        let config = match discover_and_register(api_key, &credentials.machine_id) {
            Ok(config) => config,
            Err(error) => {
                self.set_status(KuduCloudStatus {
                    state: KuduCloudConnectionState::Error,
                    device_id: Some(credentials.machine_id),
                    has_saved_key: credentials.api_key.is_some(),
                    error: Some(error.clone()),
                    ..KuduCloudStatus::default()
                });
                return Err(error);
            }
        };
        if let Err(error) = self.settings.store_cloud_api_key(api_key) {
            self.set_status(KuduCloudStatus {
                state: KuduCloudConnectionState::Error,
                device_id: Some(credentials.machine_id),
                error: Some(error.clone()),
                ..KuduCloudStatus::default()
            });
            return Err(error);
        }
        self.start_worker(
            KuduCloudCredentials {
                machine_id: credentials.machine_id,
                api_key: Some(api_key.to_owned()),
                api_key_error: None,
            },
            api_key.to_owned(),
            Some(config),
        );
        Ok(())
    }

    pub fn reconnect(&self) -> Result<(), String> {
        self.stop_worker(true);
        let credentials = self.settings.read_cloud_credentials()?;
        let api_key = match validated_saved_cloud_api_key(&credentials) {
            Ok(Some(api_key)) => api_key.to_owned(),
            Ok(None) => {
                let error = "没有已保存的 Kudu Cloud 密钥，请先关联设备。".to_owned();
                self.set_status(KuduCloudStatus {
                    device_id: Some(credentials.machine_id),
                    error: Some(error.clone()),
                    ..KuduCloudStatus::default()
                });
                return Err(error);
            }
            Err(error) => {
                self.set_status(KuduCloudStatus {
                    state: KuduCloudConnectionState::Error,
                    device_id: Some(credentials.machine_id),
                    has_saved_key: false,
                    error: Some(error.clone()),
                    ..KuduCloudStatus::default()
                });
                return Err(error);
            }
        };
        self.start_worker(credentials, api_key, None);
        Ok(())
    }

    pub fn unlink(&self) -> Result<(), String> {
        self.stop_worker(true);
        self.settings.clear_cloud_api_key()?;
        let current = self.status();
        self.set_status(KuduCloudStatus {
            device_id: current.device_id,
            ..KuduCloudStatus::default()
        });
        Ok(())
    }

    pub fn shutdown(&self) {
        self.stop_worker(false);
    }

    fn set_status(&self, status: KuduCloudStatus) {
        if let Ok(mut current) = self.shared.status.lock() {
            *current = status;
        }
    }

    fn start_worker(
        &self,
        credentials: KuduCloudCredentials,
        api_key: String,
        initial_config: Option<ConnectConfig>,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let shared = Arc::clone(&self.shared);
        let settings = Arc::clone(&self.settings);
        let machine_id = credentials.machine_id;
        if let Ok(mut status) = self.shared.status.lock() {
            *status = KuduCloudStatus {
                state: KuduCloudConnectionState::Connecting,
                device_id: Some(machine_id.clone()),
                has_saved_key: true,
                error: None,
                ..KuduCloudStatus::default()
            };
        }
        let join = thread::spawn(move || {
            let mut attempt = 0usize;
            let mut next_config = initial_config;
            while !worker_stop.load(Ordering::Acquire) {
                let config = match next_config.take() {
                    Some(config) => Ok(config),
                    None => discover_and_register(&api_key, &machine_id),
                };
                let result = config.and_then(|config| {
                    receive_private_channel(
                        &config,
                        &api_key,
                        &machine_id,
                        &worker_stop,
                        Arc::clone(&shared),
                        Arc::clone(&settings),
                    )
                });
                if worker_stop.load(Ordering::Acquire) {
                    break;
                }
                match result {
                    Ok(()) => {
                        attempt = 0;
                        set_shared_status(
                            &shared,
                            KuduCloudStatus {
                                state: KuduCloudConnectionState::Disconnected,
                                device_id: Some(machine_id.clone()),
                                has_saved_key: true,
                                error: Some("Kudu Cloud 连接已关闭，正在重连。".to_owned()),
                                ..KuduCloudStatus::default()
                            },
                        );
                    }
                    Err(error) => {
                        let terminal = is_terminal_cloud_error(&error);
                        let message = error;
                        set_shared_status(
                            &shared,
                            KuduCloudStatus {
                                state: if terminal {
                                    KuduCloudConnectionState::Error
                                } else {
                                    KuduCloudConnectionState::Disconnected
                                },
                                device_id: Some(machine_id.clone()),
                                has_saved_key: true,
                                error: Some(message),
                                ..KuduCloudStatus::default()
                            },
                        );
                        if terminal {
                            break;
                        }
                    }
                }
                let delay = RECONNECT_DELAYS[attempt.min(RECONNECT_DELAYS.len() - 1)];
                attempt = (attempt + 1).min(RECONNECT_DELAYS.len() - 1);
                if wait_or_stop(&worker_stop, delay) {
                    break;
                }
                set_shared_status(
                    &shared,
                    KuduCloudStatus {
                        state: KuduCloudConnectionState::Connecting,
                        device_id: Some(machine_id.clone()),
                        has_saved_key: true,
                        error: None,
                        ..KuduCloudStatus::default()
                    },
                );
            }
            if worker_stop.load(Ordering::Acquire) {
                let device_id = shared
                    .status
                    .lock()
                    .ok()
                    .and_then(|status| status.device_id.clone());
                set_shared_status(
                    &shared,
                    KuduCloudStatus {
                        device_id,
                        ..KuduCloudStatus::default()
                    },
                );
            }
        });
        if let Ok(mut control) = self.shared.worker_control.lock() {
            *control = Some(WorkerControl { stop, join });
        }
    }

    fn stop_worker(&self, join: bool) {
        let worker = self
            .shared
            .worker_control
            .lock()
            .ok()
            .and_then(|mut control| control.take());
        if let Some(worker) = worker {
            worker.stop.store(true, Ordering::Release);
            if join {
                let _ = worker.join.join();
            }
        }
    }
}

impl Drop for WindowsKuduCloudAgent {
    fn drop(&mut self) {
        self.stop_worker(false);
    }
}

fn set_shared_status(shared: &SharedState, status: KuduCloudStatus) {
    if let Ok(mut current) = shared.status.lock() {
        *current = status;
    }
}

fn wait_or_stop(stop: &AtomicBool, duration: Duration) -> bool {
    let started = Instant::now();
    while started.elapsed() < duration {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        thread::sleep(Duration::from_millis(100));
    }
    stop.load(Ordering::Acquire)
}

fn discover_and_register(api_key: &str, machine_id: &str) -> Result<ConnectConfig, String> {
    let config = discover_cloud_config(api_key)?;

    let body = serde_json::to_vec(&json!({
        "machineId": machine_id,
        "appVersion": KUDU_APP_VERSION,
        "hostname": device_hostname(),
        "os": "Windows",
        "isServer": false
    }))
    .map_err(|error| format!("序列化 Kudu Cloud 设备注册信息失败：{error}"))?;
    let registration_url = append_api_path(
        &config.api,
        &format!("/devices/{}/register", encode_path_segment(machine_id)),
    )?;
    let registration = request_http(
        &registration_url,
        "POST",
        &format!(
            "Authorization: Bearer {api_key}\r\nAccept: application/json\r\nContent-Type: application/json\r\n"
        ),
        Some(&body),
    )?;
    if !(200..300).contains(&registration.status) {
        return Err(cloud_http_error(registration.status, &registration.body));
    }
    Ok(config)
}

/// Discovers the Cloud API using a single authenticated GET. This does not register the device
/// or start the background connection worker, so read-only clients can query existing records.
pub(crate) fn discover_cloud_api_base_url_readonly(api_key: &str) -> Result<String, String> {
    Ok(discover_cloud_config(api_key)?.api)
}

fn discover_cloud_config(api_key: &str) -> Result<ConnectConfig, String> {
    validate_cloud_api_key(api_key)?;
    let discovery_url = Url::parse(&format!("{SERVER_URL}/api/connect"))
        .map_err(|_| "Kudu Cloud 默认地址无效。".to_owned())?;
    let discovery_response = request_http(
        &discovery_url,
        "GET",
        &format!("Authorization: Bearer {api_key}\r\nAccept: application/json\r\n"),
        None,
    )?;
    if !(200..300).contains(&discovery_response.status) {
        return Err(cloud_http_error(
            discovery_response.status,
            &discovery_response.body,
        ));
    }
    let config: ConnectConfig = serde_json::from_slice(&discovery_response.body)
        .map_err(|error| format!("Kudu Cloud 发现响应无效：{error}"))?;
    validate_connect_config(&config)?;
    Ok(config)
}

fn validate_connect_config(config: &ConnectConfig) -> Result<(), String> {
    let api = Url::parse(&config.api).map_err(|_| "Kudu Cloud API 地址无效。".to_owned())?;
    let broadcasting =
        Url::parse(&config.broadcasting).map_err(|_| "Kudu Cloud 广播授权地址无效。".to_owned())?;
    if !is_trusted_https_url(&api) || !is_trusted_https_url(&broadcasting) {
        return Err("Kudu Cloud 发现响应包含不受信任的 API 或广播地址。".to_owned());
    }
    let host = config.ws.host.trim();
    if host.is_empty()
        || host.len() > 253
        || host
            .chars()
            .any(|character| character.is_control() || character == '/' || character == '@')
        || !(host.eq_ignore_ascii_case("usekudu.com")
            || host.to_ascii_lowercase().ends_with(".usekudu.com"))
        || config.ws.port == 0
        || config.ws.key.is_empty()
        || config.ws.key.len() > 200
        || config.ws.key.chars().any(char::is_control)
    {
        return Err("Kudu Cloud WebSocket 参数无效或主机名不受信任。".to_owned());
    }
    if !config.ws.tls {
        return Err(
            "Kudu Cloud 返回了明文 WebSocket 配置。为保护 API 密钥和设备会话，本机已拒绝连接。"
                .to_owned(),
        );
    }
    Ok(())
}

fn is_trusted_https_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    url.scheme() == "https"
        && url.port_or_known_default() == Some(443)
        && (host == "usekudu.com" || host.ends_with(".usekudu.com"))
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

fn append_api_path(base: &str, suffix: &str) -> Result<Url, String> {
    let mut url = Url::parse(base).map_err(|_| "Kudu Cloud API 地址无效。".to_owned())?;
    let base_path = url.path().trim_end_matches('/');
    url.set_path(&format!("{base_path}{suffix}"));
    url.set_query(None);
    Ok(url)
}

fn encode_path_segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

pub(crate) struct HttpResponse {
    pub(crate) status: u32,
    pub(crate) body: Vec<u8>,
    pub(crate) location: Option<String>,
}

struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub(crate) fn request_http(
    url: &Url,
    method: &str,
    extra_headers: &str,
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    if !is_trusted_https_url(url) {
        return Err("Kudu Cloud HTTPS 请求目标不受信任。".to_owned());
    }
    request_http_inner(
        url,
        method,
        extra_headers,
        body,
        30,
        MAX_HTTP_RESPONSE_BYTES,
    )
}

pub(crate) fn request_threat_blacklist_http(
    url: &Url,
    timeout_seconds: u64,
) -> Result<super::kudu_threat_monitor::ThreatHttpResponse, String> {
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("黑名单下载 URL 无效。".to_owned());
    }
    let response = request_http_inner(
        url,
        "GET",
        "Accept: application/json\r\n",
        None,
        timeout_seconds,
        app_core::kudu_threat_monitor::MAX_BLACKLIST_BYTES,
    )?;
    Ok(super::kudu_threat_monitor::ThreatHttpResponse {
        status: response.status,
        body: response.body,
        location: response.location,
    })
}

fn request_http_inner(
    url: &Url,
    method: &str,
    extra_headers: &str,
    body: Option<&[u8]>,
    timeout_seconds: u64,
    response_limit: usize,
) -> Result<HttpResponse, String> {
    let host = url
        .host_str()
        .ok_or_else(|| "HTTP 主机名缺失。".to_owned())?;
    let path = format!(
        "{}{}",
        url.path(),
        url.query()
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    );
    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let agent = wide("AntiDefender/1.0 Kudu/3.8.0");
    let host_wide = wide(host);
    let path_wide = wide(&path);
    let method_wide = wide(method);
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
        return Err(format!(
            "启动 HTTPS 会话失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    ensure_winhttp(
        unsafe {
            WinHttpSetTimeouts(
                session.0,
                15_000,
                15_000,
                15_000,
                timeout_seconds.saturating_mul(1000).min(u32::MAX as u64) as i32,
            )
        },
        "设置 HTTP 请求超时失败",
    )?;
    let connect = WinHttpHandle(unsafe {
        WinHttpConnect(
            session.0,
            PCWSTR(host_wide.as_ptr()),
            url.port_or_known_default().unwrap_or(443),
            0,
        )
    });
    if connect.0.is_null() {
        return Err(format!(
            "连接 HTTP 主机失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            PCWSTR(method_wide.as_ptr()),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR(version.as_ptr()),
            PCWSTR(empty.as_ptr()),
            std::ptr::null(),
            if url.scheme() == "https" {
                WINHTTP_FLAG_SECURE
            } else {
                windows::Win32::Networking::WinHttp::WINHTTP_OPEN_REQUEST_FLAGS(0)
            },
        )
    });
    if request.0.is_null() {
        return Err(format!(
            "创建 HTTP 请求失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let no_redirects = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
    if !unsafe {
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&no_redirects),
        )
    }
    .as_bool()
    {
        return Err(format!(
            "禁用 HTTP 重定向失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let headers = wide(extra_headers);
    let body_ptr = body.map_or(std::ptr::null(), |body| body.as_ptr().cast::<c_void>());
    let body_length = body.map_or(0, |body| body.len() as u32);
    ensure_winhttp(
        unsafe {
            WinHttpSendRequest(
                request.0,
                Some(&headers[..headers.len() - 1]),
                Some(body_ptr),
                body_length,
                body_length,
                0,
            )
        },
        "发送 HTTP 请求失败",
    )?;
    ensure_winhttp(
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) },
        "接收 HTTP 响应失败",
    )?;
    let status = query_status(request.0)?;
    let location = query_string_header(request.0, WINHTTP_QUERY_LOCATION).ok();
    let started = Instant::now();
    let mut bytes = Vec::new();
    loop {
        if started.elapsed() > Duration::from_secs(timeout_seconds) {
            return Err("HTTP 响应读取超时。".to_owned());
        }
        let mut available = 0u32;
        ensure_winhttp(
            unsafe { WinHttpQueryDataAvailable(request.0, &mut available) },
            "读取 HTTP 响应长度失败",
        )?;
        if available == 0 {
            break;
        }
        if bytes.len().saturating_add(available as usize) > response_limit {
            return Err("HTTP 响应超过大小上限。".to_owned());
        }
        let mut chunk = vec![0u8; available as usize];
        let mut read = 0u32;
        ensure_winhttp(
            unsafe {
                WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast::<c_void>(),
                    available,
                    &mut read,
                )
            },
            "读取 HTTP 响应失败",
        )?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(HttpResponse {
        status,
        body: bytes,
        location,
    })
}

fn query_string_header(handle: *mut c_void, header: u32) -> Result<String, String> {
    let mut length = 0u32;
    unsafe {
        let _ = WinHttpQueryHeaders(
            handle,
            header,
            PCWSTR::null(),
            None,
            &mut length,
            std::ptr::null_mut(),
        );
    }
    if length == 0 {
        return Err("HTTP 响应头不存在。".to_owned());
    }
    let mut value = vec![0u16; length as usize / 2 + 1];
    ensure_winhttp(
        unsafe {
            WinHttpQueryHeaders(
                handle,
                header,
                PCWSTR::null(),
                Some(value.as_mut_ptr().cast()),
                &mut length,
                std::ptr::null_mut(),
            )
        },
        "读取 HTTP 响应头失败",
    )?;
    Ok(String::from_utf16_lossy(&value)
        .trim_matches('\0')
        .trim()
        .to_owned())
}

fn query_status(handle: *mut c_void) -> Result<u32, String> {
    let mut status = 0u32;
    let mut length = std::mem::size_of::<u32>() as u32;
    ensure_winhttp(
        unsafe {
            WinHttpQueryHeaders(
                handle,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&mut status as *mut u32).cast()),
                &mut length,
                std::ptr::null_mut(),
            )
        },
        "读取 Kudu Cloud HTTP 状态失败",
    )?;
    Ok(status)
}

fn ensure_winhttp(result: windows::Win32::Foundation::BOOL, message: &str) -> Result<(), String> {
    if result.as_bool() {
        Ok(())
    } else {
        Err(format!("{message}：{}", windows::core::Error::from_win32()))
    }
}

fn cloud_http_error(status: u32, body: &[u8]) -> String {
    let server_message = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .or_else(|| value.get("message"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .filter(|message| !message.is_empty())
        .map(|message| message.chars().take(200).collect::<String>());
    server_message
        .map(|message| format!("{message} (HTTP {status})"))
        .unwrap_or_else(|| match status {
            401 => "Kudu Cloud API 密钥无效或已失效（HTTP 401）。".to_owned(),
            402 => "Kudu Cloud 需要有效订阅（HTTP 402）。".to_owned(),
            403 => "Kudu Cloud 拒绝了此设备授权（HTTP 403）。".to_owned(),
            _ => format!("Kudu Cloud 请求失败（HTTP {status}）。"),
        })
}

fn is_terminal_cloud_error(error: &str) -> bool {
    [401, 402, 403]
        .iter()
        .any(|status| error.contains(&format!("HTTP {status}")))
        || error.contains("明文 WebSocket")
        || error.contains("未启用 TLS")
}

fn discover_auth(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    socket_id: &str,
    channel_name: &str,
) -> Result<Value, String> {
    validate_cloud_api_key(api_key)?;
    let mut body = form_urlencoded::Serializer::new(String::new());
    body.append_pair("socket_id", socket_id);
    body.append_pair("channel_name", channel_name);
    let body = body.finish();
    let endpoint =
        Url::parse(&config.broadcasting).map_err(|_| "Kudu Cloud 广播授权地址无效。".to_owned())?;
    let bytes = body.as_bytes();
    let response = request_http(
        &endpoint,
        "POST",
        &format!(
            "Authorization: Bearer {api_key}\r\nX-Device-Id: {device_id}\r\nAccept: application/json\r\nContent-Type: application/x-www-form-urlencoded\r\n"
        ),
        Some(bytes),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(cloud_http_error(response.status, &response.body));
    }
    serde_json::from_slice(&response.body)
        .map_err(|error| format!("Kudu Cloud 广播授权响应无效：{error}"))
}

fn receive_private_channel(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    stop: &AtomicBool,
    shared: Arc<SharedState>,
    settings: Arc<dyn KuduSettingsProvider>,
) -> Result<(), String> {
    let (_session, _connection, _request, socket) = open_pusher_socket(config)?;
    let channel_name = format!("private-device.{device_id}");
    let deadline = Instant::now() + Duration::from_secs(35);
    let mut subscribed = false;
    let mut sent_subscribe = false;
    let mut threat_worker: Option<ThreatMonitorWorker> = None;
    let mut telemetry_worker: Option<TelemetryWorker> = None;
    let mut processed_threat_commands = HashMap::<String, Instant>::new();
    loop {
        if stop.load(Ordering::Acquire) {
            let _ = unsafe { WinHttpWebSocketClose(socket.0, 1000, None, 0) };
            return Ok(());
        }
        if shared
            .telemetry_reconnect_requested
            .swap(false, Ordering::AcqRel)
        {
            return Err("Kudu Cloud 遥测连续 5 分钟未成功，正在重新连接。".to_owned());
        }
        if Instant::now() > deadline && !subscribed {
            return Err("等待 Kudu Cloud 私有频道订阅确认超时。".to_owned());
        }
        let message = match receive_ws_message(socket.0)? {
            Some(message) => message,
            None => return Err("Kudu Cloud WebSocket 已关闭。".to_owned()),
        };
        let parsed: Value = serde_json::from_slice(&message)
            .map_err(|error| format!("Kudu Cloud Pusher 消息不是有效 JSON：{error}"))?;
        match classify_pusher_event(&parsed, &channel_name) {
            KuduCloudPusherEvent::ConnectionEstablished { socket_id } => {
                if sent_subscribe {
                    continue;
                }
                let auth = discover_auth(config, api_key, device_id, &socket_id, &channel_name)?;
                let auth_token = auth
                    .get("auth")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty() && value.len() <= 4096)
                    .ok_or_else(|| "Kudu Cloud 广播授权响应缺少有效 auth 字段。".to_owned())?;
                let subscribe = json!({
                    "event": "pusher:subscribe",
                    "data": {"auth": auth_token, "channel": channel_name}
                });
                send_ws_json(socket.0, &subscribe)?;
                sent_subscribe = true;
            }
            KuduCloudPusherEvent::SubscriptionSucceeded if sent_subscribe => {
                subscribed = true;
                shared
                    .telemetry_reconnect_requested
                    .store(false, Ordering::Release);
                shared
                    .last_telemetry_success_ms
                    .store(unix_milliseconds(), Ordering::Release);
                set_shared_status(
                    &shared,
                    KuduCloudStatus {
                        state: KuduCloudConnectionState::Connected,
                        device_id: Some(device_id.to_owned()),
                        has_saved_key: true,
                        linked_at: Some(current_utc_label()),
                        error: None,
                    },
                );
                if threat_worker.is_none() {
                    let provider: Arc<dyn super::ThreatMonitorProvider> =
                        Arc::new(super::WindowsKuduThreatMonitorProvider);
                    threat_worker = Some(start_threat_monitor_worker(
                        Arc::clone(&settings),
                        Arc::clone(&provider),
                        config.clone(),
                        api_key.to_owned(),
                        device_id.to_owned(),
                        Arc::clone(&shared),
                    ));
                }
                if telemetry_worker.is_none() {
                    telemetry_worker = Some(start_telemetry_worker(
                        Arc::clone(&settings),
                        config.clone(),
                        api_key.to_owned(),
                        device_id.to_owned(),
                        Arc::clone(&shared),
                    ));
                }
            }
            KuduCloudPusherEvent::SubscriptionRejected => {
                return Err("Kudu Cloud 私有频道授权失败。".to_owned());
            }
            KuduCloudPusherEvent::Ping(data) => {
                let pong = json!({"event":"pusher:pong","data":data.unwrap_or(Value::Null)});
                send_ws_json(socket.0, &pong)?;
            }
            KuduCloudPusherEvent::Closed => return Err("Kudu Cloud Pusher 关闭了连接。".to_owned()),
            KuduCloudPusherEvent::ThreatCommand(command) if subscribed => {
                let request_id = match &command {
                    ThreatMonitorCommand::UpdateBlacklist { request_id, .. }
                    | ThreatMonitorCommand::GetStatus { request_id } => request_id,
                };
                let now = Instant::now();
                processed_threat_commands.retain(|_, inserted| {
                    now.duration_since(*inserted) < Duration::from_secs(10 * 60)
                });
                if processed_threat_commands.contains_key(request_id) {
                    continue;
                }
                if processed_threat_commands.len() >= 200 {
                    if let Some(oldest) = processed_threat_commands
                        .iter()
                        .min_by_key(|(_, inserted)| **inserted)
                        .map(|(id, _)| id.clone())
                    {
                        processed_threat_commands.remove(&oldest);
                    }
                }
                processed_threat_commands.insert(request_id.clone(), now);
                let settings = Arc::clone(&settings);
                let shared = Arc::clone(&shared);
                let config = config.clone();
                let api_key = api_key.to_owned();
                let device_id = device_id.to_owned();
                let provider: Arc<dyn super::ThreatMonitorProvider> =
                    Arc::new(super::WindowsKuduThreatMonitorProvider);
                thread::spawn(move || {
                    handle_threat_command(
                        command,
                        &config,
                        &api_key,
                        &device_id,
                        settings.as_ref(),
                        provider.as_ref(),
                        &shared,
                    );
                });
            }
            KuduCloudPusherEvent::ThreatCommand(_) => continue,
            KuduCloudPusherEvent::SubscriptionSucceeded | KuduCloudPusherEvent::Ignore => {
                // All other application events remain ignored; this worker admits only the two
                // explicitly classified threat-monitor commands above.
            }
        }
        if subscribed && stop.load(Ordering::Acquire) {
            return Ok(());
        }
    }
}

struct TelemetryWorker {
    stop: Arc<AtomicBool>,
}

impl Drop for TelemetryWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn start_telemetry_worker(
    settings: Arc<dyn KuduSettingsProvider>,
    config: ConnectConfig,
    api_key: String,
    device_id: String,
    shared: Arc<SharedState>,
) -> TelemetryWorker {
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let watchdog_stop = Arc::clone(&stop);
    let watchdog_shared = Arc::clone(&shared);
    thread::spawn(move || {
        while !wait_or_stop(&watchdog_stop, Duration::from_secs(60)) {
            let now_ms = unix_milliseconds();
            let last_success_ms = watchdog_shared
                .last_telemetry_success_ms
                .load(Ordering::Acquire);
            if telemetry_watchdog_expired(now_ms, last_success_ms) {
                watchdog_shared
                    .telemetry_reconnect_requested
                    .store(true, Ordering::Release);
                let stale_seconds = now_ms.saturating_sub(last_success_ms) / 1000;
                record_cloud_log(
                    "ERROR",
                    &format!(
                        "Watchdog: no successful telemetry for {stale_seconds}s — forcing reconnect"
                    ),
                );
                break;
            }
        }
    });
    thread::spawn(move || {
        let mut provider = WindowsKuduTelemetryProvider::new();
        let mut schedule = TelemetrySchedule::default();
        let mut tick = 0u64;
        while !worker_stop.load(Ordering::Acquire) {
            let preferences = match telemetry_preferences(settings.as_ref()) {
                Ok(preferences) => preferences,
                Err(_) => {
                    if wait_or_stop(&worker_stop, Duration::from_secs(60)) {
                        break;
                    }
                    continue;
                }
            };
            if let Some(delay) = schedule.delay_before_send(preferences.interval_seconds) {
                if wait_or_stop(&worker_stop, delay) {
                    break;
                }
            }
            tick = tick.saturating_add(1);
            let threat_snapshot = if preferences.share_threat_monitor
                && shared.threat_monitor_enabled.load(Ordering::Acquire)
            {
                shared
                    .threat_engine
                    .lock()
                    .ok()
                    .and_then(|engine| engine.snapshot())
            } else {
                None
            };
            let settings_for_send = Arc::clone(&settings);
            let result = assemble_and_send_telemetry(
                &mut provider,
                &preferences,
                tick,
                threat_snapshot,
                |mut payload| {
                    let latest = telemetry_preferences(settings_for_send.as_ref())?;
                    let threat_was_included =
                        apply_latest_capability_preferences(&mut payload, &latest);
                    post_telemetry(&config, &api_key, &device_id, payload)?;
                    Ok(threat_was_included)
                },
                |sent| clear_sent_threats_if_unchanged(&shared, sent),
            );
            match result {
                Ok(summary) => {
                    shared
                        .last_telemetry_success_ms
                        .store(unix_milliseconds(), Ordering::Release);
                    record_cloud_log(
                        "DEBUG",
                        &format!(
                            "Telemetry sent (tick {tick}, cpu={:.1}%, mem={:.1}%)",
                            summary.cpu_percent, summary.memory_percent
                        ),
                    );
                }
                Err(error) => {
                    record_cloud_log("ERROR", &format!("Telemetry failed: {error}"));
                }
            }
        }
    });
    TelemetryWorker { stop }
}

fn telemetry_preferences(
    settings: &dyn KuduSettingsProvider,
) -> Result<TelemetryPreferences, String> {
    let config = settings.read_config()?;
    let resolved = resolve_settings(config)?;
    Ok(TelemetryPreferences::from_resolved_settings(&resolved))
}

fn post_telemetry(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    payload: Value,
) -> Result<(), String> {
    let endpoint = append_api_path(
        &config.api,
        &format!("/devices/{}/telemetry", encode_path_segment(device_id)),
    )?;
    let body = serde_json::to_vec(&payload)
        .map_err(|error| format!("序列化 Kudu Cloud 遥测失败：{error}"))?;
    let response = request_http(
        &endpoint,
        "POST",
        &format!(
            "Authorization: Bearer {api_key}\r\nAccept: application/json\r\nContent-Type: application/json\r\n"
        ),
        Some(&body),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(cloud_http_error(response.status, &response.body));
    }
    Ok(())
}

fn clear_sent_threats_if_unchanged(shared: &SharedState, sent: &ThreatSnapshot) {
    if let Ok(mut engine) = shared.threat_engine.lock() {
        let current = engine.snapshot().unwrap_or_default();
        if current.flagged_connections == sent.flagged_connections
            && current.flagged_dns == sent.flagged_dns
        {
            engine.clear_accumulated();
        }
    }
}

struct ThreatMonitorWorker {
    stop: Arc<AtomicBool>,
    shared: Arc<SharedState>,
}

impl Drop for ThreatMonitorWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.shared
            .threat_monitor_enabled
            .store(false, Ordering::Release);
        if let Ok(mut engine) = self.shared.threat_engine.lock() {
            engine.stop();
        }
        if let Ok(mut limiter) = self.shared.threat_alert_limiter.lock() {
            limiter.clear_pending();
        }
        if let Ok(mut notification) = self.shared.threat_notification.lock() {
            *notification = None;
        }
    }
}

fn start_threat_monitor_worker(
    settings: Arc<dyn KuduSettingsProvider>,
    provider: Arc<dyn super::ThreatMonitorProvider>,
    config: ConnectConfig,
    api_key: String,
    device_id: String,
    shared: Arc<SharedState>,
) -> ThreatMonitorWorker {
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let worker_shared = Arc::clone(&shared);
    thread::spawn(move || {
        let shared = worker_shared;
        let directory = match super::kudu_user_data_directory() {
            Ok(directory) => directory,
            Err(_) => return,
        };
        let store = super::ThreatBlacklistStore::new(directory);
        let mut initial_fetch_attempted = false;
        let mut loaded_generation = u64::MAX;
        let mut next_connection_scan = Instant::now();
        let mut next_dns_scan = Instant::now();
        let mut was_enabled = false;
        while !worker_stop.load(Ordering::Acquire) {
            let (share_enabled, show_notifications) = threat_preferences(settings.as_ref());
            if !show_notifications {
                if let Ok(mut message) = shared.threat_notification.lock() {
                    *message = None;
                }
            }
            if !share_enabled {
                if was_enabled {
                    if let Ok(mut engine) = shared.threat_engine.lock() {
                        engine.stop();
                    }
                    shared
                        .threat_monitor_enabled
                        .store(false, Ordering::Release);
                    if let Ok(mut limiter) = shared.threat_alert_limiter.lock() {
                        limiter.clear_pending();
                    }
                    if let Ok(mut message) = shared.threat_notification.lock() {
                        *message = None;
                    }
                }
                loaded_generation = u64::MAX;
                was_enabled = false;
                if wait_or_stop(&worker_stop, Duration::from_millis(500)) {
                    break;
                }
                continue;
            }

            was_enabled = true;
            let generation = shared.blacklist_generation.load(Ordering::Acquire);
            if generation != loaded_generation {
                let mut blacklist = store.load().ok().flatten();
                if blacklist.is_none() && !initial_fetch_attempted {
                    initial_fetch_attempted = true;
                    blacklist = fetch_initial_blacklist(
                        &config,
                        &api_key,
                        &device_id,
                        provider.as_ref(),
                        &store,
                    );
                }
                if let Ok(mut engine) = shared.threat_engine.lock() {
                    if let Some(blacklist) = blacklist {
                        engine.set_blacklist(blacklist);
                        shared.threat_monitor_enabled.store(true, Ordering::Release);
                        next_connection_scan = Instant::now();
                        next_dns_scan = Instant::now();
                    } else {
                        engine.reset();
                        shared
                            .threat_monitor_enabled
                            .store(false, Ordering::Release);
                    }
                }
                loaded_generation = generation;
            }

            if shared.threat_monitor_enabled.load(Ordering::Acquire) {
                let now = Instant::now();
                if now >= next_connection_scan {
                    next_connection_scan += Duration::from_secs(30);
                    if !threat_preferences(settings.as_ref()).0 {
                        continue;
                    }
                    let connections = provider.established_connections();
                    if worker_stop.load(Ordering::Acquire)
                        || !threat_preferences(settings.as_ref()).0
                    {
                        continue;
                    }
                    let timestamp = current_utc_label();
                    let new_connections = shared
                        .threat_engine
                        .lock()
                        .map(|mut engine| {
                            engine.scan_connections(
                                &connections,
                                &[],
                                false,
                                unix_milliseconds(),
                                &timestamp,
                            )
                        })
                        .unwrap_or_default();
                    while next_connection_scan <= Instant::now() {
                        next_connection_scan += Duration::from_secs(30);
                    }
                    if !new_connections.is_empty() {
                        let snapshot = new_threat_snapshot(&shared, new_connections, Vec::new());
                        on_new_threats(
                            &snapshot,
                            &config,
                            &api_key,
                            &device_id,
                            Arc::clone(&shared),
                            Arc::clone(&settings),
                        );
                    }
                }
                if now >= next_dns_scan {
                    next_dns_scan += Duration::from_secs(60);
                    if !threat_preferences(settings.as_ref()).0 {
                        continue;
                    }
                    let entries = provider.dns_cache_entries();
                    if worker_stop.load(Ordering::Acquire)
                        || !threat_preferences(settings.as_ref()).0
                    {
                        continue;
                    }
                    let timestamp = current_utc_label();
                    let new_dns = shared
                        .threat_engine
                        .lock()
                        .map(|mut engine| {
                            engine.scan_dns(&entries, unix_milliseconds(), &timestamp)
                        })
                        .unwrap_or_default();
                    while next_dns_scan <= Instant::now() {
                        next_dns_scan += Duration::from_secs(60);
                    }
                    if !new_dns.is_empty() {
                        let snapshot = new_threat_snapshot(&shared, Vec::new(), new_dns);
                        on_new_threats(
                            &snapshot,
                            &config,
                            &api_key,
                            &device_id,
                            Arc::clone(&shared),
                            Arc::clone(&settings),
                        );
                    }
                }
                if threat_preferences(settings.as_ref()).0
                    && shared.threat_monitor_enabled.load(Ordering::Acquire)
                {
                    if let Some(snapshot) = shared
                        .threat_alert_limiter
                        .lock()
                        .ok()
                        .and_then(|mut limiter| limiter.flush_ready(unix_milliseconds()))
                    {
                        spawn_threat_alert_post(
                            &config,
                            &api_key,
                            &device_id,
                            &snapshot,
                            Arc::clone(&settings),
                            Arc::clone(&shared),
                        );
                    }
                }
            }
            if wait_or_stop(&worker_stop, Duration::from_millis(250)) {
                break;
            }
        }
        shared
            .threat_monitor_enabled
            .store(false, Ordering::Release);
        if let Ok(mut engine) = shared.threat_engine.lock() {
            engine.stop();
        }
        if let Ok(mut limiter) = shared.threat_alert_limiter.lock() {
            limiter.clear_pending();
        };
    });
    ThreatMonitorWorker { stop, shared }
}

fn threat_preferences(settings: &dyn KuduSettingsProvider) -> (bool, bool) {
    let config = match settings.read_config() {
        Ok(config) => config,
        Err(_) => return (false, false),
    };
    let Ok(resolved) = resolve_settings(config) else {
        return (false, false);
    };
    let cloud = resolved.get("cloud");
    let share = cloud
        .and_then(|cloud| cloud.get("shareThreatMonitor"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let notifications = resolved
        .get("showThreatNotifications")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (share, notifications)
}

fn fetch_initial_blacklist(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    provider: &dyn super::ThreatMonitorProvider,
    store: &super::ThreatBlacklistStore,
) -> Option<app_core::kudu_threat_monitor::ThreatBlacklist> {
    let endpoint = append_api_path(
        &config.api,
        &format!(
            "/devices/{}/threat-blacklist-url",
            encode_path_segment(device_id)
        ),
    )
    .ok()?;
    let response = request_http(
        &endpoint,
        "GET",
        &format!("Authorization: Bearer {api_key}\r\nAccept: application/json\r\n"),
        None,
    )
    .ok()?;
    if !(200..300).contains(&response.status) {
        return None;
    }
    let payload: Value = serde_json::from_slice(&response.body).ok()?;
    let url = payload.get("url")?.as_str()?;
    super::download_and_update_blacklist(url, provider, store)
        .ok()
        .map(|stats| stats.blacklist)
}

fn new_threat_snapshot(
    shared: &SharedState,
    connections: Vec<app_core::kudu_threat_monitor::FlaggedConnection>,
    dns: Vec<app_core::kudu_threat_monitor::FlaggedDnsEntry>,
) -> ThreatSnapshot {
    let accumulated = shared
        .threat_engine
        .lock()
        .ok()
        .and_then(|engine| engine.snapshot())
        .unwrap_or_default();
    ThreatSnapshot {
        flagged_connections: connections,
        flagged_dns: dns,
        blacklist_version: accumulated.blacklist_version,
        last_connection_scan_at: accumulated.last_connection_scan_at,
        last_dns_scan_at: accumulated.last_dns_scan_at,
    }
}

fn on_new_threats(
    snapshot: &ThreatSnapshot,
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    shared: Arc<SharedState>,
    settings: Arc<dyn KuduSettingsProvider>,
) {
    let (share_enabled, show_notifications) = threat_preferences(settings.as_ref());
    if !share_enabled {
        disable_threat_monitor(&shared);
        return;
    }
    if show_notifications && !std::env::args().any(|argument| argument == "--daemon") {
        let connection_count = snapshot.flagged_connections.len();
        let dns_count = snapshot.flagged_dns.len();
        let detected_at = snapshot
            .flagged_connections
            .last()
            .map(|item| item.detected_at.as_str())
            .or_else(|| {
                snapshot
                    .flagged_dns
                    .last()
                    .map(|item| item.detected_at.as_str())
            })
            .unwrap_or_default();
        let message = format!(
            "{detected_at}：检测到 {connection_count} 个可疑连接和 {dns_count} 个可疑 DNS 条目。"
        );
        if let Ok(mut latest) = shared.threat_notification.lock() {
            *latest = Some(message);
        }
    }
    if !shared.threat_monitor_enabled.load(Ordering::Acquire) {
        return;
    }
    let connected = shared
        .status
        .lock()
        .map(|status| status.state == KuduCloudConnectionState::Connected)
        .unwrap_or(false);
    if !connected {
        return;
    }
    let queued = shared
        .threat_alert_limiter
        .lock()
        .ok()
        .and_then(|mut limiter| limiter.enqueue(snapshot, unix_milliseconds()));
    if let Some(queued) = queued {
        spawn_threat_alert_post(config, api_key, device_id, &queued, settings, shared);
    }
}

fn spawn_threat_alert_post(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    snapshot: &ThreatSnapshot,
    settings: Arc<dyn KuduSettingsProvider>,
    shared: Arc<SharedState>,
) {
    let config = config.clone();
    let api_key = api_key.to_owned();
    let device_id = device_id.to_owned();
    let snapshot = snapshot.clone();
    thread::spawn(move || {
        let _ = post_threat_alert(
            &config,
            &api_key,
            &device_id,
            &snapshot,
            settings.as_ref(),
            &shared,
        );
    });
}

fn disable_threat_monitor(shared: &SharedState) {
    shared
        .threat_monitor_enabled
        .store(false, Ordering::Release);
    if let Ok(mut engine) = shared.threat_engine.lock() {
        engine.stop();
    }
    if let Ok(mut limiter) = shared.threat_alert_limiter.lock() {
        limiter.clear_pending();
    }
    if let Ok(mut notification) = shared.threat_notification.lock() {
        *notification = None;
    }
}

fn post_threat_alert(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    snapshot: &ThreatSnapshot,
    settings: &dyn KuduSettingsProvider,
    shared: &SharedState,
) -> Result<(), String> {
    if !threat_preferences(settings).0 || !shared.threat_monitor_enabled.load(Ordering::Acquire) {
        return Ok(());
    }
    if !shared
        .status
        .lock()
        .map(|status| status.state == KuduCloudConnectionState::Connected)
        .unwrap_or(false)
    {
        return Ok(());
    }
    let endpoint = append_api_path(
        &config.api,
        &format!("/devices/{}/threat-alert", encode_path_segment(device_id)),
    )?;
    dispatch_threat_alert(snapshot, unix_milliseconds(), |payload| {
        let body =
            serde_json::to_vec(&payload).map_err(|error| format!("序列化威胁告警失败：{error}"))?;
        let response = request_http(
            &endpoint,
            "POST",
            &format!(
                "Authorization: Bearer {api_key}\r\nAccept: application/json\r\nContent-Type: application/json\r\n"
            ),
            Some(&body),
        )?;
        if !(200..300).contains(&response.status) {
            return Err(cloud_http_error(response.status, &response.body));
        }
        Ok(())
    })
}

fn dispatch_threat_alert<Send>(
    snapshot: &ThreatSnapshot,
    timestamp: u64,
    send: Send,
) -> Result<(), String>
where
    Send: FnOnce(Value) -> Result<(), String>,
{
    send(json!({ "timestamp": timestamp, "snapshot": snapshot }))
}

fn handle_threat_command(
    command: ThreatMonitorCommand,
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    settings: &dyn KuduSettingsProvider,
    provider: &dyn super::ThreatMonitorProvider,
    shared: &SharedState,
) {
    match command {
        ThreatMonitorCommand::UpdateBlacklist { request_id, url } => {
            let result = super::kudu_user_data_directory()
                .map(super::ThreatBlacklistStore::new)
                .and_then(|store| {
                    super::download_and_update_blacklist(&url, provider, &store)
                        .map(|stats| (store, stats))
                });
            match result {
                Ok((_store, stats)) => {
                    if let Ok(mut engine) = shared.threat_engine.lock() {
                        engine.set_blacklist(stats.blacklist);
                    }
                    shared.blacklist_generation.fetch_add(1, Ordering::AcqRel);
                    if let Ok(mut notification) = shared.threat_notification.lock() {
                        *notification = None;
                    }
                    let _ = post_command_result(
                        config,
                        api_key,
                        device_id,
                        &request_id,
                        true,
                        Some(
                            json!({ "domains": stats.domains, "ips": stats.ips, "cidrs": stats.cidrs }),
                        ),
                        None,
                    );
                }
                Err(error) => {
                    let _ = post_command_result(
                        config,
                        api_key,
                        device_id,
                        &request_id,
                        false,
                        None,
                        Some(&error),
                    );
                }
            }
        }
        ThreatMonitorCommand::GetStatus { request_id } => {
            let data = threat_status_result_data(settings, shared);
            let _ = post_command_result(
                config,
                api_key,
                device_id,
                &request_id,
                true,
                Some(data),
                None,
            );
        }
    }
}

fn threat_status_result_data(settings: &dyn KuduSettingsProvider, shared: &SharedState) -> Value {
    let (share_enabled, _) = threat_preferences(settings);
    let connected = shared
        .status
        .lock()
        .map(|status| status.state == KuduCloudConnectionState::Connected)
        .unwrap_or(false);
    let active =
        share_enabled && connected && shared.threat_monitor_enabled.load(Ordering::Acquire);
    let snapshot = active
        .then(|| {
            shared
                .threat_engine
                .lock()
                .ok()
                .and_then(|engine| engine.snapshot())
        })
        .flatten();
    match snapshot {
        Some(snapshot) => json!({
            "active": true,
            "flaggedConnections": snapshot.flagged_connections,
            "flaggedDns": snapshot.flagged_dns,
            "blacklistVersion": snapshot.blacklist_version,
            "lastConnectionScanAt": snapshot.last_connection_scan_at,
            "lastDnsScanAt": snapshot.last_dns_scan_at,
        }),
        None => json!({
            "active": false,
            "reason": if !share_enabled {
                "Sharing disabled"
            } else if !connected {
                "Cloud disconnected"
            } else {
                "No blacklist loaded"
            },
            "flaggedConnections": [],
            "flaggedDns": [],
            "blacklistVersion": null,
            "lastConnectionScanAt": null,
            "lastDnsScanAt": null,
        }),
    }
}

fn post_command_result(
    config: &ConnectConfig,
    api_key: &str,
    device_id: &str,
    request_id: &str,
    success: bool,
    data: Option<Value>,
    error: Option<&str>,
) -> Result<(), String> {
    let endpoint = append_api_path(
        &config.api,
        &format!("/devices/{}/command-result", encode_path_segment(device_id)),
    )?;
    let body = serde_json::to_vec(&json!({
        "requestId": request_id,
        "success": success,
        "data": data,
        "error": error.map(|value| value.chars().take(200).collect::<String>()),
    }))
    .map_err(|error| format!("序列化 Kudu Cloud 命令结果失败：{error}"))?;
    let response = request_http(
        &endpoint,
        "POST",
        &format!(
            "Authorization: Bearer {api_key}\r\nAccept: application/json\r\nContent-Type: application/json\r\n"
        ),
        Some(&body),
    )?;
    if !(200..300).contains(&response.status) {
        return Err(cloud_http_error(response.status, &response.body));
    }
    Ok(())
}

fn unix_milliseconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or_default()
}

fn record_cloud_log(level: &str, message: &str) {
    let Ok(user_data_directory) = super::kudu_user_data_directory() else {
        return;
    };
    let now_ms = unix_milliseconds();
    let timestamp = format!(
        "{}.{:03}Z",
        format_utc_timestamp(now_ms / 1000).trim_end_matches('Z'),
        now_ms % 1000
    );
    let _ = super::kudu_cloud_logging::append_cloud_log(
        &user_data_directory,
        &timestamp,
        level,
        message,
    );
}

fn open_pusher_socket(
    config: &ConnectConfig,
) -> Result<(WinHttpHandle, WinHttpHandle, WinHttpHandle, WinHttpHandle), String> {
    if !config.ws.tls {
        return Err(
            "Kudu Cloud WebSocket 未启用 TLS；为保护设备会话，拒绝建立明文连接。".to_owned(),
        );
    }
    let base = format!("wss://{}:{}/", config.ws.host, config.ws.port);
    let mut url = Url::parse(&base).map_err(|_| "Kudu Cloud WebSocket 地址无效。".to_owned())?;
    url.set_path(&format!("/app/{}", config.ws.key));
    url.query_pairs_mut()
        .append_pair("protocol", "7")
        .append_pair("client", "js")
        .append_pair("version", "8.4.0")
        .append_pair("flash", "false");
    let host = url
        .host_str()
        .ok_or_else(|| "Kudu Cloud WebSocket 主机名缺失。".to_owned())?;
    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    let agent = wide("AntiDefender/1.0 Kudu/3.8.0");
    let host_wide = wide(host);
    let path_wide = wide(&format!(
        "{}?{}",
        url.path(),
        url.query().unwrap_or_default()
    ));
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
        return Err(format!(
            "启动 Kudu Cloud WebSocket 会话失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    ensure_winhttp(
        unsafe { WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 45_000) },
        "设置 Kudu Cloud WebSocket 超时失败",
    )?;
    let connection = WinHttpHandle(unsafe {
        WinHttpConnect(session.0, PCWSTR(host_wide.as_ptr()), config.ws.port, 0)
    });
    if connection.0.is_null() {
        return Err(format!(
            "连接 Kudu Cloud WebSocket 主机失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connection.0,
            PCWSTR(get.as_ptr()),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR(version.as_ptr()),
            PCWSTR(empty.as_ptr()),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        return Err(format!(
            "创建 Kudu Cloud WebSocket 请求失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let upgraded_option =
        unsafe { WinHttpSetOption(Some(request.0), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None) };
    if !upgraded_option.as_bool() {
        return Err(format!(
            "启用 Kudu Cloud WebSocket 升级失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let headers = wide("Origin: https://cloud.usekudu.com\r\n");
    ensure_winhttp(
        unsafe {
            WinHttpSendRequest(
                request.0,
                Some(&headers[..headers.len() - 1]),
                None,
                0,
                0,
                0,
            )
        },
        "发起 Kudu Cloud WebSocket 握手失败",
    )?;
    ensure_winhttp(
        unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) },
        "接收 Kudu Cloud WebSocket 握手失败",
    )?;
    let status = query_status(request.0)?;
    if status != 101 {
        return Err(format!(
            "Kudu Cloud WebSocket 升级被拒绝（HTTP {status}）。"
        ));
    }
    let raw_socket = unsafe { WinHttpWebSocketCompleteUpgrade(request.0, 0) };
    if raw_socket.is_null() {
        return Err(format!(
            "Kudu Cloud WebSocket 升级失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    Ok((session, connection, request, WinHttpHandle(raw_socket)))
}

fn receive_ws_message(socket: *mut c_void) -> Result<Option<Vec<u8>>, String> {
    let mut message = Vec::new();
    loop {
        let mut chunk = vec![0u8; 64 * 1024];
        let mut read = 0u32;
        let mut kind = WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE;
        let result = unsafe {
            WinHttpWebSocketReceive(
                socket,
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len() as u32,
                &mut read,
                &mut kind,
            )
        };
        if result != 0 {
            return Err(format!(
                "读取 Kudu Cloud WebSocket 消息失败：{}",
                windows::core::Error::from_win32()
            ));
        }
        if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
            return Ok(None);
        }
        if kind != WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE
            && kind != WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE
        {
            return Err("Kudu Cloud WebSocket 返回了不支持的消息类型。".to_owned());
        }
        if message.len().saturating_add(read as usize) > MAX_WS_MESSAGE_BYTES {
            return Err("Kudu Cloud Pusher 消息超过 512 KiB 安全上限。".to_owned());
        }
        message.extend_from_slice(&chunk[..read as usize]);
        if kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
            return Ok(Some(message));
        }
    }
}

fn send_ws_json(socket: *mut c_void, message: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(message)
        .map_err(|error| format!("序列化 Kudu Cloud Pusher 消息失败：{error}"))?;
    let result = unsafe {
        WinHttpWebSocketSend(
            socket,
            WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
            Some(&bytes),
        )
    };
    if result != 0 {
        return Err(format!(
            "发送 Kudu Cloud Pusher 消息失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    Ok(())
}

fn current_utc_label() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| format_utc_timestamp(duration.as_secs()))
        .unwrap_or_else(|_| "当前会话".to_owned())
}

fn format_utc_timestamp(unix_seconds: u64) -> String {
    let days = (unix_seconds / 86_400) as i64;
    let day_seconds = unix_seconds % 86_400;
    let shifted_days = days + 719_468;
    let era = shifted_days / 146_097;
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let hour = day_seconds / 3_600;
    let minute = day_seconds % 3_600 / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn device_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|name| !name.is_empty() && name.len() <= 255)
        .unwrap_or_else(|| "Windows device".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        append_api_path, cloud_http_error, discover_and_register, discover_auth,
        dispatch_threat_alert, format_utc_timestamp, is_terminal_cloud_error, is_trusted_https_url,
        threat_preferences, threat_status_result_data, validate_connect_config, ConnectConfig,
        SharedState, WebSocketConfig, WindowsKuduCloudAgent,
    };
    use app_core::kudu_cloud::{KuduCloudConnectionState, KuduCloudCredentials, KuduCloudStatus};
    use app_core::kudu_config::KuduSettingsProvider;
    use app_core::kudu_threat_monitor::{DnsCacheEntry, ThreatBlacklist, ThreatMonitorEngine};
    use serde_json::Value;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};
    use url::Url;

    struct FixedCredentialsSettings(KuduCloudCredentials);

    impl KuduSettingsProvider for FixedCredentialsSettings {
        fn system_locale(&self) -> Option<String> {
            None
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(Some(serde_json::json!({})))
        }

        fn write_config(&self, _config: &Value) -> Result<(), String> {
            Ok(())
        }

        fn read_cloud_credentials(&self) -> Result<KuduCloudCredentials, String> {
            Ok(self.0.clone())
        }
    }

    struct FixedConfigSettings(Value);

    impl KuduSettingsProvider for FixedConfigSettings {
        fn system_locale(&self) -> Option<String> {
            None
        }
        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(Some(self.0.clone()))
        }
        fn write_config(&self, _config: &Value) -> Result<(), String> {
            Ok(())
        }
        fn read_cloud_credentials(&self) -> Result<KuduCloudCredentials, String> {
            Ok(KuduCloudCredentials {
                machine_id: "mock-device".to_owned(),
                api_key: None,
                api_key_error: None,
            })
        }
    }

    #[test]
    fn threat_monitor_settings_default_to_upstream_true_and_respect_saved_off_values() {
        let defaults = FixedConfigSettings(serde_json::json!({}));
        assert_eq!(threat_preferences(&defaults), (true, true));
        let disabled = FixedConfigSettings(serde_json::json!({
            "settings": {
                "cloud": { "shareThreatMonitor": false },
                "showThreatNotifications": false
            }
        }));
        assert_eq!(threat_preferences(&disabled), (false, false));
    }

    #[test]
    fn threat_status_payload_requires_enabled_sharing_active_monitor_and_cloud_connection() {
        let settings = FixedConfigSettings(serde_json::json!({}));
        let mut threat_engine = ThreatMonitorEngine::new(Some(ThreatBlacklist {
            version: "fixture".to_owned(),
            updated_at: "now".to_owned(),
            domains: vec!["bad.example".to_owned()],
            ips: vec![],
            cidrs: vec![],
        }));
        threat_engine.scan_dns(
            &[DnsCacheEntry {
                domain: "bad.example".to_owned(),
                resolved_address: None,
            }],
            1,
            "2026-10-26T00:00:00Z",
        );
        let shared = SharedState {
            status: Mutex::new(KuduCloudStatus::default()),
            worker_control: Mutex::new(None),
            threat_engine: Mutex::new(threat_engine),
            threat_alert_limiter: Mutex::new(Default::default()),
            threat_monitor_enabled: std::sync::atomic::AtomicBool::new(false),
            threat_notification: Mutex::new(None),
            blacklist_generation: std::sync::atomic::AtomicU64::new(0),
            last_telemetry_success_ms: std::sync::atomic::AtomicU64::new(0),
            telemetry_reconnect_requested: std::sync::atomic::AtomicBool::new(false),
        };

        let inactive = threat_status_result_data(&settings, &shared);
        assert_eq!(inactive["active"], false);
        assert!(inactive["flaggedDns"].as_array().unwrap().is_empty());

        shared.status.lock().unwrap().state = KuduCloudConnectionState::Connected;
        shared.threat_monitor_enabled.store(true, Ordering::Release);
        let active = threat_status_result_data(&settings, &shared);
        assert_eq!(active["active"], true);
        assert_eq!(active["flaggedDns"][0]["domain"], "bad.example");

        let settings_off = FixedConfigSettings(serde_json::json!({
            "settings": { "cloud": { "shareThreatMonitor": false } }
        }));
        let disabled = threat_status_result_data(&settings_off, &shared);
        assert_eq!(disabled["active"], false);
        assert!(disabled["flaggedDns"].as_array().unwrap().is_empty());
    }

    #[test]
    fn failed_threat_alert_post_keeps_local_accumulation_for_the_monitor_page() {
        let blacklist = ThreatBlacklist {
            version: "fixture".to_owned(),
            updated_at: "now".to_owned(),
            domains: vec!["bad.example".to_owned()],
            ips: vec![],
            cidrs: vec![],
        };
        let mut engine = ThreatMonitorEngine::new(Some(blacklist));
        engine.scan_dns(
            &[DnsCacheEntry {
                domain: "bad.example".to_owned(),
                resolved_address: None,
            }],
            1,
            "2026-10-26T00:00:00Z",
        );
        let snapshot = engine.snapshot().unwrap();
        let mut posted = None;
        let result = dispatch_threat_alert(&snapshot, 1234, |payload| {
            posted = Some(payload);
            Err("mock transport failure".to_owned())
        });
        assert!(result.is_err());
        assert_eq!(
            posted.unwrap()["snapshot"]["flaggedDns"][0]["domain"],
            "bad.example"
        );
        assert_eq!(engine.snapshot().unwrap().flagged_dns.len(), 1);
    }

    #[test]
    fn startup_and_reconnect_reject_malformed_saved_keys_without_network_work() {
        let settings = Arc::new(FixedCredentialsSettings(KuduCloudCredentials {
            machine_id: "machine-1".to_owned(),
            api_key: Some(format!("{}\r\nX-Test: injected", "x".repeat(10))),
            api_key_error: None,
        }));
        let agent = WindowsKuduCloudAgent::new(settings);

        assert!(agent.start_if_linked().unwrap_err().contains("控制字符"));
        let startup_status = agent.status();
        assert_eq!(startup_status.state, KuduCloudConnectionState::Error);
        assert!(!startup_status.has_saved_key);
        assert!(startup_status.error.is_some());

        assert!(agent.reconnect().unwrap_err().contains("控制字符"));
        let reconnect_status = agent.status();
        assert_eq!(reconnect_status.state, KuduCloudConnectionState::Error);
        assert!(!reconnect_status.has_saved_key);
        assert!(reconnect_status.error.is_some());
    }

    #[test]
    fn discovered_cloud_addresses_must_remain_on_trusted_https_domains() {
        assert!(is_trusted_https_url(
            &Url::parse("https://api.usekudu.com/api").unwrap()
        ));
        assert!(!is_trusted_https_url(
            &Url::parse("http://api.usekudu.com/api").unwrap()
        ));
        assert!(!is_trusted_https_url(
            &Url::parse("https://example.org/api").unwrap()
        ));
        let config = ConnectConfig {
            ws: WebSocketConfig {
                host: "ws.usekudu.com".to_owned(),
                port: 443,
                key: "pusher-key".to_owned(),
                tls: true,
            },
            api: "https://api.usekudu.com/api".to_owned(),
            broadcasting: "https://api.usekudu.com/broadcasting/auth".to_owned(),
        };
        assert!(validate_connect_config(&config).is_ok());
        let mut plaintext = config.clone();
        plaintext.ws.tls = false;
        assert!(validate_connect_config(&plaintext)
            .unwrap_err()
            .contains("明文 WebSocket"));
        let mut untrusted = config;
        untrusted.ws.host = "localhost".to_owned();
        assert!(validate_connect_config(&untrusted).is_err());
    }

    #[test]
    fn malformed_api_keys_are_rejected_before_any_cloud_request() {
        let key_with_header_injection = format!("{}\r\nX-Test: injected", "x".repeat(10));
        assert!(
            discover_and_register(&key_with_header_injection, "machine-1")
                .unwrap_err()
                .contains("控制字符")
        );

        let config = ConnectConfig {
            ws: WebSocketConfig {
                host: "ws.usekudu.com".to_owned(),
                port: 443,
                key: "pusher-key".to_owned(),
                tls: true,
            },
            api: "https://api.usekudu.com/api".to_owned(),
            broadcasting: "https://api.usekudu.com/broadcasting/auth".to_owned(),
        };
        assert!(discover_auth(
            &config,
            &"k".repeat(201),
            "machine-1",
            "1.2",
            "private-device.machine-1"
        )
        .unwrap_err()
        .contains("10 到 200"));
    }

    #[test]
    fn insecure_websocket_configuration_is_terminal_until_user_reconnects() {
        assert!(is_terminal_cloud_error(
            "Kudu Cloud 返回了明文 WebSocket 配置，本机拒绝连接。"
        ));
        assert!(is_terminal_cloud_error("Kudu Cloud WebSocket 未启用 TLS。"));
        assert!(!is_terminal_cloud_error("Kudu Cloud 请求暂时超时。"));
    }

    #[test]
    fn api_path_join_preserves_prefix_without_forwarding_query_parameters() {
        let url = append_api_path(
            "https://api.usekudu.com/v1/?old=secret",
            "/devices/a/register",
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://api.usekudu.com/v1/devices/a/register"
        );
    }

    #[test]
    fn terminal_http_errors_are_user_actionable_and_bounded() {
        assert!(
            cloud_http_error(402, br#"{"message":"Subscription required"}"#)
                .contains("Subscription required")
        );
        let huge = format!("{{\"error\":\"{}\"}}", "x".repeat(500));
        assert!(cloud_http_error(500, huge.as_bytes()).len() < 300);
    }

    #[test]
    fn cloud_connection_time_is_an_iso_utc_timestamp() {
        assert_eq!(format_utc_timestamp(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc_timestamp(1_798_761_600), "2027-01-01T00:00:00Z");
    }
}
