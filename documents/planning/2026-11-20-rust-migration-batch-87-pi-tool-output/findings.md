# Findings & Decisions

## Requirements
- Preserve the pinned upstream behavior: `app.tools.expand` (default Ctrl+O) toggles tool output visibility. It is not the tools selector.
- Keep the display preference across navigation in its session and restore it when that session is reopened, matching upstream `display.tool_outputs_expanded` semantics.
- Render persisted tool results in the shared Rust egui Material transcript and preserve their error state and tool identity.

## Research Findings
- `app-agent::history_from_entries` follows the persisted session chain and currently maps `AgentMessage::ToolResult(_)` to `None`, so historical tool outputs disappear from the Rust transcript.
- `ChatMessage` currently stores only role, text, thinking, images, and optional extension render data. The egui transcript iterates `self.messages`; its live streaming event updates only text and thinking. `Finished` refreshes persisted history.
- The pinned upstream source is cached at `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7`; upstream commit `668d7d7b570954715f7781bf22e005ad83d51b2e`; license/notice already tracked.
- Current app-agent events include `ToolApprovalRequired` and extension tool activity, but no first-party tool-result presentation event.
- Pinned upstream `AgentEvent` already provides `ToolExecutionStart`, `ToolExecutionUpdate`, and `ToolExecutionEnd` with tool ID/name, arguments, partial/final result, and error state. The current app-agent event loop handles only user message start and assistant message update, then discards the rest.
- Upstream shortcut ID is `app.tools.expand`; the input handler toggles shared UI state, saves session key `display.tool_outputs_expanded`, and applies the value to tool execution components in history.
- Upstream `ToolExecutionComponent` carries arguments, result, status, expansion state, and specialized rendering; a Rust Material equivalent can preserve the output first without porting terminal styling or tool-specific diff panels.
- `ToolExecutionEnd` omits arguments while start/update carry them; the UI must retain arguments captured from earlier snapshots. Persisted history can recover them by matching `ToolCall.id` to `ToolResultMessage.tool_call_id`.
- Existing app-agent session values provide the persistence seam (`AgentSession::value` / `set_value`); use `display.tool_outputs_expanded` with a default of false and emit a result event so the UI can handle write failure.
- Upstream tool output rendering removes ANSI escape sequences, normalizes line endings and tabs, and drops control characters. The Rust adapter uses the pinned `rpi-tui::ansi::strip_ansi` implementation and applies the same display cleanup before sending output to egui.
- `ToolResultMessage.details.markdown` controls whether upstream renders tool output as Markdown; retain this flag so plain tool output stays monospace while opted-in output uses Markdown.
- Upstream ordinary tool panels replace partial output snapshots. The pinned `BashExecutionComponent::append_output` method also replaces its contents because each bash update is the complete output captured so far; completion finalizes status and truncation while retaining that streamed display. Use the final bash result only when no output snapshot was observed.
- Specialized upstream presentation remains outside this batch: terminal-style Bash controls/truncation, edit diff views, plan/todo aggregation, and tool-specific skill panels. The current Material cards retain generic arguments/output/status and are the shared baseline for those follow-up ports.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Model output expansion as transcript display state and keep it independent of tool selection. | Preserves the upstream shortcut meaning and avoids mapping Ctrl+O to a different action. |
| Convert persisted ToolResult entries into explicit chat messages with sanitized text/image handling. | The current history path discards these entries; explicit fields retain error and tool identity. |
| Carry start/update/end events through app-agent so active tool execution is visible before the request finishes. | Persisted history alone would hide output until `Finished` and would not match the live upstream interaction. |
| Render tool output inside the existing Material transcript card and show a short sanitized preview while collapsed. | Reuses transcript paging and theme layout while keeping large output bounded in collapsed view. |

## Resources
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- Pinned upstream `crates/rpi-tui/src/keybindings.rs` and tool execution component in the Cargo git checkout.

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial plan patch expected a different generated template. | Inspected the generated template and applied a structure-preserving patch. |
