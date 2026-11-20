# Findings & Decisions

## Requirements
- Display the pinned pi-rust Bash execution exit code and context-truncation status in the Material tool card.
- Keep streamed output snapshots unchanged and retain the already-shipped per-session/global tool output expansion behavior.
- Support persisted ToolResult history as well as live execution updates; localize new UI text in Simplified Chinese, Traditional Chinese, and English.

## Research Findings
- Batch 87 already carries tool output content and `details.markdown`, but does not retain Bash-specific exit code, truncation flag, or full-output path.
- Pinned `rpi-tui::BashExecutionComponent` displays exit code on failure and a truncation notice with the full-output file path; the repository's `rpi-tui` component is display-only and receives structured `BashToolDetails` at completion.
- `rpi-tools/src/tools/bash.rs` defines `BashToolDetails` with optional JSON keys `truncation`, `full_output_path`, `exit_code`, and `failure_kind`; truncation carries nested `truncated`, `truncated_by`, total/output line and byte counts, and configured limits. `failure_kind` serializes as `command_failed`, `cancelled`, `timeout`, or `tool_failed`.
- Live `ToolExecutionUpdate` exposes `partial_result.details`; `ToolExecutionEnd` exposes `result.details`. app-agent's harness stores the final result details in `ToolResultMessage.details`, and Batch 87 already reads that optional value in history mapping. One shared tolerant parser can cover all three paths.
- `BashToolDetails` derives `Serialize`; bash execution places its JSON value directly on `AgentToolResult.details`. The agent loop persists `Some(result.details.clone())` into `ToolResultMessage.details`, including structured failure results.
- The final bash output text may include an upstream-generated truncation notice, but the structured details remain the authoritative source for failure kind, exit code, and full output path.
- Keep the displayed path limited to the upstream-provided value and sanitize control characters; do not read or open the temporary file as part of this UI-only migration.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Render metadata as a small status line in the existing tool card. | Keeps the Material transcript layout and avoids recreating terminal-only controls in this scoped batch. |
| Display the path only when the structured truncation flag is true; never open/read it automatically. | Mirrors upstream disclosure while keeping this migration display-only and avoiding a new filesystem access path. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned upstream `crates/rpi-tools/src/tools/bash.rs`
- Pinned upstream `crates/rpi-tui/src/bash_execution.rs`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
