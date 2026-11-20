# Task Plan: pi-rust follow-up keybinding in Material

## Goal
Map the pinned pi-rust `app.message.followUp` binding to Material chat behavior: send while idle, queue a follow-up while a turn is running, and show the effective shortcut in `/hotkeys` in all three languages.

## Next Step
Push the reviewed local commit to `origin/main` and verify the remote tip and worktree.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the pinned upstream action and its platform defaults
- [x] Confirm Material send/queue state gates and localization structure
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define safe event consumption and action dispatch
- **Status:** complete

### Phase 3: Implementation
- [x] Read `app.message.followUp` overrides from pi-rust settings
- [x] Dispatch to existing idle send or running follow-up queue
- [x] Add localized `/hotkeys` entry
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Focused Rust formatting and diff checks
- [x] Locked offline macOS host Cargo check
- [x] Independent review of shortcut conflict and busy-state paths
- **Status:** complete; no tests, UI/runtime, or Windows/Linux target/runtime checks were run

### Phase 5: Delivery
- [x] Update Pi integration and overall migration records
- [x] Commit the verified batch
- [ ] Push and verify the remote tip
- **Status:** in progress; push remains

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse Material's existing `send` and `queue_message(FollowUp)` paths | Preserves extension command handling, attachment limits, queue guards, and event persistence. |
| Consume the configured shortcut before the multiline TextEdit processes it | Prevents Alt+Enter from inserting an unintended newline when mapped to follow-up. |
| Reuse Windows Ctrl+Q and Alt+Enter defaults; use Alt+Enter elsewhere | Matches the pinned upstream's platform defaults. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
