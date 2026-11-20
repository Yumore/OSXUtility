# Findings & Decisions

## Requirements
- Show compact summaries for builtin `read`, `write`, `edit`, `ls`, `find`, `grep`, and `bash` calls where the pinned upstream provides a known field mapping.
- Sanitize control/ANSI text and cap summary size; unknown tools and malformed data must fall back safely.
- Keep the full argument JSON accessible when tool outputs are expanded and preserve the existing per-session expansion preference.
- Localize any added labels in Simplified Chinese, Traditional Chinese, and English.

## Research Findings
- Batch 89 adds a bounded Bash command preview only. Other tool cards still hide all argument context while collapsed.
- The pinned `rpi-tui` `parse_args_summary` helper formats builtin file, search, and shell tool arguments; unknown tool names fall back to the first string field, so call it only for an explicit allowlist.
- The helper is a private `tools` submodule inside public `tool_execution`; it cannot be called from app-agent without changing the pinned dependency. Port the narrow allowlisted field mapping locally instead. The pinned helper does not define a dedicated PowerShell summary.
- Pinned summary mappings are: `read`/`write`/`ls` → path; `find` → pattern plus path; `grep` → pattern, optional glob, path; `edit` → path plus edit count; `bash` → command. Its incomplete JSON fallback is not needed because the Rust agent emits a start event with the resolved call arguments; malformed/oversized JSON can simply omit the summary.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Port only the pinned upstream field mapping with serde_json and an explicit tool allowlist. | The upstream helper is private and its unknown-tool fallback can reveal arbitrary string arguments. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned upstream `crates/rpi-tui/src/tool_execution.rs`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`

## Implementation Review
Implementation checkpoint: the app-agent model now carries a bounded `arguments_summary` for allowlisted pi-rust builtin tools. The first UI search found two remaining Batch 89 Bash-only references in the Material card and event merge; both were replaced with the shared summary field while keeping Bash result metadata separate.

UI checkpoint: the Material transcript now renders the shared summary for any supported builtin while tool output is collapsed, uses localized `Arguments`/`Command` labels, and retains it across follow-up events that omit valid arguments. Repo-wide search found no remaining `command_preview` references.

Summary generation already drops missing/blank fields after whitespace normalization and caps the displayed text at 240 characters; oversized or malformed argument JSON yields no compact preview while the expanded JSON remains available.
