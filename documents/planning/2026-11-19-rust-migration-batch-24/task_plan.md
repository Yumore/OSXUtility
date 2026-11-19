# Task Plan: Rust Migration Batch 24 - Remaining Feature Parity

## Goal
Complete another bounded set of source-proven Rust feature gaps while preserving egui + Material, three-language localization, platform behavior, and legacy-source deletion gates.

## Next Step
Continue the project-wide migration with another source-proven parity slice; keep legacy deletion gated on full parity and reachability audits.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the active project-wide Rust migration and Batch 23 delivery state.
- [x] Verify exact source semantics and current Rust reachability for each selected slice.
- [x] Record remote head, clean worktree, and validation limits in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign source-disjoint Pi, Cleaner estimate/sort, and Android CLI lanes; root owns shared translations, docs, review, and delivery.
- [x] Keep tests/builds out of parallel lanes and preserve safety contracts.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement confirmed Pi `/usage` and Cleaner Plus size-sort parity gaps; leave the privacy-sensitive Android CLI difference unchanged.
- [x] Keep legacy/upstream sources until complete parity and reachability audits pass.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review all changed code and affected routes.
- [x] Run Rust formatting, diff checks, plan validation, and one scoped host Cargo check after checking no build is running.
- [x] Record unverified targets/runtime/UI explicitly; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing migration demand/logger and this plan.
- [x] Commit Pi and Cleaner features separately from migration documentation; push under standing authorization.
- [x] Verify remote head and clean worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Defer any sort/command without stable source semantics or safe existing Rust integration points. | Avoid changing persisted order, attachments, or device confirmation behavior. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
