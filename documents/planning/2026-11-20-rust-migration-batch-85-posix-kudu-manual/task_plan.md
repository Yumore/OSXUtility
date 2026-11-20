# Task Plan: POSIX Kudu manual scan and cleanup receipt flow

## Goal
Expose Kudu's POSIX system cleanup through the Rust Material UI, including manual scan, candidate review, explicit cleanup confirmation, and durable cleanup receipts for macOS/Linux.

## Next Step
Commit the reviewed Batch 85 code and documentation, push it to `origin/main`, and verify the remote commit.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Select the existing POSIX Kudu scanner/recycler as the backend
- [x] Define receipt persistence and UI integration using the existing Kudu contracts
- **Status:** complete

### Phase 3: Implementation
- [x] Implement manual scan, candidate review, explicit confirmation, cleanup, and receipts
- [x] Keep schedule scan history distinct from user confirmed cleanup receipts
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, diff checks, and locked offline macOS host Cargo check
- [x] Independently review cleanup confirmation, candidate identity, receipt, and retry behavior
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the focused migration batch and push to origin
- [ ] Verify the remote commit and clean worktree
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse the existing POSIX Kudu provider and add the missing Material/history integration | POSIX already scans and recycles selected candidates; the missing path is app wiring and durable user cleanup history. |
| Keep scheduled scan records separate from confirmed cleanup receipts | A scheduled scan does not mean the user approved deletion and must not be presented as a cleanup result. |
| Add a narrow cleanup receipt store contract with a blanket adapter for full Kudu history providers | Shares the existing receipt UI without requiring POSIX to pretend it implements unrelated cloud/deletion-history capabilities. |
| Persist receipt summaries and per-receipt details under the private Kudu user data directory | Bounds index size while retaining detailed outcomes, using the existing POSIX atomic-write and ownership protections. |
| Honor `settings.cleaner.keepDeletionLog` before storing or exporting receipt paths | Matches the Windows receipt privacy behavior for the shared setting. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Planning initializer defaults to project `.planning/` | Initialized in a temporary directory, then moved the generated files into the AGENTS-required `documents/planning/` root. |
| Formatting `main.rs` recursively reformatted unrelated module files | Restored unrelated formatting changes and reapplied only the Batch 85 app wiring. Focused formatting checks and `git diff --check` were rerun. |
