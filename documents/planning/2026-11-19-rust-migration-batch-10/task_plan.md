# Task Plan: Four-Way Rust Migration Batch 10

## Goal

Advance four independent Rust migration slices while retaining the unified egui Material UI, three-language support, platform boundaries, and legacy sources until full parity is proven.

## Next Step

Complete four bounded implementation/review lanes, then independently review, validate, document, commit, and push the finished migration batch.

## Current Phase

Phase 3: Implementation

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
- [ ] Complete pi-rust double-Esc preference and action handling
- [x] Implement one confirmed Cleaner Plus behavior gap in Rust
- [x] Complete the POSIX Kudu gap audit; record that the exclusion UI already exists and no other safe standalone scan gap was confirmed
- [ ] Implement one confirmed Kudu user-facing gap in Rust
- **Status:** in_progress

### Phase 4: Testing & Verification
- [ ] Run allowed formatting and diff checks; do not run tests unless requested
- [ ] Run one locked offline Cargo check after ensuring no build is active
- [ ] Independently review all changed code and preserve validation limits
- **Status:** pending

### Phase 5: Delivery
- [ ] Update demand, logger, and migration planning records
- [ ] Keep one scoped local commit per completed migration issue
- [ ] Push under the user's standing authorization and verify remote head
- **Status:** pending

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
|          |         |            |

## Notes

- Workspace: `/Users/nathaniel/workspace/Library/OSXUtility`.
- Record host compilation separately from platform runtime verification.
