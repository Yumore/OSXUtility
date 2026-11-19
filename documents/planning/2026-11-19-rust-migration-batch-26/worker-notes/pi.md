# Pi command parity lane

## Scope
Audit the next pinned pi-rust slash built-in after `/copy` and implement one bounded Material action only if it reuses an existing Rust session contract.

## Source evidence
- Pinned pi-rust `crates/rpi-cli/src/interactive_tui/commands.rs:680-700` registers `/name`; it trims arguments, shows usage when empty, and sends `SetSessionName(name)` otherwise. The main loop at `crates/rpi-cli/src/interactive_tui.rs:3410-3427` calls `harness.session().set_name(Some(&name)).await`, updates the visible footer name after success, and reports rename failure.
- The app already exposes `ChatClient::set_session_name(Option<String>)` at `runtimes/app-agent/src/chat.rs:730-740`; it limits names to 128 Unicode scalar values and rejects control characters. `ChatEvent::SessionNameChanged` updates the Material name field and saved value (`agent_chat_ui.rs:4719-4730`).
- The existing Material name field is disabled while session operations are unsafe, is hidden for ephemeral sessions, and displays a spinner while a write is pending (`agent_chat_ui.rs:5378-5424`).

## Changes
- Routed `/name <display name>` to the existing `ChatClient::set_session_name` action. Empty arguments show localized usage; ephemeral sessions show a localized unavailable notice. Session mutation uses the existing `can_manage_session` guard and rejects a second rename while `session_name_saving` is true.
- On successful enqueue, the existing Material name field reflects the requested value and its existing spinner/event flow completes the update. The API still owns the 128-character/control-character validation.
- `/name` is already in the reserved pi-rust built-in set. It is routed before the unsupported-built-in fallback, included in autocomplete, and accepted with attachments so the action does not accidentally send the slash draft as a prompt or discard pending attachments.
- Root-owned locale keys to add: `agent_chat_command_name_description`, `agent_chat_command_name_usage`, `agent_chat_command_name_ephemeral`. The shared locale catalog and central demand/logger/plan documents were not edited in this lane.
- Modified code: `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`, `runtimes/app-unified/src/features/agent/agent_chat_ui/extension_command_autocomplete.rs`.

## Validation and limits
- Rust 2021 `rustfmt --check` passed for both changed files; `git diff --check` passed.
- No build or tests were run, per task instructions. Session rename persistence, UI feedback, and busy/ephemeral guard behavior were not exercised at runtime.
