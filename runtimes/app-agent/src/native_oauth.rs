//! Material-facing adapter for pi-rust native extension OAuth actions.
//!
//! OAuth token values stay inside the app-agent worker and the upstream auth
//! store. UI events contain only provider metadata and bounded interaction
//! text returned by an approved extension.

use crate::cli;
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

mod expected_credential;
mod prompt;
mod provider;

pub(crate) use expected_credential::ExpectedCredential;
pub use prompt::ChatOAuthPrompt;
pub use provider::ChatOAuthProvider;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatOAuthFailure {
    InvalidInput,
    ProviderUnavailable,
    RequestFailed,
    InvalidResponse,
    CredentialsUnavailable,
    CredentialChanged,
    CredentialSaveFailed,
    CredentialExpired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OAuthOperation {
    Begin,
    Exchange,
    Refresh,
    Revoke,
}

impl OAuthOperation {
    pub(crate) fn action(self) -> &'static str {
        match self {
            Self::Begin => "begin",
            Self::Exchange => "exchange",
            Self::Refresh => "refresh",
            Self::Revoke => "revoke",
        }
    }
}

pub(crate) enum OAuthCompletion {
    Interaction(ChatOAuthPrompt),
    Connected,
    Disconnected,
    Failed(ChatOAuthFailure),
}

/// Return public provider metadata for the currently loaded, approved session.
pub(crate) fn registered_providers(
    context: &cli::session::ReloadContext,
) -> Vec<ChatOAuthProvider> {
    let Ok(session) = context.extension_session.lock() else {
        return Vec::new();
    };
    let Some(snapshot) = session.snapshot_arc() else {
        return Vec::new();
    };
    crate::extensions::list_oauth_providers(&snapshot)
        .into_iter()
        .filter(|provider| !provider.id.is_empty() && provider.id.chars().count() <= 256)
        .map(|provider| {
            let connected = matches!(
                cli::config::read_oauth_token(&provider.id),
                Ok(Some(cli::config::Credential::Oauth { .. }))
            );
            ChatOAuthProvider {
                id: provider.id,
                plugin: bounded(&provider.plugin, 256),
                name: manifest_text(&provider.manifest, "name", 256),
                description: manifest_text(&provider.manifest, "description", 1024),
                connected,
            }
        })
        .collect()
}

/// Build the provider input without ever returning stored secrets to the UI.
pub(crate) fn prepare_input(
    provider: &str,
    operation: OAuthOperation,
    user_value: Option<String>,
) -> Result<(Value, Option<ExpectedCredential>), ChatOAuthFailure> {
    match operation {
        OAuthOperation::Begin => Ok((serde_json::json!({}), None)),
        OAuthOperation::Exchange => {
            let value = user_value.ok_or(ChatOAuthFailure::InvalidInput)?;
            if value.trim().is_empty() || value.len() > 4096 {
                return Err(ChatOAuthFailure::InvalidInput);
            }
            Ok((serde_json::json!({"value": value.trim()}), None))
        }
        OAuthOperation::Refresh | OAuthOperation::Revoke => {
            let credential = stored_oauth(provider)?;
            if operation == OAuthOperation::Refresh && credential.refresh.trim().is_empty() {
                return Err(ChatOAuthFailure::CredentialsUnavailable);
            }
            Ok((
                credential_action_input(&credential, operation),
                Some(credential),
            ))
        }
    }
}

/// Invoke a native callback on a caller-owned background thread. The session
/// and snapshot stay alive for the full duration of the plugin call.
pub(crate) fn request(
    extension_session: cli::session::ExtensionSessionCell,
    provider: &str,
    operation: OAuthOperation,
    input: Value,
    cancel: &CancellationToken,
) -> Result<Value, ChatOAuthFailure> {
    let session = extension_session
        .lock()
        .map_err(|_| ChatOAuthFailure::ProviderUnavailable)?;
    let snapshot = session
        .snapshot_arc()
        .ok_or(ChatOAuthFailure::ProviderUnavailable)?;
    if snapshot.oauth_provider(provider).is_none() {
        return Err(ChatOAuthFailure::ProviderUnavailable);
    }
    drop(session);
    let _session_keepalive = extension_session;
    crate::extensions::request_oauth_with_cancel(
        &snapshot,
        provider,
        operation.action(),
        input,
        cancel,
    )
    .map_err(sanitize_request_error)
}

/// Validate the upstream response, persist any credential, and return only a
/// secret-free state transition for the Material UI.
pub(crate) fn complete(
    provider: &str,
    operation: OAuthOperation,
    expected: Option<ExpectedCredential>,
    raw: Result<Value, ChatOAuthFailure>,
) -> OAuthCompletion {
    let raw = match raw {
        Ok(raw) => raw,
        Err(error) => return OAuthCompletion::Failed(error),
    };
    let response = match crate::extensions::OAuthActionResponse::parse(raw) {
        Ok(response) => response,
        Err(_) => return OAuthCompletion::Failed(ChatOAuthFailure::InvalidResponse),
    };
    match (operation, response.kind) {
        (
            OAuthOperation::Begin | OAuthOperation::Exchange,
            crate::extensions::OAuthResponseKind::Interaction,
        ) => OAuthCompletion::Interaction(interaction_prompt(response.payload)),
        (
            OAuthOperation::Begin | OAuthOperation::Exchange | OAuthOperation::Refresh,
            crate::extensions::OAuthResponseKind::Credential,
        ) => {
            if operation == OAuthOperation::Refresh
                && (response
                    .payload
                    .get("expires_at")
                    .is_some_and(|value| value.as_i64().is_none())
                    || response
                        .payload
                        .get("refresh")
                        .is_some_and(|value| !value.is_string()))
            {
                return OAuthCompletion::Failed(ChatOAuthFailure::InvalidResponse);
            }
            let token = match response.credential() {
                Ok(Some(token)) if valid_access_token(&token.access, token.expires_at) => token,
                Ok(Some(_)) => return OAuthCompletion::Failed(ChatOAuthFailure::CredentialExpired),
                Ok(None) | Err(_) => {
                    return OAuthCompletion::Failed(ChatOAuthFailure::InvalidResponse)
                }
            };
            let saved = if operation == OAuthOperation::Refresh {
                let Some(expected) = expected else {
                    return OAuthCompletion::Failed(ChatOAuthFailure::CredentialsUnavailable);
                };
                let refresh = if token.refresh.trim().is_empty() {
                    expected.refresh.clone()
                } else {
                    token.refresh
                };
                cli::config::replace_oauth_token_if_unchanged(
                    provider,
                    (&expected.access, &expected.refresh, expected.expires),
                    token.access,
                    refresh,
                    token.expires_at,
                )
                .map_err(|_| ChatOAuthFailure::CredentialSaveFailed)
                .and_then(|unchanged| {
                    unchanged
                        .then_some(())
                        .ok_or(ChatOAuthFailure::CredentialChanged)
                })
            } else {
                cli::config::upsert_oauth_token(
                    provider,
                    token.access,
                    token.refresh,
                    token.expires_at,
                )
                .map_err(|_| ChatOAuthFailure::CredentialSaveFailed)
            };
            match saved {
                Ok(()) => OAuthCompletion::Connected,
                Err(error) => OAuthCompletion::Failed(error),
            }
        }
        (OAuthOperation::Revoke, crate::extensions::OAuthResponseKind::Success) => {
            match cli::config::delete_credential(provider) {
                Ok(_) => OAuthCompletion::Disconnected,
                Err(_) => OAuthCompletion::Failed(ChatOAuthFailure::CredentialSaveFailed),
            }
        }
        _ => OAuthCompletion::Failed(ChatOAuthFailure::RequestFailed),
    }
}

fn stored_oauth(provider: &str) -> Result<ExpectedCredential, ChatOAuthFailure> {
    match cli::config::read_oauth_token(provider)
        .map_err(|_| ChatOAuthFailure::CredentialsUnavailable)?
    {
        Some(cli::config::Credential::Oauth {
            access,
            refresh,
            expires,
        }) => Ok(ExpectedCredential {
            access,
            refresh,
            expires,
        }),
        _ => Err(ChatOAuthFailure::CredentialsUnavailable),
    }
}

fn credential_action_input(credential: &ExpectedCredential, operation: OAuthOperation) -> Value {
    match operation {
        OAuthOperation::Refresh => serde_json::json!({
            "credential": {
                "access": credential.access,
                "refresh": credential.refresh,
                "expires_at": credential.expires,
            }
        }),
        OAuthOperation::Revoke => serde_json::json!({
            "credential": {
                "access": credential.access,
                "refresh": credential.refresh,
            }
        }),
        OAuthOperation::Begin | OAuthOperation::Exchange => serde_json::json!({}),
    }
}

fn valid_access_token(access: &str, expires_at: i64) -> bool {
    if access.trim().is_empty() {
        return false;
    }
    if expires_at == 0 {
        return true;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .is_some_and(|now| expires_at > now)
}

fn sanitize_request_error(error: crate::extensions::OAuthExtensionError) -> ChatOAuthFailure {
    match error {
        crate::extensions::OAuthExtensionError::NotFound(_) => {
            ChatOAuthFailure::ProviderUnavailable
        }
        crate::extensions::OAuthExtensionError::Cancelled => ChatOAuthFailure::RequestFailed,
        crate::extensions::OAuthExtensionError::InvalidResponse(_)
        | crate::extensions::OAuthExtensionError::UnsupportedVersion
        | crate::extensions::OAuthExtensionError::InvalidResponseKind
        | crate::extensions::OAuthExtensionError::InvalidAction => {
            ChatOAuthFailure::InvalidResponse
        }
        crate::extensions::OAuthExtensionError::PluginPanic
        | crate::extensions::OAuthExtensionError::PluginStatus(_, _) => {
            ChatOAuthFailure::RequestFailed
        }
    }
}

fn interaction_prompt(payload: Value) -> ChatOAuthPrompt {
    let display = payload.get("display").unwrap_or(&payload);
    let title = display
        .get("title")
        .and_then(Value::as_str)
        .map(|value| bounded(value, 256))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "OAuth authorization".to_owned());
    let url = display
        .get("url")
        .and_then(Value::as_str)
        .filter(|value| value.len() <= 2048)
        .filter(|value| {
            url::Url::parse(value)
                .ok()
                .is_some_and(|url| matches!(url.scheme(), "http" | "https"))
        })
        .map(str::to_owned);
    let instructions = display
        .get("instructions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(20)
        .map(|instruction| bounded(instruction, 1024))
        .filter(|instruction| !instruction.is_empty())
        .collect();
    ChatOAuthPrompt {
        title,
        url,
        instructions,
    }
}

fn manifest_text(manifest: &serde_json::Map<String, Value>, key: &str, max_chars: usize) -> String {
    manifest
        .get(key)
        .and_then(Value::as_str)
        .map(|value| bounded(value, max_chars))
        .unwrap_or_default()
}

fn bounded(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let result: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{result}…")
    } else {
        result
    }
}
