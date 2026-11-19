use crate::{DiagnosticPrivateUploadReference, DiagnosticSessionStore};
use app_core::kudu_performance_diagnostics::{
    DiagnosticAccessReason, DiagnosticCapabilities, DiagnosticCloudResult, DiagnosticCloudStatus,
    DiagnosticPreview, DiagnosticSession, DiagnosticSessionState, DiagnosticUploadConsent,
    DIAGNOSTIC_MAX_UPLOAD_BYTES,
};
use app_core::kudu_schedule::parse_rfc3339_epoch_millis;
use async_trait::async_trait;
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex as AsyncMutex;
use zeroize::Zeroizing;

const PREVIEW_LIFETIME_MS: i64 = 5 * 60 * 1000;
const DIAGNOSTIC_CONSENT_DOMAIN: &str = "kudu-diagnostics-v1:";
type HmacSha256 = Hmac<Sha256>;

/// Credentials are held in zeroizing memory and never serialized into a session or preview.
pub struct KuduCloudCredentials {
    api_key: Zeroizing<String>,
    device_id: String,
}

impl KuduCloudCredentials {
    pub fn new(api_key: String, device_id: String) -> Result<Self, String> {
        if api_key.is_empty() || device_id.is_empty() || device_id.len() > 512 {
            return Err("Invalid Kudu Cloud credentials.".to_owned());
        }
        Ok(Self {
            api_key: Zeroizing::new(api_key),
            device_id,
        })
    }
}

/// Provides the current linked Cloud credentials. `None` means the device is unlinked.
pub trait KuduSettingsProvider: Send + Sync {
    fn cloud_credentials(&self) -> Result<Option<KuduCloudCredentials>, String>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticCloudMethod {
    Get,
    Post,
    Delete,
}

/// Transport failures intentionally carry no response body or credential-bearing detail.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagnosticCloudTransportError {
    HttpStatus(u16),
    Transport,
}

/// The app adapter must use the fixed Kudu origin, reject redirects, and cap request/response
/// sizes and request time. The integration service supplies no renderer-controlled URL.
#[async_trait]
pub trait DiagnosticCloudTransport: Send + Sync {
    async fn request(
        &self,
        method: DiagnosticCloudMethod,
        id: &str,
        body: Option<&str>,
        api_key: &str,
        device_id: &str,
    ) -> Result<Value, DiagnosticCloudTransportError>;
}

#[derive(Clone)]
struct PendingPreview {
    id: String,
    token: String,
    body: String,
    digest: String,
    account: String,
    include_processes: bool,
    expires_at_ms: i64,
}

pub struct PerformanceDiagnosticsService {
    store: Arc<DiagnosticSessionStore>,
    settings: Arc<dyn KuduSettingsProvider>,
    cloud: Arc<dyn DiagnosticCloudTransport>,
    pending_preview: Mutex<Option<PendingPreview>>,
    mutation: AsyncMutex<()>,
}

impl PerformanceDiagnosticsService {
    pub fn new(
        store: Arc<DiagnosticSessionStore>,
        settings: Arc<dyn KuduSettingsProvider>,
        cloud: Arc<dyn DiagnosticCloudTransport>,
    ) -> Self {
        Self {
            store,
            settings,
            cloud,
            pending_preview: Mutex::new(None),
            mutation: AsyncMutex::new(()),
        }
    }

    /// Call once before starting the recorder so stale `recording` rows become interrupted.
    pub fn recover_interrupted(&self) -> Result<usize, String> {
        self.store.recover_interrupted()
    }

    pub fn list(
        &self,
    ) -> Result<Vec<app_core::kudu_performance_diagnostics::DiagnosticSummary>, String> {
        self.store.list()
    }

    pub fn get(&self, id: &str) -> Result<DiagnosticSession, String> {
        self.store.get(id)
    }

    /// Discard an upload preview that the user reset or no longer has open.
    pub fn discard_upload_preview(&self, token: &str) -> Result<(), String> {
        let mut pending = self
            .pending_preview
            .lock()
            .map_err(|_| "Diagnostics preview is unavailable.".to_owned())?;
        if pending
            .as_ref()
            .is_some_and(|preview| preview.token == token)
        {
            *pending = None;
        }
        Ok(())
    }

    pub fn prepare_upload(
        &self,
        id: &str,
        include_processes: bool,
    ) -> Result<DiagnosticPreview, String> {
        let _guard = self.try_mutation()?;
        let (session, previous_private) = self.store.get_with_private_upload_reference(id)?;
        ensure_saved(&session)?;
        if session.recording.samples.len() < 2 || session.recording.duration_ms < 1000 {
            return Err("Record for at least two samples before requesting analysis.".to_owned());
        }

        let token = new_uuid_v4()?;
        let preview = DiagnosticPreview::new(token, &session.recording, include_processes)?;
        if preview.bytes > DIAGNOSTIC_MAX_UPLOAD_BYTES {
            return Err("Recording exceeds the Cloud upload limit.".to_owned());
        }
        let digest = hex_lower(Sha256::digest(preview.json.as_bytes()).as_slice());
        let credentials = self.linked_credentials()?;
        let account = account_fingerprint(&credentials)?;
        if session.upload.is_some() && session.cloud.is_some() {
            let Some(previous_private) = previous_private.as_ref() else {
                return Err(
                    "Stored Cloud reference is unavailable. Review the upload again.".to_owned(),
                );
            };
            if previous_private.digest() != digest {
                return Err(
                    "This recording has already been submitted. Use its original sharing options or create a new recording."
                        .to_owned(),
                );
            }
        }

        let now = now_millis();
        let pending = PendingPreview {
            id: id.to_owned(),
            token: preview.token.clone(),
            body: preview.json.clone(),
            digest,
            account,
            include_processes,
            expires_at_ms: now.saturating_add(PREVIEW_LIFETIME_MS),
        };
        *self
            .pending_preview
            .lock()
            .map_err(|_| "Diagnostics preview is unavailable.".to_owned())? = Some(pending);
        Ok(preview)
    }

    pub async fn capabilities(&self) -> Result<DiagnosticCapabilities, String> {
        let credentials = match self.settings.cloud_credentials() {
            Ok(Some(credentials)) => credentials,
            Ok(None) => return Ok(unavailable_capabilities(DiagnosticAccessReason::Unlinked)),
            Err(_) => return Err("Could not read Kudu Cloud settings.".to_owned()),
        };
        match self
            .cloud
            .request(
                DiagnosticCloudMethod::Get,
                "capabilities",
                None,
                &credentials.api_key,
                &credentials.device_id,
            )
            .await
        {
            Ok(value) => DiagnosticCapabilities::from_value(&value),
            Err(DiagnosticCloudTransportError::HttpStatus(402)) => Ok(unavailable_capabilities(
                DiagnosticAccessReason::Subscription,
            )),
            Err(DiagnosticCloudTransportError::HttpStatus(401 | 403)) => Ok(
                unavailable_capabilities(DiagnosticAccessReason::Authorization),
            ),
            Err(error) => Err(cloud_error_message(error)),
        }
    }

    /// A preview token is consumed before validation/network access and cannot be replayed.
    pub async fn upload(&self, token: &str) -> Result<DiagnosticSession, String> {
        let _guard = self.mutation.lock().await;
        let preview = self.take_preview()?;
        if preview.token != token || now_millis() > preview.expires_at_ms {
            return Err("Upload preview expired. Review the recording again.".to_owned());
        }
        let credentials = self.linked_credentials()?;
        if account_fingerprint(&credentials)? != preview.account {
            return Err("Cloud account changed. Review the recording again.".to_owned());
        }

        let (mut session, previous_private) =
            self.store.get_with_private_upload_reference(&preview.id)?;
        ensure_saved(&session)?;
        let fresh = DiagnosticPreview::new(
            preview.token.clone(),
            &session.recording,
            preview.include_processes,
        )?;
        if fresh.json != preview.body {
            return Err("Recording changed. Review a new upload preview.".to_owned());
        }

        let previous_upload = session.upload.clone();
        let previous_cloud = session.cloud.clone();
        let new_private =
            DiagnosticPrivateUploadReference::new(preview.digest.clone(), preview.account.clone())?;
        session.upload = Some(DiagnosticUploadConsent {
            consent_at: format_utc_timestamp(SystemTime::now()),
            include_processes: preview.include_processes,
        });
        // Invalidate the old local expiry before retrying a POST. The server may accept the
        // request and extend retention even if the response is lost or the request times out.
        session.cloud = None;
        self.store
            .save_with_private_upload_reference(&session, Some(new_private), false)?;

        let response = self
            .cloud
            .request(
                DiagnosticCloudMethod::Post,
                &preview.id,
                Some(&preview.body),
                &credentials.api_key,
                &credentials.device_id,
            )
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                if let DiagnosticCloudTransportError::HttpStatus(400..=499) = error {
                    // The server rejected this request, so retain the last confirmed upload
                    // reference and consent. A previous Cloud report may still be deletable.
                    session.upload = previous_upload;
                    session.cloud = previous_cloud;
                    self.store
                        .save_with_private_upload_reference(&session, previous_private, false)
                        .map_err(|_| {
                            "Cloud rejected the upload, but local consent state could not be updated."
                                .to_owned()
                        })?;
                }
                return Err(cloud_error_message(error));
            }
        };

        session.cloud = Some(DiagnosticCloudResult::from_value(
            &response,
            &preview.id,
            session.recording.duration_ms,
        )?);
        self.store.save_with_private_upload_reference(
            &session,
            Some(DiagnosticPrivateUploadReference::new(
                preview.digest,
                preview.account,
            )?),
            false,
        )?;
        Ok(session)
    }

    pub async fn refresh(&self, id: &str) -> Result<DiagnosticSession, String> {
        let _guard = self.mutation.lock().await;
        let (mut session, private_upload) = self.store.get_with_private_upload_reference(id)?;
        ensure_saved(&session)?;
        if session.upload.is_none() || private_upload.is_none() {
            return Err("This recording has not been submitted to Kudu Cloud.".to_owned());
        }
        let credentials = self.linked_credentials()?;
        let response = self
            .cloud
            .request(
                DiagnosticCloudMethod::Get,
                id,
                None,
                &credentials.api_key,
                &credentials.device_id,
            )
            .await
            .map_err(cloud_error_message)?;
        session.cloud = Some(DiagnosticCloudResult::from_value(
            &response,
            id,
            session.recording.duration_ms,
        )?);
        self.store
            .save_with_private_upload_reference(&session, private_upload, false)?;
        Ok(session)
    }

    pub async fn delete_cloud(&self, id: &str) -> Result<(), String> {
        let _guard = self.mutation.lock().await;
        let (mut session, private_upload) = self.store.get_with_private_upload_reference(id)?;
        ensure_saved(&session)?;
        if session.upload.is_none() || private_upload.is_none() {
            return Err("This recording has not been submitted to Kudu Cloud.".to_owned());
        }
        let credentials = self.linked_credentials()?;
        match self
            .cloud
            .request(
                DiagnosticCloudMethod::Delete,
                id,
                None,
                &credentials.api_key,
                &credentials.device_id,
            )
            .await
        {
            Ok(value) if value.get("deleted").and_then(Value::as_bool) == Some(true) => {}
            Err(DiagnosticCloudTransportError::HttpStatus(404 | 410)) => {}
            Ok(_) => return Err("Cloud deletion was not confirmed.".to_owned()),
            Err(error) => return Err(cloud_error_message(error)),
        }

        let expired_at = format_utc_timestamp(UNIX_EPOCH);
        if let Some(cloud) = session.cloud.as_mut() {
            cloud.expires_at = expired_at;
        } else {
            session.cloud = Some(DiagnosticCloudResult {
                record_id: id.to_owned(),
                status: DiagnosticCloudStatus::Failed,
                report: None,
                error_code: Some("deleted".to_owned()),
                expires_at: expired_at,
            });
        }
        self.store
            .save_with_private_upload_reference(&session, private_upload, false)
    }

    pub async fn remove(&self, id: &str) -> Result<(), String> {
        let _guard = self.mutation.lock().await;
        let (session, _) = self.store.get_with_private_upload_reference(id)?;
        ensure_saved(&session)?;
        if let Some(cloud) = session.cloud.as_ref() {
            let expires_at = parse_rfc3339_epoch_millis(&cloud.expires_at)
                .ok_or_else(|| "Cloud expiry time is invalid.".to_owned())?;
            if expires_at > now_millis() {
                return Err(
                    "Delete the Cloud copy of this recording before removing it locally."
                        .to_owned(),
                );
            }
        } else if session.upload.is_some() {
            return Err(
                "Delete the Cloud copy of this recording before removing it locally.".to_owned(),
            );
        }
        self.store.remove(id)?;
        let _ = self.discard_preview_for_record(id);
        Ok(())
    }

    fn linked_credentials(&self) -> Result<KuduCloudCredentials, String> {
        match self.settings.cloud_credentials() {
            Ok(Some(credentials)) => Ok(credentials),
            Ok(None) => Err("Link Kudu Cloud in Settings to use diagnostics.".to_owned()),
            Err(_) => Err("Could not read Kudu Cloud settings.".to_owned()),
        }
    }

    fn take_preview(&self) -> Result<PendingPreview, String> {
        self.pending_preview
            .lock()
            .map_err(|_| "Diagnostics preview is unavailable.".to_owned())?
            .take()
            .ok_or_else(|| "Upload preview expired. Review the recording again.".to_owned())
    }

    fn discard_preview_for_record(&self, id: &str) -> Result<(), String> {
        let mut pending = self
            .pending_preview
            .lock()
            .map_err(|_| "Diagnostics preview is unavailable.".to_owned())?;
        if pending.as_ref().is_some_and(|preview| preview.id == id) {
            *pending = None;
        }
        Ok(())
    }

    fn try_mutation(&self) -> Result<tokio::sync::MutexGuard<'_, ()>, String> {
        self.mutation
            .try_lock()
            .map_err(|_| "Another diagnostics action is in progress.".to_owned())
    }
}

fn ensure_saved(session: &DiagnosticSession) -> Result<(), String> {
    if session.state == DiagnosticSessionState::Recording {
        Err("Stop the recording before changing or sharing it.".to_owned())
    } else {
        Ok(())
    }
}

fn account_fingerprint(credentials: &KuduCloudCredentials) -> Result<String, String> {
    let mut mac = HmacSha256::new_from_slice(credentials.api_key.as_bytes())
        .map_err(|_| "Could not verify the Kudu Cloud account.".to_owned())?;
    mac.update(DIAGNOSTIC_CONSENT_DOMAIN.as_bytes());
    mac.update(credentials.device_id.as_bytes());
    Ok(hex_lower(&mac.finalize().into_bytes()))
}

fn new_uuid_v4() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|_| "Could not create an upload preview token.".to_owned())?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex_lower(&bytes);
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push(HEX[(byte >> 4) as usize] as char);
        result.push(HEX[(byte & 0x0f) as usize] as char);
    }
    result
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn format_utc_timestamp(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let days = (seconds / 86_400) as i64;
    let seconds_in_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_in_day / 3_600;
    let minute = (seconds_in_day % 3_600) / 60;
    let second = seconds_in_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z",
        millis = elapsed.subsec_millis()
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted / 146_097
    } else {
        (shifted - 146_096) / 146_097
    };
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

fn unavailable_capabilities(reason: DiagnosticAccessReason) -> DiagnosticCapabilities {
    DiagnosticCapabilities {
        available: false,
        access_reason: Some(reason),
        required_plan: "Pro".to_owned(),
        retention_days: 7,
        provider: "OpenAI".to_owned(),
    }
}

fn cloud_error_message(error: DiagnosticCloudTransportError) -> String {
    match error {
        DiagnosticCloudTransportError::HttpStatus(401) => {
            "Cloud key is invalid or revoked. Relink in Settings.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(402) => {
            "An active Cloud Pro subscription is required.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(403) => {
            "This Cloud account is not allowed to access the recording.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(404 | 410) => {
            "Cloud report unavailable or expired.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(409) => {
            "This recording was already submitted with different sharing options.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(429) => {
            "Analysis limit reached. Try again later.".to_owned()
        }
        DiagnosticCloudTransportError::HttpStatus(_) => {
            "Cloud diagnostics is unavailable. Please try again later.".to_owned()
        }
        DiagnosticCloudTransportError::Transport => {
            "Cloud diagnostics could not be reached. Check your connection and try again."
                .to_owned()
        }
    }
}
