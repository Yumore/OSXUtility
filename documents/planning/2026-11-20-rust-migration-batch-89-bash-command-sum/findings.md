# Findings & Decisions

## Requirements
- The pi-rust Bash tool card should identify the command while its output is collapsed.
- Keep the complete command in the existing expanded argument JSON; do not alter execution arguments or session storage.
- Remove control and ANSI sequences from the preview and cap its rendered length.
- Localize any added label in Simplified Chinese, Traditional Chinese, and English.

## Research Findings
- Batch 88 added structured Bash status/truncation metadata but the Material header still only shows the tool name and generic status. Arguments appear only after global expansion.
- The command is already present in `ChatToolExecution.arguments` as upstream tool-call JSON, including in live events and persisted history.
- Pinned upstream TUI uses a dedicated Bash execution component with `$ {command}` in its header. Its generic `parse_args_summary("bash", ...)` returns the complete command string.
- Material currently shows the generic tool name/status and only reveals argument JSON when all tool outputs are expanded. A per-card collapsed preview can expose the command without changing the persisted arguments or global expansion shortcut.
- The Rust adapter already imports `rpi_tui::ansi::strip_ansi` to clean tool result output; apply the same pinned sanitizer to the command preview, collapse whitespace to one line, cap at 240 Unicode characters, and keep full arguments available when expanded.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Parse the command from existing JSON arguments in the Rust UI; do not add another persisted field. | Avoids duplicating state and keeps history compatibility unchanged. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned upstream `crates/rpi-tui/src/bash_execution.rs`
- Pinned upstream `crates/rpi-tui/src/tool_execution.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
