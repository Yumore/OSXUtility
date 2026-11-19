# Task Plan: Rust Migration Batch 36 - macOS Quarantine SQLite Feasibility Audit

## Goal
Determine whether macOS LSQuarantineEvent scanning and cleanup can be migrated through the current Rust POSIX/SQLite contracts without weakening database, sidecar, locking, or crash-recovery safety. If not, record the concrete boundary and select another audited migration slice.

## Next Step
Continue the full Rust migration with the separately tracked Batch 37 Pi Markdown link slice.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Compare descriptor-relative, SQLite VFS, and hard-link workspace approaches against the pinned upstream behavior.
- [x] Decide whether any approach can preserve concurrent access and crash recovery with the current APIs.
- **Status:** complete

### Phase 3: Implementation
- [x] Apply the fail-closed decision; do not implement a partial database mutator.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped documentation/whitespace checks.
- [x] Record that no code, test, runtime, or database operation was performed.
- **Status:** complete

### Phase 5: Delivery
- [x] Review the fail-closed decision and verify the migration gap remains clearly documented.
- [x] Commit and push only the audit documents.
- [x] Select another audited migration slice and continue work there.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Continue the full first-party Rust migration after completing Batch 35. | The user asked to continue until the project is migrated; Batch 35 is only one parity slice. |
| Keep this change in the existing Rust Material Privacy Traces flow. | The current panel already supports opaque candidates, confirmation, cancellation, and per-item skip results. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Planning initializer slug is capped at 40 characters and the first variable expansion pointed to `/scripts/init-session.sh`. | Initialized under the resulting slug `2026-11-19-rust-migration-batch-36-macos-quarantine`; the temporary `.planning` symlink was removed and planning files remain under `documents/planning/`. |
