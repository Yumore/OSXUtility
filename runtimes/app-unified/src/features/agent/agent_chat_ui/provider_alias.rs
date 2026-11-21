use app_agent::{ai::Model, ConfiguredProvider};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProviderAliasError {
    NotFound,
    Ambiguous(Vec<String>),
}

pub(super) fn resolve_provider_alias(
    query: &str,
    models: &[Model],
    configured_providers: &[ConfiguredProvider],
) -> Result<String, ProviderAliasError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(ProviderAliasError::NotFound);
    }

    let provider_ids = models
        .iter()
        .map(|model| model.provider.clone())
        .chain(
            configured_providers
                .iter()
                .map(|provider| provider.id.clone()),
        )
        .filter(|id| !id.is_empty())
        .collect::<BTreeSet<_>>();

    if let Some(provider_id) = provider_ids.iter().find(|id| id.as_str() == query) {
        return Ok(provider_id.clone());
    }

    let provider_id_matches = provider_ids
        .iter()
        .filter(|id| id.eq_ignore_ascii_case(query))
        .cloned()
        .collect::<Vec<_>>();
    match provider_id_matches.as_slice() {
        [provider_id] => return Ok(provider_id.clone()),
        [] => {}
        _ => return Err(ProviderAliasError::Ambiguous(provider_id_matches)),
    }

    let aliases = provider_aliases(&provider_ids, configured_providers);
    let exact_matches = matching_provider_ids(&aliases, query, false);
    match exact_matches.as_slice() {
        [provider_id] => return Ok(provider_id.clone()),
        [] => {}
        _ => return Err(ProviderAliasError::Ambiguous(exact_matches)),
    }

    let case_insensitive_matches = matching_provider_ids(&aliases, query, true);
    match case_insensitive_matches.as_slice() {
        [provider_id] => Ok(provider_id.clone()),
        [] => Err(ProviderAliasError::NotFound),
        _ => Err(ProviderAliasError::Ambiguous(case_insensitive_matches)),
    }
}

fn provider_aliases(
    provider_ids: &BTreeSet<String>,
    configured_providers: &[ConfiguredProvider],
) -> Vec<(String, String)> {
    let mut aliases = Vec::new();
    for provider_id in provider_ids {
        let display_name = match provider_id.to_ascii_lowercase().as_str() {
            "anthropic" => Some("Anthropic"),
            "openai" => Some("OpenAI"),
            "openai-completions" => Some("OpenAI Completions"),
            "openai-responses" => Some("OpenAI Responses"),
            _ => None,
        };
        if let Some(display_name) = display_name {
            aliases.push((display_name.to_owned(), provider_id.clone()));
        }
    }
    for provider in configured_providers {
        let name = provider.name.trim();
        if !name.is_empty() && provider_ids.contains(&provider.id) {
            aliases.push((name.to_owned(), provider.id.clone()));
        }
    }
    aliases
}

fn matching_provider_ids(
    aliases: &[(String, String)],
    query: &str,
    case_insensitive: bool,
) -> Vec<String> {
    aliases
        .iter()
        .filter(|(alias, _)| {
            if case_insensitive {
                alias.eq_ignore_ascii_case(query)
            } else {
                alias == query
            }
        })
        .map(|(_, provider_id)| provider_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}
