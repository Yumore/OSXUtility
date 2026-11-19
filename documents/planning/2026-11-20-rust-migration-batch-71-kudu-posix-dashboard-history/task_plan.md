# Task Plan: Rust Migration Batch 71 - Kudu POSIX Dashboard History

## Goal
Make the Kudu dashboard's lifetime scan and cleanup counters available on macOS and Linux by wiring the existing safe POSIX scan-history store through the dashboard's narrow history contract.

## Next Step
Continue the overall Rust migration from the next verified cross-platform feature gap; preserve the scope and validation limits recorded for this batch.

## Current Phase
Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the current goal, clean synchronized baseline, and actual Kudu history gap.
- [x] Verify that the POSIX schedule runner already records validated history through `PosixKuduScanHistory`.
- [x] Confirm the dashboard only needs `load`/`record` scan history and should not depend on unrelated cloud, receipt, or deletion-history methods.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Use the existing narrow `KuduScanHistoryStore` contract for dashboard aggregation.
- [x] Reuse the existing POSIX provider and its safe file, lock, and size-bound handling; do not add a stub `KuduHistoryProvider`.
- **Status:** complete

### Phase 3: Implementation
- [x] Wire the dashboard aggregate loader to the narrow scan-history trait.
- [x] Supply `PosixKuduScanHistory` for macOS/Linux and preserve the Windows provider.
- [x] Keep unavailable counters distinct from known zero-count history.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review platform cfgs, unavailable/empty/error behavior, and history-schema reuse.
- [x] Run focused formatting and `git diff --check`; do not add/run tests unless requested.
- [x] Run feasible locked/offline host compilation with no parallel builds.
- [x] Record that whole-file `rustfmt --check` on `main.rs` reports pre-existing formatting drift across unrelated code; the touched hunk was reviewed without reformatting unrelated sections.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand and logger with implementation and validation boundaries.
- [x] Commit the reviewed batch and push under the user's existing authorization.
- [x] Verify remote synchronization and leave the overall migration goal active.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Narrow the dashboard dependency to `KuduScanHistoryStore` instead of implementing the full `KuduHistoryProvider`. | The dashboard only calls `load`; the full provider also owns cloud history, cleanup receipts, deletion logs, exports, and reveal behavior. Implementing those unrelated methods here would expand scope and risk stubs. |
| Reuse the POSIX store that already backs scheduled Kudu scan history. | It preserves the current JSON schema, bounded reads, identity checks, atomic writes, and lock semantics. The dashboard reflects records actually present in that shared file. |
| Keep `None` for unsupported targets and only report zero when a real provider successfully loads an empty history. | Missing support and no recorded runs have different meanings. |

## Errors Encountered
| Error | Attempt | Resolution |
|-------|---------|------------|
