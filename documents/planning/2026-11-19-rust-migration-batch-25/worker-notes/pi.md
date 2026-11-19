# Pi command parity lane

## Scope
Compare remaining pinned pi-rust slash built-ins against the Material chat command router and implement one exact, low-risk action using an existing Rust UI capability.

## Source evidence
- Pinned upstream `rpi-cli` registers `/copy` in `crates/rpi-cli/src/interactive_tui/commands.rs:411-422,932`; the command ignores arguments and emits `TuiMessage::Copy`.
- The handler in `crates/rpi-cli/src/interactive_tui.rs:3370-3372` calls `copy_last_assistant`. `crates/rpi-cli/src/interactive_tui/run.rs:454-479` copies cached last assistant text, shows an empty-state notice when there is no response, and falls back to a short text preview if the clipboard is unavailable.
- The Material chat already retains assistant messages in `AgentChatPanel.messages`; egui's `Context::copy_text` is used by other app features and requires no new clipboard dependency.

## Changes
- Added `/copy` to the Pi built-in router and slash suggestions. It ignores arguments, copies the latest nonempty assistant text with `egui::Context::copy_text`, and reports separate localized states for copy requested, no reply, and missing UI clipboard context.
- The command name was already reserved in `is_reserved_pi_builtin`; the specific route is handled before the reserved-command fallback. It is allowed with attachments and leaves them in the draft, following the existing slash-command attachment behavior.
- Root-owned locale keys to add: `agent_chat_command_copy_description`, `agent_chat_command_copy_requested`, `agent_chat_command_copy_empty`, `agent_chat_command_copy_unavailable`. No shared language file was modified in this lane.
- Modified code: `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`, `runtimes/app-unified/src/features/agent/agent_chat_ui/extension_command_autocomplete.rs`.

## Validation and limits
- Rust 2021 `rustfmt --check` passed for both changed files; `git diff --check` passed.
- No tests or build were run, per task instructions. Clipboard output has no egui acknowledgement, so the success notice says the copy was requested; actual OS clipboard behavior and UI were not exercised.
- The upstream fallback prints a preview in the transcript when no clipboard is available. The Material slice reports that no clipboard context is available rather than adding raw assistant text to chat history.
