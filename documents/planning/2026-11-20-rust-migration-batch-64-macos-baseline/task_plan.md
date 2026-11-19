# Task Plan: Rust Migration Batch 64 - Machunt Persistence Baseline

## Goal
Port Machunt section 17's persistence/login-item baseline comparison into the native audit, keeping a compatible per-user baseline file, bounded scanning and explicit baseline acceptance in the Material UI.

## Next Step
Verify the remote branch and clean worktree after pushing the scoped feature migration.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm source baseline content, first-run behavior and update instructions
- [x] Confirm current Rust startup inventory and audit UI execution path
- [x] Record scan limits, storage compatibility and partial-scan rules
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define bounded snapshot generation and baseline parsing/writing
- [x] Define localized result and accept-current-state UI behavior
- **Status:** complete

### Phase 3: Implementation
- [x] Add safe bounded baseline scan/compare with first-run creation
- [x] Add explicit Material control to replace the baseline with the current snapshot
- [x] Localize all user-facing baseline states
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and localization checks
- [x] Run locked offline macOS app-unified cargo check
- [x] Record platform and runtime verification limits
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review the complete scoped diff
- [x] Commit and push this batch
- [x] Verify remote synchronization and clean worktree
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the existing `~/.machunt_baseline.txt` line-oriented format. | Preserve compatibility with existing standalone Machunt baselines. |
| Create the first baseline on the user's explicit Machunt audit; require an explicit UI click to replace an existing baseline. | Match first-run behavior while avoiding silent baseline resets. |
| Never compare or write a new baseline from an incomplete snapshot. | Prevent partial visibility from normalizing unseen persistence as trusted state. |
| Use bounded regular-file traversal and a fixed-time AppleScript query; report incomplete coverage. | Preserve input scope and prevent unbounded scans or automation waits. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
