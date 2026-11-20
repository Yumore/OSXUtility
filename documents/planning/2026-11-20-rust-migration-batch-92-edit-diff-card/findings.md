# Findings & Decisions

## Requirements
- Render `edit` tool diffs from `details.diff` in the Material transcript.
- Show a compact preview while collapsed and more lines while expanded using the existing session preference.
- Keep additions, removals, and context visually distinct under both Material themes.
- Ignore diff payloads on other tool names and preserve existing output behavior.

## Research Findings
- The pinned `rpi-cli::transcript_view::apply_edit_diff` attaches `details.diff` only to `edit` calls.
- The pinned `rpi-tui` tool panel renders six diff rows while collapsed and up to forty when expanded.
- The upstream diff formatter is terminal ANSI-specific. The egui Material UI should render the raw display-diff rows with semantic colors instead.
- Tool result `details` are available in both history reconstruction and live update/end events; an end event may omit call arguments, so UI merging must retain the prior diff when the next record has none.
- `app-material` currently exposes light/dark theme palettes but no diff-specific semantic colors.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Carry a sanitized `ChatEditDiff` in `ChatToolExecution`, rejecting inputs above 1 MiB and retaining at most 40 rows of 300 characters plus the total row count. | Bounds per-message memory while preserving preview and hidden-row information. |
| Render at most 6/40 retained rows. | Matches upstream preview limits and prevents a single long line from overwhelming the UI. |
| Add light/dark green and red semantic colors to app-material. | Avoids hard-coded light-theme colors in the chat panel. |

## Resources
- Pinned upstream `crates/rpi-cli/src/transcript_view.rs`
- Pinned upstream `crates/rpi-tui/src/tool_execution.rs`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-material/src/lib.rs`

## Implementation Checkpoint
- app-agent extracts `details.diff` only for `edit`, strips ANSI/control characters, normalizes line endings, and stores up to 40 truncated rows.
- app-material exposes theme-specific added/removed colors for both light and dark Material themes.
- The Material card renders six rows collapsed and forty expanded with a localized hidden-row count. Event merging retains earlier diff details when a follow-up event omits them.
- Focused rustfmt and locked offline host `cargo check` pass. No tests or runtime UI validation were performed.
