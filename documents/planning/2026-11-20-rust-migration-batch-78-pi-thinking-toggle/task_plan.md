# Task Plan: Rust Migration Batch 78 - pi-rust Thinking Display Toggle

## Goal
Map the pinned pi-rust `app.thinking.toggle` session-scoped display action into the egui Material chat through the compatible durable session value API.

## Next Step
Push the reviewed Batch 78 commit under the user's existing authorization and verify the remote/worktree.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue the requested full Rust migration with a focused pi-rust Material parity slice.
- [x] Identify the upstream session metadata contract and local read/write seams.
- [x] Document findings in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Preserve upstream `display.hide_thinking` as a session override on the global/project default.
- [x] Load it in Ready and forked-session events; persist set/reset operations through app-agent's product session API.
- [x] Expose Ctrl+T through the configurable keybinding parser and localized `/hotkeys` list.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the session-scoped toggle through the verified persistence contract.
- [x] Add localized Material shortcut/help text and reset-to-default behavior.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, diff/planning validation, and locked offline macOS host Cargo check.
- [x] Review session switch, reopen, fork, visibility precedence, keybinding conflicts, active prompt, and blocking overlay behavior.
- [x] Do not run tests unless the user requests them.
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review and commit only Batch 78 files.
- [ ] Push under the user's existing authorization and verify remote/worktree state.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep global/project visibility as the default and session `display.hide_thinking` as an override | Matches pinned pi-rust precedence while retaining the existing default preference control. |
| Provide a reset action for the current session override | Returns this session to inherited defaults without changing unrelated sessions. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| First host Cargo check found the new session-visibility command missing from the active-prompt command match | Add handling in both active and idle states, using one shared persistence helper. |
