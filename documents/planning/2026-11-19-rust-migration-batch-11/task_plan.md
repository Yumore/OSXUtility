# Task Plan: Four-Way Rust Migration Batch 11

## Goal
Advance four distinct feature-parity slices toward the project-wide Rust migration while retaining legacy sources until independent parity and reachability reviews permit cleanup.

## Next Step
Begin a new migration batch from the remaining verified feature gaps; retain legacy sources until parity and reachability reviews pass.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand the user's continuing Rust migration objective and request for four subtasks
- [x] Read current migration inventory and identify stale feature-gap notes
- [x] Record scope and constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Select non-overlapping Pi-rust, Cleaner Plus, POSIX Kudu, and Defender maintenance CLI parity lanes
- [x] Assign root ownership of shared documents and final independent review
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the confirmed `rpi.pet` Material status-card slice
- [x] Record three audit-only lanes where no safe standalone user-facing slice exists
- [x] Keep old source and avoid conflicts across assigned file boundaries
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run targeted formatting/diff checks and one locked offline app-unified Cargo check after all agents finish
- [x] Independently review each diff; do not run tests unless requested
- [x] Record platform/validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Update demand/logger and migration planning records
- [x] Commit each completed issue separately
- [x] Push under the standing authorization and verify origin/main
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Require a current source and reachability check before accepting a gap | Older planning records can be stale; an imported upstream component is not automatically a live user feature. |
| Preserve legacy sources until complete parity review | The user's cleanup gate remains in force. |
| Avoid UI/input/provider overlap between lanes | Shared checkout changes must remain independently reviewable. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
