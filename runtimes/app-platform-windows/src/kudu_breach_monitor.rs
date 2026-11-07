use super::WindowsKuduCloudAgent;
use app_core::kudu_breach_monitor::{
    normalize_breach_email, parse_breach_monitor_response, validate_breach_email_batch,
    validate_breach_ids, KuduBreachAcknowledgeResult, KuduBreachMonitorProvider,
    KuduBreachMonitorSnapshot,
};
use app_core::kudu_cloud::{validated_saved_cloud_api_key, KuduCloudConnectionState};
use serde_json::{json, Value};
use std::sync::Arc;
use url::Url;

/// Executes only the requested Kudu Cloud breach-monitor API call. Credentials are read-only,
/// and response data remains in memory for the caller; no email or breach data is persisted.
pub struct WindowsKuduBreachMonitorProvider {
    cloud_agent: Arc<WindowsKuduCloudAgent>,
}

impl WindowsKuduBreachMonitorProvider {
    pub fn new(cloud_agent: Arc<WindowsKuduCloudAgent>) -> Self {
        Self { cloud_agent }
    }
}

impl KuduBreachMonitorProvider for WindowsKuduBreachMonitorProvider {
    fn fetch(&self) -> Result<KuduBreachMonitorSnapshot, String> {
        let value = self.request("GET", &[], None)?;
        Ok(parse_breach_monitor_response(&value))
    }

    fn add_emails(&self, emails: &[String]) -> Result<(), String> {
        let emails = validate_breach_email_batch(emails)?;
        self.request("POST", &[], Some(&json!({ "emails": emails })))?;
        Ok(())
    }

    fn remove_email(&self, email: &str) -> Result<(), String> {
        let email = normalize_breach_email(email)?;
        self.request("DELETE", &[email.as_str()], None)?;
        Ok(())
    }

    fn acknowledge(&self, breach_ids: &[String]) -> Result<KuduBreachAcknowledgeResult, String> {
        validate_breach_ids(breach_ids)?;
        let value = self.request(
            "PATCH",
            &["acknowledge"],
            Some(&json!({ "breach_ids": breach_ids })),
        )?;
        Ok(KuduBreachAcknowledgeResult {
            status: value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("ok")
                .to_owned(),
            acknowledged: value
                .get("acknowledged")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(usize::MAX as u64) as usize,
        })
    }
}

impl WindowsKuduBreachMonitorProvider {
    fn request(
        &self,
        method: &str,
        trailing_segments: &[&str],
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let cloud_status = self.cloud_agent.status();
        if cloud_status.state != KuduCloudConnectionState::Connected || !cloud_status.has_saved_key
        {
            return Err("Cloud agent not connected".to_owned());
        }
        let credentials = super::WindowsKuduSettingsStore.read_cloud_credentials_readonly()?;
        let api_key = validated_saved_cloud_api_key(&credentials)?
            .ok_or_else(|| "未保存 Kudu Cloud API 密钥，请先在设置中关联设备。".to_owned())?;
        if credentials.machine_id.trim().is_empty()
            || credentials.machine_id.len() > 200
            || credentials.machine_id.chars().any(char::is_control)
        {
            return Err("当前设备尚未关联 Kudu Cloud，未发送泄露监控请求。".to_owned());
        }

        // Discovery is authenticated and read-only. The helper validates the discovered host and
        // the WinHTTP transport rejects untrusted hosts, redirects, and non-HTTPS requests.
        let api_base = super::discover_cloud_api_base_url_readonly(api_key)?;
        let mut endpoint =
            Url::parse(&api_base).map_err(|_| "Kudu Cloud API 地址无效。".to_owned())?;
        {
            let mut segments = endpoint
                .path_segments_mut()
                .map_err(|_| "Kudu Cloud API 地址路径无效。".to_owned())?;
            segments.pop_if_empty();
            segments.push("devices");
            segments.push(&credentials.machine_id);
            segments.push("breach-monitor");
            for segment in trailing_segments {
                segments.push(segment);
            }
        }
        endpoint.set_query(None);
        let serialized = body
            .map(serde_json::to_vec)
            .transpose()
            .map_err(|_| "无法准备 Kudu Cloud 请求内容。".to_owned())?;
        let headers = if body.is_some() {
            format!(
                "Authorization: Bearer {api_key}\r\nAccept: application/json\r\nContent-Type: application/json\r\n"
            )
        } else {
            format!("Authorization: Bearer {api_key}\r\nAccept: application/json\r\n")
        };
        let response = super::request_http(&endpoint, method, &headers, serialized.as_deref())?;
        if !(200..300).contains(&response.status) {
            return Err(api_status_error(response.status));
        }
        if response.body.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&response.body)
            .map_err(|_| "Kudu Cloud 泄露监控响应无效。".to_owned())
    }
}

fn api_status_error(status: u32) -> String {
    match status {
        401 => "Kudu Cloud API 密钥无效或已失效（HTTP 401），请重新关联设备。".to_owned(),
        402 | 403 => {
            format!("Kudu Cloud 泄露监控需要有效订阅或设备授权（HTTP {status}）。")
        }
        422 => "Kudu Cloud 拒绝了邮箱数量或监控额度请求（HTTP 422）。".to_owned(),
        _ => format!("Kudu Cloud 泄露监控请求失败（HTTP {status}）。"),
    }
}

#[cfg(test)]
mod tests {
    use super::{api_status_error, KuduBreachMonitorProvider, WindowsKuduBreachMonitorProvider};
    use app_core::kudu_config::KuduSettingsProvider;
    use serde_json::Value;
    use std::sync::Arc;

    struct FixedSettings;

    impl KuduSettingsProvider for FixedSettings {
        fn system_locale(&self) -> Option<String> {
            None
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(None)
        }

        fn write_config(&self, _config: &Value) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn api_errors_are_fixed_and_never_echo_request_values() {
        assert!(api_status_error(403).contains("HTTP 403"));
        assert!(api_status_error(422).contains("监控额度"));
        assert!(!api_status_error(403).contains('@'));
    }

    #[test]
    fn disconnected_agent_is_rejected_before_settings_or_network_access() {
        let agent = Arc::new(super::WindowsKuduCloudAgent::new(Arc::new(FixedSettings)));
        let provider = WindowsKuduBreachMonitorProvider::new(agent);
        assert_eq!(provider.fetch().unwrap_err(), "Cloud agent not connected");
    }
}
