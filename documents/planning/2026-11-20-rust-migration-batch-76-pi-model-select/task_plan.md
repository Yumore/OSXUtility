# Task Plan: Rust Migration Batch 76 - pi-rust Model Selector Keybinding

## Goal

Map the pinned pi-rust `app.model.select` keyboard action to the existing egui Material model selector and report its effective shortcut in `/hotkeys`.

## Next Step

Continue with the next verified pi-rust or cross-platform Rust parity gap; full project migration remains open.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the pinned pi-rust revision and `app.model.select` default binding.
- [x] Trace the existing Material model popup request path and model-cycle keybinding loader.
- [x] Record platform, focus, availability, and popup gating requirements in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Reuse the existing model shortcut configuration loader and shortcut parser.
- [x] Use Ctrl+L when unset; preserve valid string/array overrides and explicit null/empty-array unbinding.
- [x] Gate selection on the focused composer, an idle manageable session, available models, and no selector/dialog conflict.
- [x] Add the resolved select shortcut to localized `/hotkeys` output.
- **Status:** complete

### Phase 3: Implementation
- [x] Add model-select binding state, default, override loading, and consumption.
- [x] Open the existing searchable model selector through its established request flag.
- [x] Localize the resolved shortcut hint in Simplified Chinese, Traditional Chinese, and English.
- [x] Update pi-rust integration demand and logger.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused `rustfmt` and `git diff --check`.
- [x] Check for an existing Cargo build before running a locked offline macOS host `cargo check --jobs 6` for `app-unified`.
- [x] Review focus/popup/idle gating, disabled bindings, malformed overrides, and no-model behavior.
- [x] Do not run tests unless the user requests them.
- **Status:** complete

### Phase 5: Delivery
- [x] Review the staged Batch 76 files and verify the scope is issue-specific.
- [x] Commit only the reviewed Batch 76 files (`ea62c80d`).
- [x] Push under the user's existing authorization and verify remote/worktree state.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the existing egui Material model selector | The TUI action maps to selecting a model; reusing the popup preserves the current UI and provider/model safeguards. |
| Keep shortcuts disabled when the setting is explicitly null or empty | This matches the pi-rust keybinding override semantics already used by model cycling. |
| Only consume the binding while the composer is focused and the chat is idle | Avoid stealing shortcuts from dialogs, selector search, or active-turn controls. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Rename patch context mismatch after moving the module file | Re-read current type/impl declarations; apply the type rename and call-site edits in separate exact-context patches |
| Broad patch validation stopped a multi-hunk rename before source writes | Re-read the file and apply deterministic exact-count text replacements; then inspect the complete diff |
| Initial `rustfmt --check` found import ordering and one line-wrap difference | Run focused rustfmt on the changed Rust files, then rerun formatting/diff validation |
| Enum-splitting patch used a pre-rustfmt import-order context and stopped before source writes | Re-read the imports and apply exact text edits for the module declaration |
