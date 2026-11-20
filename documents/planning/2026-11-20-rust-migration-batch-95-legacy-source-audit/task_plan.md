# Task Plan: Rust migration Batch 95 legacy source reachability audit

## Goal
Classify remaining non-Rust source families by actual build/runtime reachability and identify bounded Rust migration or cleanup candidates.

## Next Step
Continue with the prioritized feature-parity gaps; this audit records prerequisites and does not authorize deleting retained sources.

## Current Phase
Completed

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm current tracked source-family counts
- [x] Identify the separate Android CleanAD gitlink checkout
- [x] Trace active callers and packaging paths for the Windows build/release entrypoints and PowerShell runtime manifest paths
- [x] Map Kudu, Cleaner Plus Python, Android CleanAD, retained Machunt shell and PowerShell groups to their current runtime/build/package roles
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Classify each source family as active runtime, build/release, upstream reference, or unresolved compatibility
- [x] Record concrete deletion prerequisites and next Rust slices
- **Status:** complete

### Phase 3: Verification
- [x] Review evidence and confirm no source deletions are included
- [x] Record the Kudu per-source compile gap, Windows/POSIX scope, include-path safety boundary, and remaining parity gates
- **Status:** complete

### Phase 4: Delivery
- [x] Review the audit record and run `git diff --check`
- [x] Commit and push the audit record
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Do not delete non-Rust sources during this reachability audit. | The task identifies callers and parity gates; source removal is a separate change after requirements are met. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
