# Findings & Decisions

## Requirements
- Preserve pi-rust's configurable model-cycle behavior in the egui + Material chat.
- Keep `/scoped-models` filtering, current-session model changes, and no-default-save behavior unchanged.
- Keep shortcut processing restricted to the focused composer and the existing safe idle/popup state.
- Use Simplified Chinese, Traditional Chinese, and English for model-cycle hints.
- Do not add or run tests unless requested; distinguish host compilation from UI/runtime validation.

## Research Findings
- Baseline before this batch: `HEAD == origin/main == 7f632c69`; tracked worktree clean. Batch 71 has already been pushed.
- Tracked code inventory was recounted with the established extension set: Rust 756, JS/TS 553 (includes `.mjs`), PowerShell-family 228, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support assets and are not a completion percentage.
- The project pins pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Its `rpi-tui` keybinding registry defines `app.model.cycleForward` (Ctrl+P) and `app.model.cycleBackward` (Alt+P on Windows, Ctrl+Shift+P elsewhere).
- The pi-rust settings schema exposes `Settings.keybindings: Option<HashMap<String, serde_json::Value>>`; values are a string, an array of strings, or null. The TUI config loader accepts a single string, multiple strings, and null/empty arrays for unbinding, keeping defaults when a non-empty value has no valid key strings.
- Upstream model-cycle handling supports both forward and backward directions and changes the active session model without persisting the global default.
- The Material implementation currently hardcodes Ctrl+P, supports only forward cycling, and `/hotkeys` describes the fixed shortcut. It already gates the action on composer focus, idle/session state, and closed selectors/dialogs.
- The Material `/scoped-models` data path already filters the authenticated catalog and retains the active out-of-scope model as a cycle anchor; preserve that behavior.
- Egui 0.33 represents common named, letter, digit, function, and punctuation keys with `KeyboardShortcut`; modifier matching should be exact to avoid firing a less-specific shortcut when an extra Shift/Alt modifier is present.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Load the two model-cycle overrides from the existing pi-rust settings object once per chat panel, lazily on first use. | Avoid file I/O on every frame and match the upstream interactive TUI's load-at-session-start model. |
| Convert supported pi-rust key strings into egui `KeyboardShortcut` values in a dedicated agent-chat submodule. | Keeps parsing, defaults, display, and matching together without coupling `app-agent` to egui. |
| Support upstream default bindings and common configured named/alphanumeric keys; retain defaults for malformed non-empty values and allow explicit empty/null unbinding. | Mirrors the pinned settings loader's fallback semantics. |
| Keep unknown/unrepresentable key combinations out of the active shortcut list and disclose any platform limitation in the batch record. | Egui exposes a smaller cross-platform modifier/key surface than crossterm. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The first source-family recount omitted `.mjs`, reporting JS/TS 552. | Recounted using the inventory's established JS/TS family; correct count is 553. |
| The first post-push `git rev-parse` call passed two revision names in a form that expects one. | Queried `HEAD` and `origin/main` separately; both are `7f632c69`. |
| The shell safety layer rejected recursive removal of the temporary initializer directory. | Left only the generated planning scratch files in `/tmp`; the repository's planning files are under `documents/planning/`. |
| The first locked offline compile found a temporary-lifetime error in the shortcut parser. | Stored the normalized key text before iterating; the subsequent locked offline compile passed. |

## Resources
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui/help.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-tui/src/keybindings.rs`
- `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-cli/src/interactive_tui/state.rs`
- `documents/planning/2026-11-19-rust-migration-batch-43-pi-scoped-models/`
