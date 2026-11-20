# Task Plan: Batch 105 Windows Kudu YARA conditional updates

## Goal
Port Kudu's conditional rule-bundle update behavior to the Rust Windows provider while preserving manual update policy, full-bundle integrity, cache rollback, and backward compatibility; POSIX already implements the version header and HTTP 304 handling.

## Next Step
Commit only the reviewed Batch 105 implementation and planning/demand records, then push and verify `origin/main`.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the migration ledger records missing HTTP 304/version-header optimization
- [x] Inspect pinned upstream request/header/304 behavior
- [x] Verify POSIX already sends the version header and handles 304
- [x] Trace Windows request, metadata, and cache activation paths
- [x] Record compatibility and integrity invariants in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define bounded, validated version header and 304 result semantics for Windows
- [x] Preserve manual update policy and old-cache compatibility
- [x] Identify POSIX and Windows validation available on this host
- **Status:** complete

### Phase 3: Implementation
- [x] Add conditional requests to the Windows updater using its current validated cache metadata
- [x] Ensure 304 revalidates the unchanged active cache and returns a no-change result
- [x] Update migration demand records
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run targeted formatting and diff checks
- [x] Independently review HTTP status, cache, integrity, and old metadata paths
- [x] Record unavailable platform/runtime validation precisely
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit only reviewed Batch 105 changes
- [ ] Push to the previously requested remote and verify sync
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep rule refresh explicitly user-triggered. | Prior user preference and migration ledger explicitly reject restoring startup or scheduled network checks. |
| Verify upstream and both platform implementations before editing. | The audit statement was stale for POSIX; verification narrowed the real gap to Windows without weakening bundle integrity or cache behavior. |
| Do not hold the rule-cache lock while making the HTTPS request. | Avoid blocking scans/other processes during network I/O; after 304, reacquire the lock and compare the fully validated metadata snapshot before reporting no change. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial findings patches had stale context and one `rg` invocation parsed the pattern as an option. | Re-read current files, used exact literal writes for the planning record, and corrected the search command. |
| Full `rustfmt --check` on `app-platform-windows/src/lib.rs` reports existing reorder/wrapping differences. | Do not reformat unrelated exports; run scoped checks on changed implementation modules and manually review the small re-export hunk. |
