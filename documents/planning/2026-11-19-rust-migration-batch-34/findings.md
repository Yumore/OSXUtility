# Findings & Decisions

## Requirements

- Continue the full-project Rust migration and the pinned pi-rust feature integration.
- Map the existing Pi `/reload` built-in to Material chat.
- Use the existing `ChatClient::reload_resources` request and Resources UI progress/result behavior.
- Permit reload only when the chat satisfies its existing idle/manage-turn conditions.
- Show the Resources section after command dispatch and reuse its localized busy/result states.
- Add `/reload` autocomplete and list it in `/help`.
- Support Simplified Chinese, Traditional Chinese, and English.
- Do not add or run tests unless explicitly requested.

## Research Findings

- `chat_slash_command_invocation` routes names reserved by `is_reserved_pi_builtin` to `UnsupportedBuiltin`; `reload` is currently in that reserved list.
- `ChatClient::reload_resources` sends the existing `ChatCommand::ReloadResources` request.
- The Resources panel already exposes a reload button, an in-progress spinner, an idle-only rejection warning, a localized completion/warning/error summary, and bounded detail display.
- `can_manage_turn()` is used to enable the Resources panel reload button and includes all running, pending, approval, and OAuth states.
- The `/help` card lists Material-mapped commands from `agent_chat_ui/help.rs`; `/reload` must be added there if it becomes supported.
- No additional subprocess, file write, or policy bypass is needed for this slash mapping.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Share the existing start-reload operation between the Resources button and slash command. | Prevents command and UI paths from diverging in state reset and error handling. |
| On a busy slash request, open Resources and set its existing idle-only rejection state. | Preserves the current user-facing safety rule and makes the reason visible. |
| When a reload is already in progress, show the existing spinner without queueing a second request. | Avoids duplicate/re-entrant reload commands. |

## Resources

- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui/help.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui/extension_command_autocomplete.rs`
- `runtimes/app-agent/src/chat.rs`
