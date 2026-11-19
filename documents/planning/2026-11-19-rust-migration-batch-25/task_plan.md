# Task Plan: Rust Migration Batch 25 - Continued Parity and Safety Audit

## Goal
Continue the project-wide Rust migration with source-proven, bounded parity slices. Preserve egui + Material, simplified/traditional Chinese and English, platform-specific safety boundaries, and the rule that legacy sources stay until parity and reachability reviews pass.

## Next Step
Complete four source-disjoint audits, implement safe exact gaps, and record blockers without weakening platform protections.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward Batch 24 and verify the pushed remote baseline.
- [x] Confirm current tracked source inventory and remaining audit targets.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign Pi, Cleaner Plus, Windows MRU, and macOS quarantine lanes with separate worker notes.
- [x] Keep root responsible for shared localization, integration, independent review, and delivery.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the source-proven Pi `/copy` gap with the existing egui clipboard action and three-language states.
- [x] Leave blocked platform operations unchanged and preserve their evidence in findings.
- [x] Keep legacy/upstream sources until full parity and reachability audits pass.
- **Status:** complete

### Phase 4: Verification
- [x] Independently review changed code and affected routes.
- [x] Check changed-file Rust formatting, whitespace, plan validity, and a scoped host build; do not run tests unless requested.
- [x] Report host, target, runtime, and UI validation separately.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand/logger and planning records.
- [ ] Commit feature changes separately from documentation and push under the standing authorization.
- [ ] Verify remote head and clean worktree.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep each lane source-disjoint and allow an audit-only result when an exact migration would weaken safety or lacks a stable integration contract. | Do not introduce unsafe behavior to improve a superficial parity count. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
