use crate::cli;
use zeroize::Zeroize;

/// Secret-free view of a provider configuration and its first model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfiguredProvider {
    pub id: String,
    pub name: String,
    pub api: String,
    pub base_url: String,
    pub auth_header: bool,
    pub model_id: String,
    pub model_name: String,
    pub model_base_url: String,
    pub context_window: Option<u64>,
    pub max_tokens: Option<u64>,
    pub supports_images: bool,
    pub reasoning: bool,
    pub has_inline_api_key: bool,
}

impl ConfiguredProvider {
    pub fn new_draft() -> Self {
        Self {
            api: "openai-completions".to_owned(),
            ..Self::default()
        }
    }
}

/// Load user-configured providers without returning API keys to the UI.
pub fn load_configured_providers() -> Result<Vec<ConfiguredProvider>, String> {
    let mut config = cli::config::load_models_config().map_err(|error| error.to_string())?;
    let mut providers = Vec::with_capacity(config.providers.len());
    for (id, provider) in &mut config.providers {
        let has_inline_api_key = provider
            .api_key
            .as_ref()
            .is_some_and(|key| !key.trim().is_empty());
        if let Some(key) = provider.api_key.as_mut() {
            key.zeroize();
        }
        let model = provider.models.first();
        providers.push(ConfiguredProvider {
            id: id.clone(),
            name: provider.name.clone().unwrap_or_default(),
            api: provider
                .api
                .as_deref()
                .filter(|api| !api.is_empty())
                .unwrap_or("anthropic-messages")
                .to_owned(),
            base_url: provider
                .base_url
                .as_deref()
                .or_else(|| model.and_then(|model| model.base_url.as_deref()))
                .unwrap_or_default()
                .to_owned(),
            auth_header: provider.auth_header.unwrap_or(false),
            model_id: model.map_or_else(String::new, |model| model.id.clone()),
            model_name: model
                .and_then(|model| model.name.clone())
                .unwrap_or_default(),
            model_base_url: model
                .and_then(|model| model.base_url.clone())
                .unwrap_or_default(),
            context_window: model.and_then(|model| model.context_window),
            max_tokens: model.and_then(|model| model.max_tokens),
            supports_images: model
                .and_then(|model| model.input.as_ref())
                .is_some_and(|input| input.iter().any(|modality| modality == "image")),
            reasoning: model.and_then(|model| model.reasoning).unwrap_or(false),
            has_inline_api_key,
        });
    }
    Ok(providers)
}

/// Add or update provider metadata. API keys continue to use pi-rust's existing
/// credential precedence and storage; the provider form never copies secrets.
/// Only the first model is edited; other models and advanced fields are preserved.
pub fn save_configured_provider(
    draft: ConfiguredProvider,
    update_existing: bool,
) -> Result<(), String> {
    const MAX_FIELD_BYTES: usize = 4096;
    let id = draft.id.trim();
    let api = draft.api.trim();
    let base_url = draft.base_url.trim();
    let model_id = draft.model_id.trim();
    let name = draft.name.trim();
    let model_name = draft.model_name.trim();
    let model_base_url = draft.model_base_url.trim();
    if id.is_empty() || api.is_empty() || base_url.is_empty() || model_id.is_empty() {
        return Err("Provider ID, protocol, base URL, and model ID are required.".into());
    }
    if !id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
    {
        return Err(
            "Provider ID may contain only letters, numbers, dots, underscores, and hyphens.".into(),
        );
    }
    if [
        id,
        api,
        base_url,
        model_id,
        name,
        model_name,
        model_base_url,
    ]
    .iter()
    .any(|value| value.len() > MAX_FIELD_BYTES)
    {
        return Err("A provider field exceeds the 4096-byte limit.".into());
    }
    if !matches!(
        api,
        "anthropic-messages" | "openai-completions" | "openai-responses"
    ) {
        return Err("Choose a supported pi-rust provider protocol.".into());
    }
    if !valid_http_url(base_url) || (!model_base_url.is_empty() && !valid_http_url(model_base_url))
    {
        return Err("Provider and model URLs must be valid HTTP or HTTPS base URLs.".into());
    }
    if draft.context_window == Some(0) || draft.max_tokens == Some(0) {
        return Err("Token limits must be greater than zero.".into());
    }

    let mut config = cli::config::load_models_config().map_err(|error| error.to_string())?;
    let result =
        (|| {
            let exists = config.providers.contains_key(id);
            if exists != update_existing {
                return Err(if exists {
                    format!("Provider {id:?} is already configured.")
                } else {
                    format!("Provider {id:?} is no longer configured.")
                });
            }
            let provider = config.providers.entry(id.to_owned()).or_insert_with(|| {
                cli::config::ProviderConfig {
                    name: None,
                    base_url: None,
                    api_key: None,
                    api: None,
                    headers: None,
                    auth_header: None,
                    models: Vec::new(),
                }
            });
            provider.name = optional_string(name);
            provider.api = Some(api.to_owned());
            provider.base_url = Some(base_url.to_owned());
            provider.auth_header = Some(draft.auth_header);

            let model = if let Some(model) = provider.models.first_mut() {
                model
            } else {
                provider.models.push(cli::config::ModelDefinition {
                    id: String::new(),
                    name: None,
                    base_url: None,
                    reasoning: None,
                    thinking_level_map: None,
                    context_window: None,
                    max_tokens: None,
                    cost: None,
                    input: None,
                    headers: None,
                    compat: None,
                });
                provider
                    .models
                    .first_mut()
                    .expect("model was just inserted")
            };
            model.id = model_id.to_owned();
            model.name = optional_string(model_name);
            model.base_url = optional_string(model_base_url);
            model.context_window = draft.context_window;
            model.max_tokens = draft.max_tokens;
            model.reasoning = Some(draft.reasoning);
            let mut input = model.input.take().unwrap_or_default();
            if !input.iter().any(|modality| modality == "text") {
                input.push("text".to_owned());
            }
            if draft.supports_images {
                if !input.iter().any(|modality| modality == "image") {
                    input.push("image".to_owned());
                }
            } else {
                input.retain(|modality| modality != "image");
            }
            model.input = Some(input);

            cli::config::save_models_config(&config).map_err(|error| error.to_string())
        })();
    zeroize_provider_keys(&mut config);
    result
}

/// Remove one configured provider definition and clear it as the global
/// default if selected. Its separate auth.json credential is retained.
pub fn remove_configured_provider(provider_id: &str) -> Result<(), String> {
    let provider_id = provider_id.trim();
    if provider_id.is_empty() {
        return Err("Provider ID is required.".into());
    }
    let mut settings = cli::settings::load_settings().map_err(|error| error.to_string())?;
    let clears_default = settings.default_provider.as_deref() == Some(provider_id);
    let mut config = cli::config::load_models_config().map_err(|error| error.to_string())?;
    let Some(mut provider) = config.providers.shift_remove(provider_id) else {
        zeroize_provider_keys(&mut config);
        return Err(format!("No configured provider named {provider_id:?}."));
    };
    if let Some(key) = provider.api_key.as_mut() {
        key.zeroize();
    }

    let save_result = cli::config::save_models_config(&config).map_err(|error| error.to_string());
    zeroize_provider_keys(&mut config);
    save_result?;
    if clears_default {
        settings.default_provider = None;
        settings.default_model = None;
        cli::settings::save_settings(&settings)?;
    }
    Ok(())
}

fn zeroize_provider_keys(config: &mut cli::config::ModelsConfig) {
    for provider in config.providers.values_mut() {
        if let Some(key) = provider.api_key.as_mut() {
            key.zeroize();
        }
    }
}

fn optional_string(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_owned())
}

fn valid_http_url(value: &str) -> bool {
    url::Url::parse(value).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|host| !host.is_empty() && host != ".")
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
    })
}
