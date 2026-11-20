# Findings & Decisions

## Requirements
- Add the pinned pi-rust current plan and todo summaries to the Rust Material chat.
- Update a single current plan panel from successful `plan_mode_start` / `plan_mode_complete` tool results and `/plan` extension command results; update a single todo panel from successful `todo` results.
- Restore state from the active branch after initial session open, history navigation, and fork; recognize `plan-mode`, `todo`, and legacy `todo-state` entries and replay in sequence order.
- Preserve normal failed tool cards and command errors. Ignore malformed/failed state updates instead of replacing good state.
- Bound extension-controlled plan text, todo row count, each todo label/status, and aggregate content before sending state to Material.
- Keep changes within app-agent, Material agent chat, agent-chat localization, and `documents/`; do not alter CleanAD/Kudu work, commit, push, or run tests.

## Research Findings
- Pinned source is `bigfish1913/pi-rust` revision `668d7d7b570954715f7781bf22e005ad83d51b2e` from workspace `Cargo.toml`.
- Latest Pi demand row (`documents/demands/2026-11-15-pi-rust-full-integration.md:32`) lists plan/todo summary as an open TUI parity gap. Batch 90-92 respectively address argument summaries, skill cards, and edit diffs; none adds plan/todo state.
- Upstream live path: `rpi-cli/src/transcript_view.rs::tool_end` intercepts successful `plan_mode_start`, `plan_mode_complete`, and `todo`, using `update_plan_panel` / `update_todo_list` to maintain a single current panel. Plan fields are `details.kind == "plan"`, `active`, optional `plan`, and optional `expanded`; todo fields are `details.todos[]` with `text`, `done`, or `status`.
- Upstream `/plan` extension command path invokes `update_plan_panel` from `interactive_tui/extensions.rs::handle_extension_ui_result`, so Material command results must feed the same reducer.
- Upstream restore path `interactive_tui/sessions.rs::restore_history_panels` fetches latest current-branch entries for `plan-mode`, `todo`, and `todo-state`, then replays by entry sequence so the latest legacy/new todo state wins.
- Current app-agent `run_chat` maps all live tool events into generic `ChatToolExecution`; there is no typed plan/todo state in `ChatEvent::Ready` or `Navigated`. `history_from_entries` explicitly filters `plan-mode`, `todo`, and `todo-state`. Material displays generic tool cards only; no plan/todo aggregate reducer exists in `runtimes/app-unified/src`.
- Lifecycle hooks already share a simple source of truth: initial Ready, Compacted, Navigated, and SessionForked each read `session.entries()` plus `session.tip_id()` before reconstructing history. `history_from_entries` walks `parent_id` from the active tip and reverses to chronological order. A separate borrowed-entry reducer can replay only custom state on that active ancestry without querying the whole user directory or copying session entries.
- `/plan` command results arrive through the existing `ChatEvent::ExtensionCommandResult { name, result }`. The same validated `details` parser can turn a recognized successful message result into a panel update while leaving selector/editor/error outputs unchanged.
- `ExtensionCommandResult` currently carries `Result<Option<Value>, String>` to Material, where all successful non-dialog values become visible output/Markdown. A valid plan state should update the shared panel and suppress only that recognized success message, while retaining command activity telemetry and all failures.
- Restore payloads need to ride the existing Ready, Compacted, Navigated, and SessionForked lifecycle events. The UI handles all four explicitly; resetting the state on each lifecycle transition is necessary so a branch/session switch cannot leak the prior branch's panel.
- The shared workspace contains unrelated uncommitted Kudu cleanup files and Android Batch 93 files. Preserve them exactly; restrict this task's edits to identified app-agent/agent-chat/localization/docs paths.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use a typed app-agent snapshot/event rather than embedding arbitrary custom JSON in Material state | Keeps validation and branch/session scoping at the app boundary and avoids coupling UI rendering to upstream TUI components. |
| Query latest custom entries on the active branch for each snapshot restore, then replay candidates by sequence | Mirrors upstream semantics and prevents older `todo-state` data from overwriting newer `todo` data. |
| Keep malformed, failed, or over-limit updates on the existing generic error/tool path | Avoids replacing a valid current panel with untrusted or incomplete state. |
| Implement Material-native cards with existing theme and agent-chat language table | Preserves the unified egui Material interface without importing terminal components. |
| Keep one `ChatPlanTodoState` with optional plan and todo snapshots; live events carry typed partial updates merged by app-agent | Mirrors one current panel per state kind and keeps parsing away from the UI. |
| Bound plans to 32 KiB and 256 lines; todo snapshots to 200 rows, 2 KiB per label, 32 bytes per status, and 64 KiB aggregate | Caps extension-controlled Material content before storing it in the panel state. |
| On restoration, walk parent IDs from the active tip, retain the latest ancestor entry of each supported custom type, then replay by sequence | Mirrors pi-rust's latest-per-type restore order while isolating branches. |

## Implementation and Review
- Live start/update events for plan/todo tools are suppressed; valid successful end results emit typed snapshots. Failed or malformed results continue through the existing generic tool-card path.
- Successful plan/todo ToolResult entries are excluded from transcript history only when the bounded `ChatPlanTodoUpdate` parser accepts their payload, avoiding duplicates while preserving malformed successes as ordinary tool cards. Failed tool results remain visible. Custom entries remain filtered from transcript history and are folded into the panel snapshot.
- `/plan` extension message results use the same bounded plan parser. A valid result updates the shared snapshot and clears its raw payload before sending the UI event; other command results/errors retain their prior behavior.
- Prompt completion re-reads `session.entries()` and `session.tip_id()` after draining pending upstream events. Finished carries the refreshed panel snapshot when the read succeeds; request-error completion emits a panel update from the same snapshot. Failed reads omit the update and preserve the current UI state.
- The Material panel uses the current Material card and Markdown renderer, caps internal scrolling, displays task statuses, and localizes labels to Simplified Chinese, Traditional Chinese, and English.
- Independent review confirmed active-tip ancestry is used instead of session-wide custom-entry search; latest entries are selected from tip toward root and replayed by sequence; branch changes replace the UI snapshot, including a default empty snapshot if navigation history cannot be reloaded; failed tool calls still produce failure cards; extension payload limits are applied before state reaches the panel. Follow-up review found `switch_session()` left the old panel visible while a new client started; it now clears synchronously before startup. A further review found `discard_pending_events()` could drop final tool events; prompt completion now replays persisted state after the drain on success and request failure, while failed entry/tip reads leave current state unchanged.
- No CleanAD/Kudu files were changed. Existing Batch93/95/96/97 and release packaging worktree changes were kept out of this task.

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
