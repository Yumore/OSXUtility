# Task Plan: Four-Way Rust Migration Batch 10

## Goal

Advance four independent Rust migration slices while retaining the unified egui Material UI, three-language support, platform boundaries, and legacy sources until full parity is proven.

## Next Step

Commit the reviewed pi-rust and Kudu changes separately, push the completed batch under the user's standing authorization, then continue auditing remaining Rust feature gaps. Full migration is still active.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the user requested four parallel migration tasks
- [x] Identify current workspace changes and migration constraints
- [x] Select non-overlapping migration lanes
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign root pi-rust keyboard parity review
- [x] Assign Cleaner Plus Python parity implementation
- [x] Assign POSIX Kudu feature-gap audit after confirming an exclusion editor already exists
- [x] Assign Kudu upstream parity implementation
- **Status:** complete

### Phase 3: Implementation
- [x] Complete pi-rust double-Esc preference and action handling
- [x] Implement one confirmed Cleaner Plus behavior gap in Rust
- [x] Complete the POSIX Kudu gap audit; record that the exclusion UI already exists and no other safe standalone scan gap was confirmed
- [x] Implement one confirmed Kudu user-facing gap in Rust
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run allowed formatting and diff checks; do not run tests unless requested
- [x] Run one locked offline Cargo check after ensuring no build is active
- [x] Independently review all changed code and preserve validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Update demand, logger, and migration planning records
- [ ] Keep one scoped local commit per completed migration issue
- [ ] Push under the user's standing authorization and verify remote head
- **Status:** in_progress

## Key Questions

1. Can POSIX exclusion editing reuse the existing Kudu settings provider safely? Yes; the current Rust scanner already reads the shared settings contract.
2. Which Python and Kudu upstream behaviors are safe, bounded parity gaps? Workers must confirm from current source and existing Rust call paths before choosing.

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Keep all legacy non-Rust source in place | User requested cleanup only after all components are migrated. |
| Limit this batch to four disjoint slices | Parallel edits must not conflict and must remain independently reviewable. |
| Do not run tests | No test execution was requested. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Cargo check reported that the loaded double-Esc action was already a `String` | 1 | Used the normalized loaded value directly; reran the locked offline macOS app check successfully. |

## Notes

- Workspace: `/Users/nathaniel/workspace/Library/OSXUtility`.
- Record host compilation separately from platform runtime verification.
