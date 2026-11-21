use crate::language::{self, Language};
use app_agent::{ChatExtensionCommand, ChatResources};
use std::collections::BTreeSet;

const MAX_HELP_NAMES_PER_SECTION: usize = 32;
const MAX_HELP_COMMAND_NAME_CHARS: usize = 80;

const BUILTIN_COMMANDS: &[(&str, &str, &[&str])] = &[
    (
        "/clear, /new",
        "agent_chat_command_clear_description",
        &["clear", "new"],
    ),
    (
        "/exit, /quit, /q",
        "agent_chat_command_exit_description",
        &["exit", "quit", "q"],
    ),
    (
        "/model, /m [provider/model|search query]",
        "agent_chat_command_model_description",
        &["model", "m"],
    ),
    (
        "/provider [id|display name|add|remove <id>]",
        "agent_chat_command_provider_description",
        &["provider"],
    ),
    (
        "/settings",
        "agent_chat_command_settings_description",
        &["settings"],
    ),
    (
        "/images",
        "agent_chat_command_images_description",
        &["images"],
    ),
    ("/tools", "agent_chat_command_tools_description", &["tools"]),
    (
        "/scoped-models",
        "agent_chat_scoped_models_description",
        &["scoped-models"],
    ),
    ("/hotkeys", "agent_chat_command_hotkeys_title", &["hotkeys"]),
    (
        "/history [older|newer|latest]",
        "agent_chat_command_history_description",
        &["history"],
    ),
    (
        "/thinking, /think [level]",
        "agent_chat_command_thinking_description",
        &["thinking", "think"],
    ),
    ("/usage", "agent_chat_command_usage_description", &["usage"]),
    ("/copy", "agent_chat_command_copy_description", &["copy"]),
    (
        "/export [md|markdown|html|jsonl]",
        "agent_chat_export",
        &["export"],
    ),
    (
        "/import [session.jsonl]",
        "agent_chat_command_import_description",
        &["import"],
    ),
    ("/share", "agent_chat_command_share_description", &["share"]),
    (
        "/name <name>",
        "agent_chat_command_name_description",
        &["name"],
    ),
    ("/compact", "agent_chat_compact_hint", &["compact"]),
    (
        "/context",
        "agent_chat_command_context_description",
        &["context"],
    ),
    (
        "/version, /v",
        "agent_chat_command_version_description",
        &["version", "v"],
    ),
    (
        "/changelog [all]",
        "agent_chat_command_changelog_description",
        &["changelog"],
    ),
    (
        "/theme [system|light|dark]",
        "agent_chat_command_theme_description",
        &["theme"],
    ),
    (
        "/trust [yes|no|clear]",
        "agent_chat_command_trust_description",
        &["trust"],
    ),
    (
        "/login [provider]",
        "agent_chat_command_login_description",
        &["login"],
    ),
    (
        "/logout [provider]",
        "agent_chat_command_logout_description",
        &["logout"],
    ),
    (
        "/skills [name] [instructions]",
        "agent_chat_command_skill_description",
        &["skills"],
    ),
    (
        "/fork, /clone",
        "agent_chat_fork_session_hint",
        &["fork", "clone"],
    ),
    (
        "/session, /resume",
        "agent_chat_command_session_description",
        &["session", "resume"],
    ),
    ("/tree", "agent_chat_tree_browse", &["tree"]),
    (
        "/help, /?",
        "agent_chat_command_help_description",
        &["help", "?"],
    ),
    (
        "/reload",
        "agent_chat_command_reload_description",
        &["reload"],
    ),
];

pub(super) fn build_help_markdown(
    language: Language,
    extension_commands: &[ChatExtensionCommand],
    resources: &ChatResources,
) -> String {
    let mut markdown = String::new();
    markdown.push_str(language::text(language, "agent_chat_command_help_intro"));
    markdown.push_str("\n\n## ");
    markdown.push_str(language::text(language, "agent_chat_command_help_builtins"));
    markdown.push('\n');

    let mut seen = BTreeSet::new();
    for (syntax, description_key, names) in BUILTIN_COMMANDS {
        markdown.push_str("- `");
        markdown.push_str(syntax);
        markdown.push_str("` — ");
        markdown.push_str(language::text(language, description_key));
        markdown.push('\n');
        seen.extend(names.iter().map(|name| (*name).to_owned()));
    }

    let extension_names = extension_commands
        .iter()
        .take(MAX_HELP_NAMES_PER_SECTION.saturating_add(1))
        .map(|command| command.name.clone())
        .collect();
    append_dynamic_section(
        &mut markdown,
        language,
        &mut seen,
        "agent_chat_command_help_extensions",
        extension_names,
    );

    let template_names = resources
        .prompt_templates
        .iter()
        .take(MAX_HELP_NAMES_PER_SECTION.saturating_add(1))
        .map(|template| template.name.clone())
        .collect();
    append_dynamic_section(
        &mut markdown,
        language,
        &mut seen,
        "agent_chat_command_help_templates",
        template_names,
    );

    let skill_names = resources
        .skills
        .iter()
        .take(MAX_HELP_NAMES_PER_SECTION.saturating_add(1))
        .map(|skill| format!("skill:{}", skill.name))
        .collect();
    append_dynamic_section(
        &mut markdown,
        language,
        &mut seen,
        "agent_chat_command_help_skills",
        skill_names,
    );
    markdown
}

fn append_dynamic_section(
    markdown: &mut String,
    language: Language,
    seen: &mut BTreeSet<String>,
    heading_key: &str,
    names: Vec<String>,
) {
    let mut rows = Vec::new();
    let mut omitted = names.len() > MAX_HELP_NAMES_PER_SECTION;
    for name in names.into_iter().take(MAX_HELP_NAMES_PER_SECTION) {
        let Some(name) = safe_command_name(&name) else {
            omitted = true;
            continue;
        };
        let canonical = name.trim_start_matches('/').to_owned();
        if seen.contains(&canonical) || super::is_reserved_pi_builtin(&canonical) {
            continue;
        }
        seen.insert(canonical);
        rows.push(name);
    }
    if rows.is_empty() && !omitted {
        return;
    }

    markdown.push_str("\n## ");
    markdown.push_str(language::text(language, heading_key));
    markdown.push('\n');
    for name in rows {
        markdown.push_str("- `");
        markdown.push_str(&name);
        markdown.push_str("`\n");
    }
    if omitted {
        markdown.push_str("- ");
        markdown.push_str(language::text(
            language,
            "agent_chat_command_help_truncated",
        ));
        markdown.push('\n');
    }
}

fn safe_command_name(name: &str) -> Option<String> {
    let name = name.strip_prefix('/').unwrap_or(name);
    if name.is_empty() || name.chars().count() > MAX_HELP_COMMAND_NAME_CHARS {
        return None;
    }
    if !name.chars().all(|character| {
        character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.' | ':' | '/')
    }) {
        return None;
    }
    Some(format!("/{name}"))
}
