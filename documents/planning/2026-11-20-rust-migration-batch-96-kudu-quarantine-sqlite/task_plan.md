# Task Plan: Batch 96 macOS Kudu quarantine SQLite cleanup

## Goal
Implement a confirmed, macOS-only Rust Material action that clears only the scanned LaunchServices `LSQuarantineEvent` rows while preserving strict SQLite file/sidecar identity and partial-result semantics; stop before mutation if the required guarantees cannot be proven.

## Next Step
Close Batch 96 at the safety gate: record why the current SQLite APIs cannot prove scan-time identity and why no destructive code or validation build was run.

## Current Phase
Phase 1

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- [x] Inspect rusqlite and SQLite file-control/VFS APIs
- [x] Determine that no safe existing identity-anchored write path is available
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define approach and explicit fail-closed boundaries
- [x] Record that VFS/sidecar/recovery design is a prerequisite
- **Status:** complete

### Phase 3: Implementation
- [x] Evaluate whether a quarantine candidate/action can be implemented without bypassing identity guarantees
- [x] Stop before destructive code because SQLite open-before-identity race cannot be excluded with the current API
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review identity, sidecar, lock, cancellation, and UI-result boundaries
- [x] Confirm rustfmt is not applicable (no Rust source was changed)
- [x] Run git diff check and check Batch 96 planning text for trailing whitespace
- [x] Confirm Cargo check is not applicable because no Rust source was changed and implementation stopped at the safety gate
- [x] Validate planning format
- **Status:** complete

### Phase 5: Delivery
- [x] Update this Batch 96 plan and progress record
- [x] Report safety-gate result and verification scope; do not commit or push
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the quarantine DB as a separate macOS-only candidate; never pass it through generic file unlink/truncate | SQLite mutations require database and sidecar lock/recovery semantics and must use the existing review/confirmation boundary. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
