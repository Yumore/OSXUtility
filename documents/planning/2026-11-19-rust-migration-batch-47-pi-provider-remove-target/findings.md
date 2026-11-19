# Findings & Decisions

## Requirements

- `/provider remove <id>` must carry the target into the existing Material Provider Settings page.
- The configured provider should be selected so the existing visible confirmation names the requested provider.
- Removal must still require the existing explicit confirmation.
- Missing or ambiguous targets must not silently select a different provider; show feedback in Simplified Chinese, Traditional Chinese, and English.

## Research Findings

- Pinned pi-rust revision `668d7d7b570954715f7781bf22e005ad83d51b2e` handles `/provider remove <id>` by removing configuration immediately. The Material adaptation intentionally routes to settings and requires confirmation; preserve that safer visible flow.
- `AgentChatPanel` exposes only a boolean settings route today. `AgentCatalogPanel` owns both the chat and settings panels, so it can pass a one-shot target between them.
- `AgentSettingsPanel` loads configured providers asynchronously. It currently keeps a selected ID only if it exists in the loaded list, then otherwise selects the first provider. A command target must be kept separate from that fallback path to avoid accidental removal of the first provider.
- Existing settings removal sets `pending_provider_removal`, displays a confirmation row, and calls `remove_configured_provider` only after confirmation.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Add a one-shot requested provider ID to the Chat-to-Catalog handoff. | Keeps routing local to the existing Agent page without global state. |
| Store the requested target until async settings load completes, then exact/unique-case-insensitive match. | Makes the result independent of load timing while preserving provider identity. |
| On no match or ambiguity, keep current safe selection and display a three-language notice. | Prevents fallback to the first configured provider. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Planning skill scripts assume `.planning/`, while project instructions require `documents/planning/`. | Use the skill's shipped templates at the explicitly required path; no planning files created elsewhere. |

## Resources

- Pinned Pi source: `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/commands.rs`
- Chat handoff: `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- Settings/provider list: `runtimes/app-unified/src/features/agent/agent_catalog_ui.rs`, `agent_settings_ui.rs`
- Pi integration demand: `documents/demands/2026-11-15-pi-rust-full-integration.md`
