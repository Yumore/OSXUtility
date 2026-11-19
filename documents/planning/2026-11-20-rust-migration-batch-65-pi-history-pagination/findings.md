# Findings & Decisions

## Requirements
- Implement pi-rust's `/history [older|newer|latest]` transcript navigation in the native Rust Material UI.
- `older` defaults when there is no argument; reject other arguments with the localized usage hint.
- Keep the current branch and complete message data intact. Session or branch replacement and newly submitted messages return the view to latest.
- Avoid switching pages during an active response or queued submission so visible history cannot hide in-flight work.
- Localize visible controls and notices in Simplified Chinese, Traditional Chinese and English.
- Do not add or run tests unless explicitly requested.

## Research Findings
- Pinned pi-rust revision: `668d7d7b570954715f7781bf22e005ad83d51b2e`.
- Upstream `HistoryCommand` parses empty/`older`, `newer`, and `latest`; invalid arguments show `/history [older|newer|latest]`.
- Upstream resident history queries bounded branch pages with a default maximum of 50 entries and 4 MiB, pins a branch leaf for the page sequence, rejects stale branch reads, and refuses navigation when unsaved state exists.
- The Material UI already parses the command and supports those argument strings, but maps `older`/`newer` to one-viewport scroll offsets. The app already loads the full current branch into `ChatMessage` history, so UI slicing can provide directional transcript pages without changing persistence.
- The Material page implementation will count visible `ChatMessage` values rather than all raw pi-rust entries (which include metadata variants hidden from this chat view). It does not reduce current transcript memory use.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use pages of 50 rendered chat messages, with page index 0 as latest. | Matches the upstream default page size for visible conversational content. |
| Keep all `messages` and rendered caches intact; render only the active page range. | Copying or mutating the underlying transcript could break sharing, export, prompt history, and event indexing. |
| Disable page controls while generation or a queued submission is active. | Preserve visibility of streaming and pending work. |
| Set page index to latest whenever history/session replacement or a new message is published. | Prevent stale page offsets from obscuring the active conversation. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned pi-rust `crates/rpi-cli/src/interactive_tui/commands.rs` and `history.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
