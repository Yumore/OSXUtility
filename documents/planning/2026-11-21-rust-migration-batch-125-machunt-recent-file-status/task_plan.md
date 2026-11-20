# Task Plan: Rust Migration Batch 125 Machunt Recent File Status

## Goal
Add explicit CLEAR, REVIEW, or INCOMPLETE status for Machunt section 12's recently modified sensitive-file scan, preserving its existing roots, filters, bounds, and inventory-only scoring behavior.

## Next Step
Commit the reviewed B125 source and documentation, push under the existing authorization, and verify the remote commit.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Select recent sensitive-file inventory as a remaining Machunt collector without `CheckStatus`
- [x] Compare legacy section 12 roots, depth, age, exclusions, and Rust scanner behavior
- [x] Record root availability, permission, metadata, timeout, and display-limit handling
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR/REVIEW/INCOMPLETE precedence for the inventory
- [x] Preserve the existing scan scope, file filters, and no-score behavior
- [x] Add localized Material status and incomplete-note mappings in three languages
- **Status:** complete

### Phase 3: Implementation
- [x] Add status emission to the recent-configuration collector
- [x] Add a Material status row and localized incomplete notes
- [x] Preserve partial path inventory when coverage is incomplete
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and diff checks
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Independently review path coverage, outcome precedence, and cfg boundaries
- [x] Record live file scan, GUI, and non-macOS validations not run
- **Status:** complete

### Phase 5: Delivery
- [x] Update the migration demand document and planning log
- [x] Build/package the requested local macOS release app and inspect the artifact
- [x] Review only task files and preserve unrelated worktree changes
- [ ] Commit the batch, push under existing authorization, and verify remote synchronization
- **Status:** pending

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Missing roots are normal unless no configured roots are available; traversal errors and safety caps are incomplete. | The legacy scan silently skips absent directories, but partial access cannot support a clean result. |
| Classify one or more recent paths as REVIEW for inspection, without creating risk findings or penalties. | The legacy section only inventories files for manual review. |
| Let INCOMPLETE take precedence over REVIEW and retain already collected paths. | Partial traversal must not hide observed files or appear complete. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
