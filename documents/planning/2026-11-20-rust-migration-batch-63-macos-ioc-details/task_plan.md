# Task Plan: Rust Migration Batch 63 - Machunt IOC Finding Details

## Goal
Preserve Machunt section 14's actionable path and target details in the native Rust findings while retaining current scan bounds, signature checks and score penalties, with localized labels and descriptions.

## Next Step
Commit this independently reviewed parity repair, push it to origin, and verify synchronization.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm section 14 source output and current native behavior
- [x] Identify existing report fields, localization hooks and finding limits
- [x] Record parity decisions and privacy boundary
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define finding categories, severities, localized labels and details
- [x] Preserve current score penalties and bounded scan behavior
- **Status:** complete

### Phase 3: Implementation
- [x] Emit detailed findings for fixed IOC path hits and Apple-named unsigned targets
- [x] Add Simplified Chinese, Traditional Chinese and English localization
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and localization checks
- [x] Run locked offline macOS app-unified cargo check
- [x] Record verification limits
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review the scoped diff
- [ ] Commit and push the batch
- [ ] Verify remote synchronization and clean worktree
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep existing IOC paths, signature classifications, caps and score penalties. | This batch repairs lost report detail without expanding detection behavior. |
| Put the matched path in `Finding.path` and localize fixed labels/details in the Material UI. | Retain actionable context while keeping fixed user-facing text in the required three locales. |
| Keep matching paths and targets transient in the current report. | Preserve the existing privacy boundary and avoid adding persistent security history. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
