# Findings & Decisions

## Requirements

- Continue the full-project Rust migration and pinned pi-rust integration.
- Replace the current unavailable notice for `/help` and `/?` with an informative Material UI help result.
- List mapped built-in slash commands and active-session extension, skill, and prompt-template commands.
- Keep command availability accurate; do not imply unsupported pi-rust CLI built-ins are implemented.
- Render dynamic labels safely and within a bounded amount of UI output.
- Support Simplified Chinese, Traditional Chinese, and English.
- Do not add or run tests unless explicitly requested.

## Research Findings

- `chat_slash_command_invocation` already recognizes `/help` and `/?`, but the dispatch branch sets `agent_chat_command_help_unavailable`.
- `ExtensionCommandAutocomplete` lists mapped built-ins, current native extension commands, prompt templates, and generated `skill:<name>` commands. `/help` is not yet in its built-in suggestions.
- `UnifiedApp` holds the active `ChatResources` and extension command list; the command handler can construct a report without another runtime request.
- Existing `command_markdown` is rendered in a bounded 320 px Material card and is already used for changelog output.
- Existing locale keys cover descriptions for most mapped built-in commands, so the help builder can reuse them.
- The Pi integration demand still records complete help as open; several other pi-rust CLI commands remain unavailable and must not be conflated with this help slice.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Present only Material-mapped built-ins and active-session dynamic commands. | Accurately reflects what users can execute in this app. |
| Omit extension and resource descriptions from Markdown output. | Dynamic metadata is plugin-controlled and unnecessary for basic discovery. |
| Sanitize and cap dynamic command labels and total help rows. | Prevent malformed or excessive metadata from expanding the UI unexpectedly. |
| Keep `/help` as a local read-only UI action. | It should not enter model prompt history or mutate session state. |

## Resources

- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui/extension_command_autocomplete.rs`
- `runtimes/app-agent/src/chat.rs`
- `documents/demands/2026-11-15-pi-rust-full-integration.md`
