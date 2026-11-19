# Task Plan: Rust Migration Batch 42 - Pi Material Hotkeys

## Goal
Map pinned pi-rust `/hotkeys` to a localized Material reference for the shortcuts the Rust chat actually supports, and allow safe chat-reference commands and the scoped tool selector while a turn is running.

## Next Step
Resume the remaining Rust migration when the user unpauses the overall goal.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm upstream `/hotkeys` is a shortcut reference command.
- [x] Inventory the Material chat's actual localized send/editor shortcut hints.
- [x] Restrict active-turn queue interception to local UI-only commands with no attachments.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a Material command card from the existing localized shortcut descriptions.
- [x] Preserve attachment queue behavior and keep unrelated session/provider/settings mutations on the existing idle-gated path.
- [x] Update the existing pi-rust demand/logger and this plan.
- **Status:** complete

### Phase 3: Implementation
- [x] Add `/hotkeys` parsing, help/autocomplete, and localized Material output.
- [x] Route safe local `/tools`, `/images`, `/help`, and `/hotkeys` commands from the running-turn queue controls.
- [x] Preserve existing behavior for session-mutating commands and messages with attachments.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust formatting, localization audit, `git diff --check`, and planning validation.
- [x] Confirm no Cargo build is active, then run locked offline macOS host Cargo check.
- [x] Independently review the diff; do not add or run tests unless explicitly requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing demand/logger plus this planning record.
- [x] Create one issue-specific local commit and push under standing authorization.
- [x] Verify remote/worktree state; preserve the user's paused status for the broader migration goal.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Show Material's actual supported shortcut behavior rather than copy the upstream TUI key list verbatim. | The Material composer has platform-specific keys and does not implement every terminal shortcut. |
| Only dispatch `/tools`, `/images`, `/help`, and `/hotkeys` from active-turn queue controls, and only without attachments. | `/tools` is a scoped active-tool update through the existing lane/approval path; the other commands only affect local UI. Other session/provider/settings mutations remain idle-gated, and attachments must never be consumed by a command. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
