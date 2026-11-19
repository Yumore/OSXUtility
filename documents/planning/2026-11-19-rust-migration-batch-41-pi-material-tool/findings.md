# Findings & Decisions

## Requirements
- Continue the active project-wide migration in bounded batches; this batch covers pinned pi-rust `/tools` in the existing Rust Material chat.
- Preserve Simplified Chinese, Traditional Chinese, English, tool approval behavior, and session scope. Do not change global defaults, add/run tests, or remove legacy/upstream sources.

## Research Findings
- The Batch 15 no-default-download-roots prompt already uses `download_organizer_no_download_roots`, and the shared catalog contains all three language entries; its correction was committed and pushed earlier. Batch 15 is closed.
- The pinned pi-rust source commit is `668d7d7b570954715f7781bf22e005ad83d51b2e`. Its `/tools` command opens a one-choice selector over five built-in tools (`read`, `bash`, `edit`, `write`, `docs`), toggles the selected name in the live lane's active list, and reports the resulting active list.
- An empty upstream active-tools list is a sentinel meaning all registered tools are enabled. The selector works on the five CLI names only; application tools and extension/plugin names must remain preserved.
- `runtimes/app-agent/src/chat.rs` owns the `ChatClient` command/event channel and wraps tools in `ApprovalTool` before `harness.set_tools`. The pinned `AgentLane` exposes `get_active_tools` and `set_active_tools`, so toggles can update session state without rebuilding wrappers.
- The `AgentLane` setter rejects changes for exact-resource sessions; verify that app-created Material sessions do not use that mode and surface a localized error if the runtime still rejects a change.
- App chat startup builds a fresh pi-rust session from `Args`, installs its tools through `install_approved_tools` and `harness.set_tools`, and does not call `seal_resources`; the live setter is available for these sessions.
- `AgentHarness::get_tools()` returns a clone of all registered wrapped tools. A worker snapshot can return both registered and active names; if the active list is empty, expand the upstream default-all sentinel to all registered names before UI editing.
- App-specific names such as `durable`, `ls`, `grep`, `find`, and Windows-only `powershell` are additional registered tools. The Material selector will display only the five upstream names and submit the complete resulting active list so these additional tools remain unchanged.
- Independent review found that the active-turn composer routes text only through steering/follow-up, which would queue `/tools` as model input. The active-turn queue submission path now dispatches a pure `/tools` command to the selector when no attachments are present; attachment-bearing messages retain their original queue behavior.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Change only the current Material chat session's active built-in tools. | Upstream `/tools` is a live lane/session toggle, distinct from persistent default tool settings. |
| Preserve the original wrapped tool definitions and extension tools across toggles. | Rebuilding raw definitions can bypass approval wrappers or discard extensions. |
| Modify only the five names exported by pinned pi-rust `BUILTIN_TOOL_NAMES`; retain all other active names verbatim. | Upstream selector omits additional registered tools, and the app's extension tools remain under their existing permission model. |
| Treat an empty active list as all registered names when loading the Material selector. | This is the upstream harness default sentinel; expanding against `get_tools()` keeps app-specific and extension tools enabled when a visible built-in is toggled. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- Pinned pi-rust checkout: `$CARGO_HOME/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/commands.rs` and `selectors.rs`
