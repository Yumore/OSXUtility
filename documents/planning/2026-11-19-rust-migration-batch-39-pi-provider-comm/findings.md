# Findings & Decisions

## Requirements
- Continue the user-authorized migration toward a unified Rust application with egui + Material UI.
- Preserve the pinned pi-rust revision `668d7d7b570954715f7781bf22e005ad83d51b2e` and keep upstream sources/licenses.
- Expose provider switching and configuration through existing Material flows, with Simplified Chinese, Traditional Chinese, and English labels.
- Do not silently remove provider configuration, write credentials to UI logs, or send pinned slash commands as model prompts.
- Do not add or run tests unless explicitly requested.

## Research Findings
- The user confirmed “修复并继续” for the Batch 15 localization issue. That key is already used in current Rust and Batch 15 is present in pushed history, so no duplicate source edit is required.
- Stale audit notes called Machunt deep log, process-tree handling, and slash autocomplete open. Current Rust has bounded opt-in unified-log scanning (`unified_log.rs`), selected process-tree operations (`process_management.rs` and its Material panel), and built-in/extension/resource slash suggestions (`extension_command_autocomplete.rs`). Avoid duplicate migrations.
- Pinned pi-rust `rpi-cli` exposes `/provider`: no argument opens provider selection; `add`/`new` opens provider setup; `remove <id>` removes configuration; a provider ID switches the active session to a loaded model, preferring the current model, then saved default, then configured default, and saves the selected default after the switch succeeds.
- Material currently supports selecting among active session models and has a dedicated provider settings view with provider add/remove controls. `remove_configured_provider` is reachable only through the settings UI, which has a review/confirmation flow.
- The missing integration is the slash command route from chat to these existing views; no new provider storage or credential surface is required.
- The pinned Kudu quarantine SQLite audit is already complete in Batch 36 and deferred because the POSIX provider lacks safe descriptor-anchored SQLite/WAL/SHM operations. Do not repeat or relabel it as an open implementation batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Direct `/provider <id>` switching uses provider IDs exposed by active-session models, matching case-insensitively. | This avoids inventing aliases and does not claim a provider can be used when it has no loaded model. |
| Select an already active model for that provider first, then its saved default model, then the first loaded model. | This preserves the upstream preference order that is available through the app boundary. |
| Persist `defaultProvider` and `defaultModel` only after `ChatEvent::ModelChanged`. | A queued request is not proof that the runtime accepted the model. |
| Route `/provider add|new` and `/provider remove <id>` to the existing Settings view. | Configuration changes remain visible, and removal retains the Material confirmation step. |
| Keep unsupported provider identifiers as localized no-change outcomes. | Unknown slash commands must not be silently sent to the model or switch to an unrelated provider. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The planning initializer first tried a same-command variable expansion and looked for `/scripts/init-session.sh`. | Re-run with the absolute script path. The generated plan was moved from `.planning/` to `documents/planning/`, and the temporary directory was removed to honor AGENTS.md. |
| The first localization audit regex treated `],` inside an English string as the end of the translation array. | Replaced the audit with line-anchored extraction of Rust string literals; confirmed exactly three non-empty translations for each new key. |
| A combined documentation patch did not match one existing cross-platform log entry. | Split the edits into file-scoped patches; the failed patch applied no partial changes. |

## Resources
- Pinned upstream command: `~/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/commands.rs` and `interactive_tui/settings.rs`.
- Current parser/UI: `runtimes/app-unified/src/features/agent/agent_chat_ui.rs` and `agent_chat_ui/extension_command_autocomplete.rs`.
- Existing settings navigation: `runtimes/app-unified/src/features/agent/agent_catalog_ui.rs` and `agent_settings_ui.rs`.
- Current integration demand: `documents/demands/2026-11-15-pi-rust-full-integration.md`.
- Current integration logger: `documents/loggers/2026-11-15-pi-rust-integration.md`.
