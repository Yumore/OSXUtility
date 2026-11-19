# Task Plan: Rust Migration Batch 48 - POSIX Kudu System Cleanup

## Goal

Complete the missing POSIX Kudu system-cleaner operation by moving explicitly confirmed, selected scan candidates to the platform Trash on macOS/Linux, with live scan-session, exclusion, recency, and file-identity checks.

## Next Step

Continue the documented open Rust migration gaps in the next batch.

## Current Phase

Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm upstream Kudu system-cleaner scan/clean behavior and Rust provider/UI contract.
- [x] Identify the POSIX provider refusal and the existing shared Trash dependency.
- [x] Define non-permanent, exact-confirmation, stale-identity, exclusion, and recency requirements.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Retain only scan-time identity for candidate IDs in the current scan session.
- [x] Revalidate the current session and exact selected IDs before action.
- [x] Use the OS Trash API and preserve a candidate if Trash fails.
- [x] Read current exclusions and recent-file protection before moving candidates.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement POSIX scan-session identity storage and selected-candidate recycle.
- [x] Keep a private same-parent recovery link and invoke Trash on the original path.
- [x] Honor configured exclusions and current recency cutoff at operation time.
- [x] Update existing migration demand/logger with the supported POSIX behavior.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and diff checks.
- [x] Check for existing Cargo work, then run a locked offline macOS host check.
- [x] Independently review identity checks, confirmation, restore-on-failure, and scan lifecycle; no tests were run.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Complete the plan and report remaining cross-platform validation limits.
- **Status:** complete

## Key Questions

1. Are all scan candidates regular files? Yes. POSIX traversal emits regular files only; recursive directories are traversed and not offered as candidates.
2. Is Trash failure recoverable without deleting the candidate? Keep a hard-link recovery copy, restore it if the original disappears, and retain it if the outcome is uncertain.

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Use the platform Trash API; never fall back to permanent deletion. | The Rust provider contract and UI explicitly promise recycling selected system-cleaner items. |
| Revalidate the scan identity and current Kudu exclusions/recency before moving a candidate. | A stale ID or changed setting must not authorize a different or newly protected file. |
| Keep a private same-parent hard-link recovery copy while calling Trash on the original path. | The Trash API records the original path for restore; trashing a staged path would point recovery at a temporary directory. |
| Retain the recovery copy if Trash outcome or restoration is uncertain. | Removing the last verified copy after an ambiguous filesystem result could lose the candidate. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| None | 1 | — |

## Notes

- Existing planning scripts default to `.planning/`; all planning files remain under the project-required `documents/planning/` path.
- This batch adds POSIX App Space candidate recycling; scheduled POSIX system scans continue to be scan-only. POSIX browser-process termination remains unsupported and is rejected explicitly when requested.
