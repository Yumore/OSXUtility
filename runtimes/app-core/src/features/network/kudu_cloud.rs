use serde_json::Value;

pub const TELEMETRY_WATCHDOG_STALE_AFTER_MS: u64 = 5 * 60 * 1000;

pub fn telemetry_watchdog_expired(now_ms: u64, last_success_ms: u64) -> bool {
    last_success_ms != 0
        && now_ms.saturating_sub(last_success_ms) > TELEMETRY_WATCHDOG_STALE_AFTER_MS
}
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduCloudConnectionState {
    Dormant,
    Connecting,
    Connected,
    Disconnected,
    Error,
}

impl KuduCloudConnectionState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dormant => "未连接",
            Self::Connecting => "连接中",
            Self::Connected => "已连接",
            Self::Disconnected => "已断开",
            Self::Error => "连接失败",
        }
    }
}

impl fmt::Display for KuduCloudConnectionState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduCloudStatus {
    pub state: KuduCloudConnectionState,
    pub device_id: Option<String>,
    pub has_saved_key: bool,
    pub linked_at: Option<String>,
    pub error: Option<String>,
}

impl Default for KuduCloudStatus {
    fn default() -> Self {
        Self {
            state: KuduCloudConnectionState::Dormant,
            device_id: None,
            has_saved_key: false,
            linked_at: None,
            error: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduCloudCredentials {
    pub machine_id: String,
    pub api_key: Option<String>,
    /// A persisted key that failed validation is withheld from every request path but surfaced
    /// to the UI so the user can replace it.
    pub api_key_error: Option<String>,
}

pub fn validate_cloud_api_key(api_key: &str) -> Result<(), String> {
    // JavaScript's String.length (used by the fixed upstream IPC validation) counts UTF-16
    // code units, not UTF-8 bytes. Keep that boundary interoperable for non-ASCII input.
    if !(10..=200).contains(&api_key.encode_utf16().count())
        || api_key.chars().any(char::is_control)
    {
        return Err("API 密钥长度必须为 10 到 200 个字符，且不能包含控制字符。".to_owned());
    }
    Ok(())
}

/// Returns a persisted API key only after validating it again at the use boundary. The settings
/// store also validates while reading, but this protects other providers and future call paths.
pub fn validated_saved_cloud_api_key(
    credentials: &KuduCloudCredentials,
) -> Result<Option<&str>, String> {
    if let Some(error) = credentials.api_key_error.as_deref() {
        return Err(error.to_owned());
    }
    let Some(api_key) = credentials.api_key.as_deref() else {
        return Ok(None);
    };
    validate_cloud_api_key(api_key)?;
    Ok(Some(api_key))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KuduCloudPusherEvent {
    ConnectionEstablished { socket_id: String },
    SubscriptionSucceeded,
    SubscriptionRejected,
    Ping(Option<Value>),
    Closed,
    ThreatCommand(ThreatMonitorCommand),
    Ignore,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ThreatMonitorCommand {
    UpdateBlacklist { request_id: String, url: String },
    GetStatus { request_id: String },
}

/// Classifies Pusher controls and the two narrowly supported threat-monitor commands. All other
/// application events, including DevicePing and mutating remote commands, remain ignored.
pub fn classify_pusher_event(message: &Value, expected_channel: &str) -> KuduCloudPusherEvent {
    let Some(event) = message.get("event").and_then(Value::as_str) else {
        return KuduCloudPusherEvent::Ignore;
    };
    match event {
        "pusher:connection_established" => {
            let data = match message.get("data") {
                Some(Value::String(encoded)) => serde_json::from_str::<Value>(encoded).ok(),
                Some(value) => Some(value.clone()),
                None => None,
            };
            data.and_then(|data| {
                data.get("socket_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
            .filter(|socket_id| !socket_id.is_empty() && socket_id.len() <= 200)
            .map(|socket_id| KuduCloudPusherEvent::ConnectionEstablished { socket_id })
            .unwrap_or(KuduCloudPusherEvent::Ignore)
        }
        "pusher_internal:subscription_succeeded" | "pusher:subscription_succeeded"
            if message.get("channel").and_then(Value::as_str) == Some(expected_channel) =>
        {
            KuduCloudPusherEvent::SubscriptionSucceeded
        }
        "pusher_internal:subscription_error" | "pusher:subscription_error"
            if message.get("channel").and_then(Value::as_str) == Some(expected_channel) =>
        {
            KuduCloudPusherEvent::SubscriptionRejected
        }
        "pusher:ping" => KuduCloudPusherEvent::Ping(message.get("data").cloned()),
        "pusher:close" => KuduCloudPusherEvent::Closed,
        "DeviceCommand"
            if message.get("channel").and_then(Value::as_str) == Some(expected_channel) =>
        {
            classify_threat_command(message.get("data"))
                .map(KuduCloudPusherEvent::ThreatCommand)
                .unwrap_or(KuduCloudPusherEvent::Ignore)
        }
        _ => KuduCloudPusherEvent::Ignore,
    }
}

fn classify_threat_command(raw: Option<&Value>) -> Option<ThreatMonitorCommand> {
    let data = match raw {
        Some(Value::String(encoded)) => serde_json::from_str::<Value>(encoded).ok()?,
        Some(value) => value.clone(),
        None => return None,
    };
    let command = data.as_object()?;
    let request_id = command.get("requestId")?.as_str()?;
    if request_id.is_empty() || request_id.encode_utf16().count() > 200 {
        return None;
    }
    let request_id = request_id.to_owned();
    match command.get("type")?.as_str()? {
        "update-threat-blacklist" => {
            let url = command.get("url")?.as_str()?;
            (!url.is_empty() && url.encode_utf16().count() <= 2000).then(|| {
                ThreatMonitorCommand::UpdateBlacklist {
                    request_id,
                    url: url.to_owned(),
                }
            })
        }
        "get-threat-status" => Some(ThreatMonitorCommand::GetStatus { request_id }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        classify_pusher_event, telemetry_watchdog_expired, validate_cloud_api_key,
        validated_saved_cloud_api_key, KuduCloudConnectionState, KuduCloudCredentials,
        KuduCloudPusherEvent, KuduCloudStatus, ThreatMonitorCommand,
        TELEMETRY_WATCHDOG_STALE_AFTER_MS,
    };
    use serde_json::json;

    #[test]
    fn status_only_reports_connected_as_a_distinct_confirmed_state() {
        let mut status = KuduCloudStatus::default();
        assert_eq!(status.state, KuduCloudConnectionState::Dormant);
        status.state = KuduCloudConnectionState::Connecting;
        assert_eq!(status.state.label(), "连接中");
        status.state = KuduCloudConnectionState::Connected;
        assert_eq!(status.state.label(), "已连接");
    }

    #[test]
    fn telemetry_watchdog_uses_five_minute_success_age_and_ignores_clock_rollback() {
        assert!(!telemetry_watchdog_expired(0, 0));
        assert!(!telemetry_watchdog_expired(1_301_000, 1_001_000));
        assert!(telemetry_watchdog_expired(1_301_001, 1_001_000));
        assert!(!telemetry_watchdog_expired(999, 1_000));
        assert_eq!(TELEMETRY_WATCHDOG_STALE_AFTER_MS, 300_000);
    }

    #[test]
    fn cloud_api_key_validation_matches_upstream_ipc_limits() {
        assert!(validate_cloud_api_key("1234567890").is_ok());
        assert!(validate_cloud_api_key(&"x".repeat(200)).is_ok());
        assert!(validate_cloud_api_key("short").is_err());
        assert!(validate_cloud_api_key(&"x".repeat(201)).is_err());
        assert!(validate_cloud_api_key(&"😀".repeat(5)).is_ok());
        assert!(validate_cloud_api_key(&"😀".repeat(101)).is_err());
        assert!(validate_cloud_api_key("123456789\n").is_err());
    }

    #[test]
    fn malformed_persisted_api_keys_are_rejected_before_request_setup() {
        for api_key in [
            format!("{}\r\nX-Injected: yes", "x".repeat(10)),
            "x".repeat(201),
        ] {
            let credentials = KuduCloudCredentials {
                machine_id: "machine-1".to_owned(),
                api_key: Some(api_key),
                api_key_error: None,
            };
            assert!(validated_saved_cloud_api_key(&credentials).is_err());
        }

        let invalid_stored = KuduCloudCredentials {
            machine_id: "machine-1".to_owned(),
            api_key: None,
            api_key_error: Some("保存的 API 密钥无效，请重新关联设备。".to_owned()),
        };
        assert!(validated_saved_cloud_api_key(&invalid_stored).is_err());

        let unlinked = KuduCloudCredentials {
            machine_id: "machine-1".to_owned(),
            api_key: None,
            api_key_error: None,
        };
        assert_eq!(validated_saved_cloud_api_key(&unlinked).unwrap(), None);
    }

    #[test]
    fn connected_requires_subscription_success_for_the_expected_private_channel() {
        let expected = "private-device.device-1";
        assert_eq!(
            classify_pusher_event(
                &json!({
                    "event": "pusher:connection_established",
                    "data": "{\"socket_id\":\"123.456\"}"
                }),
                expected
            ),
            KuduCloudPusherEvent::ConnectionEstablished {
                socket_id: "123.456".to_owned()
            }
        );
        assert_eq!(
            classify_pusher_event(
                &json!({
                    "event": "pusher_internal:subscription_succeeded",
                    "channel": "private-device.device-2",
                    "data": {}
                }),
                expected
            ),
            KuduCloudPusherEvent::Ignore
        );
        assert_eq!(
            classify_pusher_event(
                &json!({
                    "event": "pusher_internal:subscription_succeeded",
                    "channel": expected,
                    "data": {}
                }),
                expected
            ),
            KuduCloudPusherEvent::SubscriptionSucceeded
        );
    }

    #[test]
    fn only_valid_threat_commands_are_admitted_from_the_expected_private_channel() {
        let expected = "private-device.x";
        assert_eq!(
            classify_pusher_event(
                &json!({"event":"DeviceCommand","channel":expected,"data":{"type":"get-threat-status","requestId":"r1"}}),
                expected,
            ),
            KuduCloudPusherEvent::ThreatCommand(ThreatMonitorCommand::GetStatus {
                request_id: "r1".to_owned()
            })
        );
        assert_eq!(
            classify_pusher_event(
                &json!({"event":"DeviceCommand","channel":expected,"data":"{\"type\":\"update-threat-blacklist\",\"requestId\":\"r2\",\"url\":\"https://example.test/list.json\"}"}),
                expected,
            ),
            KuduCloudPusherEvent::ThreatCommand(ThreatMonitorCommand::UpdateBlacklist {
                request_id: "r2".to_owned(),
                url: "https://example.test/list.json".to_owned()
            })
        );
        for message in [
            json!({"event":"DeviceCommand","channel":"private-device.other","data":{"type":"get-threat-status","requestId":"r1"}}),
            json!({"event":"DeviceCommand","channel":expected,"data":{"type":"shutdown","requestId":"r1"}}),
            json!({"event":"DeviceCommand","channel":expected,"data":{"type":"get-threat-status","requestId":""}}),
            json!({"event":"DevicePing","channel":expected,"data":{"requestId":"r1"}}),
        ] {
            assert_eq!(
                classify_pusher_event(&message, expected),
                KuduCloudPusherEvent::Ignore
            );
        }
    }
}
