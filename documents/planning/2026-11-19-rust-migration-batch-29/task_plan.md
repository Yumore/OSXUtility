# Task Plan: Rust Migration Batch 29 - Remaining Platform Parity

## Goal
Continue full-project Rust migration across four open areas: Android CLI parity, pi-rust Material commands, Windows Kudu registry MRU, and macOS quarantine-event SQLite. Implement each verified feature only through existing reachable Rust contracts and preserve legacy sources until parity and reachability reviews pass.

## Next Step
Continue with the Windows MRU group-snapshot/recovery contract and macOS descriptor-anchored SQLite VFS design; verify Android CLI on a supported target when available, then take the next safely reachable parity slice.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the full project objective and preserve egui + Material, cross-platform behavior, and three-language UI.
- [x] Verify Batch 28 is pushed and the worktree is clean before starting.
- [x] Identify exact missing behaviors and current Rust integration seams in all four lanes.
- [x] Do not add or run tests unless explicitly requested.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep Android, Pi, Windows MRU, and macOS quarantine changes in disjoint ownership areas; root owns shared localization, integration, review, and delivery.
- [x] Reject placeholder behavior; document hard safety/API blockers with evidence.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement exact, reachable parity gaps that can use existing APIs safely.
- [x] Keep platform behavior gated by compile target/runtime detection and preserve three-language UI labels.
- [x] Do not delete legacy or upstream sources in this batch.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review every changed hunk and platform/safety boundary.
- [x] Run focused formatting, static checks, and applicable locked/offline host compilation; do not run tests.
- [x] Report uncompiled targets and unverified runtime/UI behaviors separately.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand/logger and this planning record.
- [x] Commit the related source and documentation as one change, push under standing authorization, and verify remote/worktree state.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| A lane is complete only when its Rust behavior is reachable through the shipped CLI/UI or a real platform provider contract. | Imported source or an isolated provider is not full feature integration. |
| Destructive cleanup flows require bounded discovery, identity revalidation, explicit confirmation, and recoverable failure behavior. | Prevent unrelated deletion and preserve user data when filesystem/registry state changes. |
| Defer Windows HKCU MRU cleanup until grouped list snapshot/revalidation and recoverable non-admin backup are supported. | The existing per-value cleaner and POSIX-only trace UI cannot preserve the upstream group semantics. |
| Defer macOS quarantine database deletion until a descriptor-anchored SQLite VFS and partial checkpoint result can be integrated. | Path-based database and sidecar handling is not covered by the existing file-level provider contract. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial `app-ui` macOS host check found a duplicate `unprotect_legacy_body`; after adding the missing `#[cfg(windows)]`, the check still fails on Windows-only provider APIs (`std::os::windows` etc.) when compiled for macOS. | The duplicate helper is now target-gated. This package cannot be host-validated on macOS; no Windows target standard library is installed. Keep the passing `app-unified` macOS host check distinct. |
