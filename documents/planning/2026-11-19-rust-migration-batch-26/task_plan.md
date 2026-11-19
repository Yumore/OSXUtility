# Task Plan: Rust Migration Batch 26 - More Product Parity

## Goal
Continue migrating product behavior into the Rust Material application and retain upstream/legacy sources until functional parity and reachability audits are complete.

## Next Step
Run four source-disjoint reviews across Pi, Cleaner Plus, Windows and POSIX feature paths; implement source-proven gaps with existing safe contracts.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward Batch 25 and verify the current pushed baseline.
- [x] Select four source-disjoint feature areas and define safe implementation limits.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign Pi, Cleaner Plus, Windows and POSIX lanes; root owns Cleaner Plus review and shared language/documentation/review/delivery.
- [x] Keep each worker's evidence in a separate note and avoid concurrent edits to common UI/localization files.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement Pi `/name` and the exact Windows provider temperature filter; preserve safety and attachment behavior.
- [x] Leave the Linux firewall report unimplemented because its shared HealthReport contract is absent; retain old sources wherever parity or reachability remains incomplete.
- **Status:** complete

### Phase 4: Verification
- [x] Independently review changed code and affected routes.
- [x] Run changed-file Rust formatting, diff checks, plan validation, and scoped host compilation; do not run tests unless requested.
- [x] State unverified target, runtime and UI behavior.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing migration demand/logger and planning records.
- [ ] Commit feature changes separately from documentation, push under standing authorization, and verify remote head/worktree.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Prefer direct source-to-Rust feature slices over deleting or relocating upstream files. | Preserve reference behavior until complete parity and reachability audits pass. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
