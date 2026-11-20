# Task Plan: Rust Migration Batch 75 - POSIX Kudu Storage History

## Goal

Expose the existing egui Material Kudu Storage History feature on macOS and Linux with a POSIX provider that preserves the Windows provider's storage schema, caps, identity checks, cancellation semantics, and upstream local-volume boundary.

## Full Objective

Continue the project-wide migration to Rust while preserving cross-platform feature parity. This batch is one platform gap and cannot establish whole-project completion.

## Current Phase

Phase 5 - Delivery (complete; Linux target verification unavailable)

## Phases

### Phase 1: Requirements & Discovery
- [x] Revalidate current branch, remote, and clean worktree.
- [x] Read pinned Kudu upstream requirements and current Rust core/provider/UI.
- [x] Trace POSIX mount identity and safe directory traversal options on Linux and macOS.
- [x] Define the exact daily-scan safety behavior when platform idle/power state cannot be verified.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Add a POSIX platform provider implementing the full `KuduStorageHistoryProvider` contract.
- [x] Preserve bounded schema validation, checksums, retention, atomic writes, and user-private storage permissions.
- [x] Reject unrecognized/remote filesystems and refuse cross-mount/symlink traversal; use persistent filesystem UUIDs and fail closed when unavailable.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement local volume identity/capacity for Darwin and Linux.
- [x] Implement safe, cancellable, bounded scan and the remaining provider actions.
- [x] Wire the existing Material panel, navigation, operation exclusion, and polling on Unix.
- **Status:** complete

### Phase 4: Verification & Independent Review
- [x] Run focused Rust formatting and `git diff --check`.
- [x] Run locked offline macOS host Cargo checks with `--jobs 6` for `app-platform-posix` and `app-unified`.
- [x] Review race, symlink, mount-boundary, persistence, cancellation, and unsupported-filesystem behavior.
- [x] Do not run tests unless the user requests them.
- **Status:** complete; macOS host validation and review passed. Linux target verification is unavailable because the installed Rust sysroot lacks `x86_64-unknown-linux-gnu` `core`.

### Phase 5: Delivery
- [x] Update migration demand and logger with parity/validation limits.
- [x] Commit the reviewed batch and push under the existing authorization (`24c1fa3d`).
- **Status:** complete; Linux target verification remains unavailable in the current environment.

## Scope Boundaries

- Keep Windows behavior and the Windows-only Game Mode/idle/power probes intact.
- Do not claim Linux build/runtime or either POSIX runtime UI behavior based on a macOS host check.
- If stable volume identity or mount-boundary safety cannot be established for a filesystem, fail closed for that root instead of silently weakening the boundary.


## Errors Encountered
| Error | Attempt | Resolution |
|---|---|---|
| Initial status-document update did not match the exact Phase 4 status text and stopped before writing | 1 | Re-read the plan and corrected the exact wording before updating |
