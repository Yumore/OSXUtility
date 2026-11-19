# Task Plan: Rust Migration Batch 72 - pi-rust Model Cycle Keybindings

## Goal
Honor pi-rust model-cycle keybinding settings in the Material chat, including forward/backward actions, clear/unbound values, and localized current-binding hints while preserving the existing scoped model behavior.

## Next Step
Continue the overall Rust migration from the next verified feature gap, keeping platform validation limits explicit.

## Current Phase
Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the clean synchronized baseline and the exact pi-rust settings gap.
- [x] Inspect pinned pi-rust keybinding defaults, override schema, and model cycle behavior.
- [x] Inspect Material's hard-coded Ctrl+P handling and localized `/hotkeys` text.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define the supported shortcut conversion and fallback behavior from upstream settings.
- [x] Keep shortcut parsing and display in a focused Material submodule.
- [x] Preserve focused-composer gating, model scope, active-session switching, and saved-default behavior.
- **Status:** complete

### Phase 3: Implementation
- [x] Load `app.model.cycleForward` and `app.model.cycleBackward` overrides with upstream string/array/null semantics.
- [x] Support scoped backward/forward model cycling with platform-aligned defaults.
- [x] Show the active bindings and directions in localized help, and remove fixed Ctrl+P claims elsewhere.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and diff/plan checks; do not add/run tests unless requested.
- [x] Run the locked offline macOS host Cargo check after confirming there is no concurrent build.
- [x] Independently review precedence, disabled bindings, invalid settings, and unaffected editor shortcuts.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing pi-rust demand and logger with behavior and validation limits.
- [x] Commit the reviewed batch and push under the user's existing authorization.
- [x] Verify remote synchronization and leave the overall Rust migration active.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Read pi-rust's existing `settings.keybindings` map and honor its string, string-array, and null override forms. | These are the formats accepted by the pinned upstream TUI. |
| Use upstream forward/backward defaults when no valid override exists. | This preserves current platform behavior while respecting explicit unbinds. |
| Check backward bindings first and match each egui key event's modifiers exactly. | Prevents a custom `Ctrl+P` from swallowing the default `Ctrl+Shift+P` backward shortcut and avoids using frame-global modifiers. |
| Show live configured shortcuts in `/hotkeys` and use neutral scope help text. | Avoids promising a hard-coded Ctrl+P when the user has overridden or disabled it. |
| Load bindings once when the Material chat panel first appears. | Matches the upstream interactive session load model and avoids disk I/O on each frame. |
| Treat Super-key overrides as unsupported on non-macOS targets and keep the normal fallback behavior. | egui represents the Super modifier only as macOS Command; mapping it to Ctrl elsewhere would trigger the wrong key. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| First locked offline Cargo check rejected a borrowed key token from a temporary normalized string (`E0716`). | Bound the normalized string before splitting; rerun the same check after the targeted fix. |
