# Task Plan: Rust Migration Batch 31 - Remaining Native and CLI Parity

## Goal
Continue the full Rust migration across Kudu monitoring, pi-rust Material commands, Windows Defender maintenance CLI behavior, and macOS quarantine safety contracts. Implement end-to-end gaps only when an existing Rust route/provider can safely support them; preserve legacy and upstream source until parity and reachability reviews pass.

## Next Step
Push the reviewed Batch 31 commits to the authorized remote, verify remote/worktree state, then begin the next focused migration pass.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Batch 30 commit `8c470070` is pushed and the worktree is clean.
- [x] Confirm exact missing behavior and Rust integration seams in all four lanes.
- [x] Keep the overall migration goal, egui + Material UI, platform gates, and three-language UI in scope.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign Kudu monitoring, Pi Material, maintenance CLI, and macOS quarantine contracts to disjoint ownership; root owns shared docs/review.
- [x] Keep safety/API-blocked work as an evidence-backed blocker; do not add unreachable placeholder features.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement verified feature gaps with real route/provider integration and zh-CN/zh-TW/en UI where applicable.
- [x] Preserve non-Rust/upstream files until end-to-end parity and reachability checks support cleanup.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review the changed code and platform/safety boundaries.
- [x] Run focused Rust formatting/static checks and applicable locked/offline host Cargo checks; do not run tests.
- [x] Report source checks, host builds, target builds, device/UI behavior, and runtime verification separately.
- **Status:** complete

### Phase 5: Delivery
- [x] Close Batch 30 planning status and update the existing demand/logger plus this plan.
- [ ] Commit each cohesive issue once, push under standing authorization, and verify remote/worktree state.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep read-only parity separate from destructive process or cleanup behavior. | A parent/process display must not silently change existing selection or termination semantics. |
| Do not use pathname-only SQLite cleanup as a substitute for an identity-anchored database operation. | Database replacement races and WAL/SHM state require a provider contract that protects the whole transaction. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| The first integrated localization edit duplicated the six Kudu and four Pi changelog keys. | Removed the duplicate entries; verified all ten newly used keys occur exactly once with three translations each. |
| Whole-file `rustfmt --check` on `app-cli/src/main.rs` reports two formatting differences outside this batch's changed hunks. | Left unrelated regions untouched; rustfmt parsed the file and reported no formatting difference in the added validation helper or call site. |
