# Task Plan: Rust Migration Batch 77 - pi-rust Thinking-Level Cycle Shortcut

## Goal

Map pi-rust `app.thinking.cycle` to the existing Material thinking-level state and provider setter, honoring configured shortcuts and model-supported levels.

## Next Step

Continue with the next uncovered Rust feature slice; keep the per-feature parity and legacy reachability gates open until audited.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned pi-rust shortcut ID/default and cycle behavior.
- [x] Trace Material thinking-level UI, state, and `ChatClient::set_thinking_level` path.
- [x] Record focus, model-level, override, and popup requirements in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Reuse the existing shortcut parser and key settings loader.
- [x] Rename the model-only shortcut module to a chat keybinding module as it gains thinking actions.
- [x] Use Shift+Tab by default and preserve configured string/array/null/empty semantics.
- [x] Reuse the current model's supported thinking-level order, wrap around, and select the first when current is absent.
- [x] Resolve conflicting configured shortcuts deterministically: model select, model cycle, then thinking cycle.
- [x] Add the resolved thinking-cycle binding to three-language `/hotkeys` output.
- **Status:** complete

### Phase 3: Implementation
- [x] Add the thinking-cycle binding to `ChatKeyBindings` and map its default.
- [x] Consume it only while the composer is focused and the session/UI can manage model state.
- [x] Update the Material model thinking level through the existing chat client setter and pending-state flow.
- [x] Update pi-rust integration demand and logger.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused `rustfmt`, `git diff --check`, and planning validation.
- [x] Check for an existing Cargo build before a locked offline macOS host `cargo check --jobs 6` for `app-unified`.
- [x] Review popup/focus gating, unsupported/no-model behavior, wrapping, invalid current levels, disabled bindings, and conflicts.
- [x] Do not run tests unless the user requests them.
- **Status:** complete

### Phase 5: Delivery
- [x] Complete independent review and confirm all staged changes are Batch 77 scope.
- [x] Commit only the Batch 77 files (`c4784aef`).
- [x] Push under the user's existing authorization and verify remote/worktree state (`main` and `origin/main` both at `c4784aef5c288ad1798d25376ef46b6ebbcd078b`; worktree clean).
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Map only `app.thinking.cycle` in this batch | `app.thinking.toggle` persists per-session `display.hide_thinking`, while the current Material visibility preference has global/project scope. |
| Use the active model's supported-level order and existing setter | The Material selector already uses this model contract and client update path. |
| Check model-select and model-cycle bindings before thinking-cycle | Avoid one physical key event triggering multiple model/thinking actions when user overrides collide. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial all-in-one refactor script did not match the formatted `/hotkeys` block and stopped before source writes | Re-read the exact call site and apply smaller file-scoped edits |
| Second UI refactor attempt used a contiguous method-call match against a line-broken expression and stopped before source writes | Inspect the formatted `/hotkeys` expressions and replace method-name tokens only |
| Initial Cargo process guard matched the current shell command text and aborted before starting Cargo | Query process names (`comm`) for `cargo`/`rustc` instead of scanning full command lines, then retry once the process list is clear |
