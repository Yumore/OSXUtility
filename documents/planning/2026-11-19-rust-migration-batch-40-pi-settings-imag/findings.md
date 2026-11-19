# Findings & Decisions

## Requirements
- Continue the active project-wide Rust migration without narrowing the overall goal to this bounded batch.
- Expose pinned pi-rust `/settings` and `/images` in the egui + Material chat, with Simplified Chinese, Traditional Chinese, and English.
- `/settings` must navigate to the existing Agent Settings view and must not mutate settings by itself.
- `/images` must offer show/hide choices, default to visible, and change only transcript preview rendering; do not remove or change image attachments sent to the model.
- Keep the image toggle in the live Material panel, matching upstream's TUI-scoped state. Do not add or run tests unless explicitly requested.

## Research Findings
- Pinned pi-rust source is at commit `668d7d7b570954715f7781bf22e005ad83d51b2e`; the upstream `/settings` command opens a settings selector and `/images` opens a Yes/No selector backed by live `TuiState.show_images`.
- Material chat already has a signal from `AgentChatPanel` to `AgentCatalogPanel` for navigating into the existing Agent Settings page.
- Batch 38 added bounded asynchronous previews in `agent_chat_ui.rs`; the image count is rendered independently, and previews are requested through `ImagePreviewCache::show` only after a message is no longer streaming.
- The built-in reservation list already includes `settings` and `images`, so unimplemented inputs are currently consumed by the generic unsupported-built-in path instead of reaching model prompts.
- `AgentChatPanel` derives `Default`; optional state is needed to preserve the default-visible behavior while keeping the toggle ephemeral.

## Research Findings
-

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a Material dialog with explicit show/hide choices and Done/Cancel controls. | It matches the upstream selector interaction and lets the user cancel without changing state. |
| Continue displaying the image-count summary when previews are hidden. | It distinguishes hidden previews from missing image attachments and leaves transcript metadata intact. |
| Show a localized visible/hidden notice after applying a choice. | The state change must still be clear when the current transcript has no images. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial focused `rustfmt --check` reported formatting differences in the new code. | Ran Rust 2021 rustfmt on the changed Rust files. |
| A broad source patch used stale layout context and did not apply. | Re-read the surrounding code and split the edit into smaller patches; no partial source changes were applied. |
| A combined command-routing patch missed the current dispatch context. | Applied attachment handling and command dispatch separately. |
| One exploratory `rg` command referenced a zsh glob with no matching file. | Switched to bounded searches using the existing source directories. |

## Resources
- Pinned upstream command implementations: `$CARGO_HOME/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/commands.rs`, `settings.rs`, and `selectors.rs`.
- Material chat and image preview: `runtimes/app-unified/src/features/agent/agent_chat_ui.rs` and `agent/image_preview.rs`.
- Material settings navigation: `runtimes/app-unified/src/features/agent/agent_catalog_ui.rs`.
- Existing Pi integration demand/logger: `documents/demands/2026-11-15-pi-rust-full-integration.md` and `documents/loggers/2026-11-15-pi-rust-integration.md`.

## Resources
-
