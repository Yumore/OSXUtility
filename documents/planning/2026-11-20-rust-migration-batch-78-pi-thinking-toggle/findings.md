# Findings & Decisions

## Requirements
- User asks the broader migration to continue until the project is fully Rust; this batch is a focused pi-rust Material parity slice.

## Research Findings
- The pi-rust integration demand records `app.thinking.toggle` as writing per-session `display.hide_thinking`, while current Material visibility state uses global/project `hide_thinking_block`.
- Existing Rust surfaces include app-agent `ChatSession` and a Material thinking visibility control. Relevant files: `runtimes/app-agent/src/chat.rs`, `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`.
- Cargo.lock pins `rpi-cli` to revision `668d7d7b570954715f7781bf22e005ad83d51b2e`. Upstream loads session values after project/global startup defaults, so a session override wins when present.
- Upstream shortcut writes the toggle to `SessionValues` under `display.hide_thinking`; the exact mutation is in pinned `crates/rpi-cli/src/interactive_tui.rs` near the keybinding dispatch. This is durable session state, not only transient UI state.
- The upstream `rpi_harness::session::SessionValueWriter` persists values by appending the reserved `rpi.value` custom entry; reads resolve latest-wins and preserve JSONL append-only semantics. The TUI loads that value after settings and uses it as the effective display state.
- `app-agent` sends an initial `ChatEvent::Ready` with session history and other session state; Material currently resolves thinking visibility directly from project/global settings and saves checkbox changes back to those settings. No session-level display override is currently present in these app structures.
- The upstream product-layer `cli::agent_session::AgentSession` already exposes durable `value` and `set_value` helpers backed by `SessionValues`/`SessionValueWriter`; app-agent owns this session type. The underlying writer exposes tombstone deletion, but the product layer has no delete convenience method, so app-agent calls `SessionValueWriter::delete` directly.
- Implementation: add optional session hide value to Ready and forked-session events, persist set/reset commands in app-agent, apply the session override over the base preference, and add a reset-to-default action. The existing global/project control remains the default editor.
- The pinned upstream default is Ctrl+T on all targets (`rpi-tui/src/keybindings.rs`); upstream persists each toggle and restores it on resume. The shortcut parser is `runtimes/app-unified/src/features/agent/agent_chat_ui/chat_key_bindings.rs`; `/hotkeys` uses the existing three-language output path.
- Implemented and reviewed: session override > trusted project default > global default > visible; setting the session value uses AgentSession `set_value`, reset uses `SessionValueWriter::delete` tombstones. Resume and fork event payloads refresh the override. The chat key consumes Ctrl+T only with composer focus and closed model/thinking/tool/image/OAuth overlays, and can update during a streaming response.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Keep global/project visibility as the default and session `display.hide_thinking` as an override | Matches pinned pi-rust precedence and preserves the current default preference control. |
| Clear overrides using `SessionValueWriter` tombstones | Removes the current session's override and restores inherited project/global behavior. |
| Keep default preference checkbox distinct from session override | The checkbox edits the existing project/global default; a session override indicator and reset action make precedence visible and reversible. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned upstream: <https://github.com/bigfish1913/pi-rust>, revision `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT; license and notice are already tracked per the integration demand).
