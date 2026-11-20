# Findings & Decisions

## Requirements
- Continue the active project-wide Rust migration; this batch is one feature slice and must not be represented as overall completion.
- Show elapsed duration for completed or failed Bash tool cards in the egui + Material chat, consistent with pinned pi-rust's Bash display.
- Keep the display in Simplified Chinese, Traditional Chinese, and English.
- Do not fabricate duration for historical tool results that lack an execution timestamp.
- Do not run tests unless explicitly requested; focused format, diff, and host compile checks are allowed.
- Preserve the unrelated pre-existing modification in `runtimes/app-integration/src/features/release/release_package.rs`.

## Research Findings
- Pinned upstream `rpi-tui::BashExecutionComponent` starts a monotonic timer when the Bash card is created and includes total elapsed time in its final status row when elapsed time exceeds 100 ms (`crates/rpi-tui/src/bash_execution.rs`).
- `app-agent` receives `AgentEvent::ToolExecutionStart` and `ToolExecutionEnd` with a stable tool-call ID. The event loop currently creates and updates `ChatToolExecution`, but `ChatBashToolDetails` has no duration field.
- Historical session projection calls `chat_tool_execution` with persisted result details. No elapsed field is currently stored in those details; duration must remain `None` there unless upstream records an authoritative value in future.
- The Material transcript already displays localized Bash status, exit code, failure kind, and truncated-output details in `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`; no UI framework or dependency change is required.
- A per-call start-time map is required because tool calls may overlap. Entries should be removed on completion to avoid retaining call state.
- Current worktree has only the pre-existing `release_package.rs` modification; `main` and `origin/main` were synchronized at B126 before this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Store a monotonic start instant by Bash tool-call ID and measure at `ToolExecutionEnd`. | It mirrors the visible tool-card lifecycle and handles parallel calls independently. |
| Add an optional execution duration to the ephemeral chat Bash detail model; leave it unset for history. | The session schema has no trustworthy historical duration to display. |
| Suppress values at or below 100 ms and format using the pinned upstream elapsed style. | Match upstream's final Bash status row. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The first local release compile exposed a merge guard reading `status` from Bash details. | Use the enclosing execution event's status so a new Running event cannot inherit an earlier call's duration; the subsequent x86_64 release build and app packaging passed. |
| The initial temporary planning cleanup command using `rm -rf` was rejected. | The command did not run; subsequent cleanup used `unlink` and `rmdir` only on generated temporary state. |
| The initializer truncated the generated slug, so the first guessed move path failed. | Reused the printed truncated ID and moved the initialized files to the required task-ID directory. |
| The initializer's active-plan pointer was absent during cleanup. | Confirmed the temporary `.planning` directory was empty and removed it with `rmdir`. |
| A broad plan patch did not match the generated template. | Reapplied the edits in smaller, exact sections. |

## Resources
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- pinned upstream `rpi-tui/src/bash_execution.rs` at pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT; license is already recorded by the project)
