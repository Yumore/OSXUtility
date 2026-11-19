# Findings & Decisions

## Requirements
- Keep the active objective intact: complete project-wide Rust migration while preserving the unified egui + Material UI, cross-platform behavior, and feature parity; remove legacy first-party components only after parity and reachability review.
- This batch continues the pi-rust Material parity goal; source evidence and scope must be rechecked against the pinned upstream before editing.
- Preserve three-language localization (Simplified Chinese, Traditional Chinese, English) and never report unverified UI/runtime behavior as validated.

## Research Findings
- Current repository state at task start: `main` and `origin/main` are synchronized at `6aac8e9ccf961606d0bc93699f442a78b115ad22`; worktree is clean.
- The old Batch 22 logger's `/thinking` remaining-gap list is stale for current code: `ChatSlashCommand::Thinking` already opens a model-supported selector or accepts a recognized direct level, and help/autocomplete include `/thinking` and `/think`.
- Pinned pi-rust `668d7d7` already implements `/settings` row `hide-thinking`: it updates `TuiState`, writes `settings.hide_thinking_block`, and applies visibility immediately. Startup precedence is trusted project setting, global setting, then `false` (thinking visible).
- The current app uses Pi's shared global `Settings` load/save API; project-specific settings are trust-gated upstream. This slice will first preserve the global hide setting and must not claim project-override parity unless a safe existing app API is found.
- Current unified Material `ChatMessage` retains only flattened `text` and `images`; `Content::text_only` explicitly drops `Thinking`, so neither restored nor live thinking blocks are rendered and there is no Material visibility preference.
- Live AgentEvent updates currently become `ChatEvent::Streaming(String)` from `Content::text_only`; this loses thinking before the UI can render it. Persisted history is projected in `history_from_entries` and has the same loss.
- `AgentChatPanel` already has a live image-preview toggle and existing Pi settings load/save calls in the same chat UI, providing nearby patterns for a localized Material control.
- The UI knows the active workspace and trust decision. pi-rust exposes `load_active_project_settings`, `load_project_settings_for_write`, and `save_project_settings`; upstream uses a trusted project override before the global `hide_thinking_block` value. The Material control can preserve this precedence, updating an existing project override only when one is present and otherwise saving the global setting.
- `MarkdownMessage` can render a separate bounded text channel while retaining the existing assistant text and image rendering. Thinking visibility can therefore change immediately for both historical and live assistant messages without changing model generation settings.
- Initial exploration used two non-existent guessed source paths and one unquoted zsh wildcard; these were replaced with `rg --files`/fixed-path searches. One JS tool orchestration call had a syntax error and was rerun with corrected, independent calls. No project source files were changed by those failed reads.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Retarget this slice from the already-implemented `/thinking` command to missing `hide-thinking` display parity. | The original command gap was stale; porting the actual missing setting advances feature parity without duplicating current code. |
| Keep visibility separate from the model's thinking-level selector. | Upstream treats `hide-thinking` as a transcript display setting, not a generation-depth change. |
| Preserve thinking as a separate typed message field while keeping visible assistant text unchanged. | Upstream `Content::text_only` intentionally drops Thinking blocks; the Material renderer needs both channels to support source-equivalent hide/show behavior. |
| Resolve trusted project `hide_thinking_block` before the global value; save back to the project only when it already has an explicit override, otherwise save globally. | Matches pi-rust visibility precedence while avoiding unexpected project config creation from a display toggle. |
| Display thinking in a separate Material subsection after assistant text. | This preserves the content and toggle behavior; current unified transcript models text and images separately and do not preserve mixed block ordering. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
