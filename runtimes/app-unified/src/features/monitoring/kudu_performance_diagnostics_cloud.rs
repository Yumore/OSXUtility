use app_core::kudu_performance_diagnostics::{
    serialize_diagnostic_upload, valid_diagnostic_id, DiagnosticRecording,
    DIAGNOSTIC_MAX_UPLOAD_BYTES,
};
use app_integration::{
    DiagnosticCloudMethod, DiagnosticCloudTransport, DiagnosticCloudTransportError,
};
use reqwest::header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use reqwest::{Client, Method, Response};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use url::Url;
use zeroize::Zeroize;

const CLOUD_ORIGIN: &str = "https://cloud.usekudu.com";
const CLOUD_TIMEOUT: Duration = Duration::from_secs(30);
const CLOUD_RESPONSE_MAX_BYTES: usize = 256 * 1024;

/// Bounded HTTP transport for the Kudu performance diagnostics API.
pub struct KuduPerformanceDiagnosticsCloudTransport {
    client: Client,
}

impl KuduPerformanceDiagnosticsCloudTransport {
    pub(crate) fn new() -> Result<Self, String> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(CLOUD_TIMEOUT)
            .build()
            .map_err(|_| "Could not initialize Cloud diagnostics transport.".to_owned())?;
        Ok(Self { client })
    }

    async fn send(
        &self,
        method: DiagnosticCloudMethod,
        id: &str,
        body: Option<&str>,
        api_key: &str,
        device_id: &str,
    ) -> Result<Value, DiagnosticCloudTransportError> {
        validate_request(method, id, body, api_key, device_id)?;
        if let Some(body) = body {
            validate_upload_body(body, id)?;
        }

        let url = cloud_url(device_id, id)?;
        let mut authorization = Vec::with_capacity(7 + api_key.len());
        authorization.extend_from_slice(b"Bearer ");
        authorization.extend_from_slice(api_key.as_bytes());
        let header_value = HeaderValue::from_bytes(&authorization);
        authorization.zeroize();
        let mut authorization =
            header_value.map_err(|_| DiagnosticCloudTransportError::Transport)?;
        authorization.set_sensitive(true);

        let request_method = match method {
            DiagnosticCloudMethod::Get => Method::GET,
            DiagnosticCloudMethod::Post => Method::POST,
            DiagnosticCloudMethod::Delete => Method::DELETE,
        };
        let mut request = self
            .client
            .request(request_method, url)
            .header(AUTHORIZATION, authorization)
            .header(ACCEPT, HeaderValue::from_static("application/json"));
        if let Some(body) = body {
            request = request
                .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .body(body.to_owned());
        }

        let response = request
            .send()
            .await
            .map_err(|_| DiagnosticCloudTransportError::Transport)?;
        read_json_response(response).await
    }
}

impl DiagnosticCloudTransport for KuduPerformanceDiagnosticsCloudTransport {
    fn request<'life0, 'life1, 'life2, 'life3, 'life4, 'async_trait>(
        &'life0 self,
        method: DiagnosticCloudMethod,
        id: &'life1 str,
        body: Option<&'life2 str>,
        api_key: &'life3 str,
        device_id: &'life4 str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Value, DiagnosticCloudTransportError>> + Send + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        'life3: 'async_trait,
        'life4: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.send(method, id, body, api_key, device_id).await })
    }
}

fn validate_request(
    method: DiagnosticCloudMethod,
    id: &str,
    body: Option<&str>,
    api_key: &str,
    device_id: &str,
) -> Result<(), DiagnosticCloudTransportError> {
    let valid_id =
        valid_diagnostic_id(id) || (id == "capabilities" && method == DiagnosticCloudMethod::Get);
    let valid_body = match method {
        DiagnosticCloudMethod::Get | DiagnosticCloudMethod::Delete => body.is_none(),
        DiagnosticCloudMethod::Post => body.is_some_and(|value| !value.is_empty()),
    };
    if !valid_id
        || !valid_body
        || api_key.is_empty()
        || device_id.is_empty()
        || matches!(device_id, "." | "..")
        || device_id.len() > 512
        || body.is_some_and(|value| value.len() > DIAGNOSTIC_MAX_UPLOAD_BYTES)
    {
        return Err(DiagnosticCloudTransportError::Transport);
    }
    Ok(())
}

fn validate_upload_body(
    body: &str,
    expected_id: &str,
) -> Result<(), DiagnosticCloudTransportError> {
    let value: Value =
        serde_json::from_str(body).map_err(|_| DiagnosticCloudTransportError::Transport)?;
    let object = value
        .as_object()
        .ok_or(DiagnosticCloudTransportError::Transport)?;
    if object.get("consent").and_then(Value::as_bool) != Some(true) {
        return Err(DiagnosticCloudTransportError::Transport);
    }
    let recording_value = object
        .get("recording")
        .ok_or(DiagnosticCloudTransportError::Transport)?;
    let recording = DiagnosticRecording::from_value(recording_value)
        .map_err(|_| DiagnosticCloudTransportError::Transport)?;
    if recording.record_id != expected_id {
        return Err(DiagnosticCloudTransportError::Transport);
    }
    let canonical = serialize_diagnostic_upload(&recording, true)
        .map_err(|_| DiagnosticCloudTransportError::Transport)?;
    if canonical != body {
        return Err(DiagnosticCloudTransportError::Transport);
    }
    Ok(())
}

fn cloud_url(device_id: &str, id: &str) -> Result<Url, DiagnosticCloudTransportError> {
    let mut url = Url::parse(CLOUD_ORIGIN).map_err(|_| DiagnosticCloudTransportError::Transport)?;
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| DiagnosticCloudTransportError::Transport)?;
    segments
        .pop_if_empty()
        .extend(["api", "devices", device_id, "performance-diagnostics", id]);
    drop(segments);
    if url.scheme() != "https"
        || url.host_str() != Some("cloud.usekudu.com")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(DiagnosticCloudTransportError::Transport);
    }
    Ok(url)
}

async fn read_json_response(
    mut response: Response,
) -> Result<Value, DiagnosticCloudTransportError> {
    let status = response.status();
    if !status.is_success() {
        return Err(DiagnosticCloudTransportError::HttpStatus(status.as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|length| length > CLOUD_RESPONSE_MAX_BYTES as u64)
    {
        return Err(DiagnosticCloudTransportError::Transport);
    }

    let mut bytes = Vec::with_capacity(
        response
            .content_length()
            .unwrap_or(8 * 1024)
            .min(CLOUD_RESPONSE_MAX_BYTES as u64) as usize,
    );
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| DiagnosticCloudTransportError::Transport)?
    {
        if bytes.len().saturating_add(chunk.len()) > CLOUD_RESPONSE_MAX_BYTES {
            return Err(DiagnosticCloudTransportError::Transport);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| DiagnosticCloudTransportError::Transport)
}
