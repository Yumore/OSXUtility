# Findings & Decisions

## Requirements
- Add macOS/Linux Material support for manual Kudu system scans, candidate review, explicit confirmation, selected cleanup, and receipts/history.
- Preserve explicit user confirmation and the existing candidate identity checks; do not infer cleanup success from scan history.
- Keep project planning files under `documents/planning/` per the supplied AGENTS.md.
- Do not run tests unless asked. Validation may include formatting, diff checks, and Cargo check.

## Research Findings
- POSIX `PosixKuduSystemCleaner` already scans and recycles selected candidates, including retries while a scan session remains valid. It is currently wired into scheduled scan execution only.
- The unified app gates the App Space cleanup panel and receipt panel to Windows. POSIX has `KuduScanHistoryStore` for scan results but no `KuduHistoryProvider` implementation for confirmed cleanup receipts.
- Existing Material `AppSpacePanel` and `KuduCleanupReceiptsPanel` are constructed from Windows-specific cleaner/history types, so exposing the POSIX backend requires either platform-neutral panel contracts or a parallel POSIX panel that shares the view semantics.
- The core `KuduSystemCleanerProvider` already includes retry-receipt hooks, and POSIX implements them with scan-session-bound, expiring failure caches. The receipt panel can consume a platform-neutral cleaner trait if its storage side is also narrowed to a cleanup-receipt contract.
- `KuduHistoryProvider` is a broad interface for scan, cloud, cleanup receipts, and deletion logs. Implementing it wholesale for POSIX solely to reuse cleanup receipts would expose unrelated unsupported capabilities; prefer a narrow receipt-store trait, or explicitly keep unrelated receipt actions unavailable on POSIX.
- The existing receipt UI is large and Windows-typed but already calls the cleaner only through its common cleaner operations and uses retry hooks from the core trait. The scan/review/confirm UI is tightly coupled to Windows-managed cleanup, so a focused POSIX panel may be safer than changing the Windows App Space feature surface.
- Windows receipt storage strips paths when `settings.cleaner.keepDeletionLog` is disabled. `new_cleanup_receipt` includes candidate paths even when `path_logging` starts false; the POSIX store must apply that same shared setting before persisting or exporting details.
- POSIX exposes `PosixKuduSettingsStore` as a `KuduSettingsProvider`; the receipt store can receive that same provider and read `settings.cleaner.keepDeletionLog` through `read_config`, matching the Windows policy without unsafe direct config parsing.
- The existing receipt view also supports retry and export; it can be shared across platforms by depending on `KuduSystemCleanerProvider` and a new narrow cleanup-receipt store contract. Its history-sharing action depends on the broader Windows history provider, so make sharing optional and omit it on POSIX.
- The POSIX cleaner exposes cancellation during scan, explicit confirmation tokens for cleanup, candidate identity checks, expiring failed-item retry data, and result payloads sufficient to create receipts. Cleanup itself does not expose cancellation/progress beyond its synchronous result.
- POSIX `recycle_selected` rechecks each selected file against the scan identity/recency/exclusion state and uses the system trash (`trash::delete`). It can optionally close known browser processes based on `settings.cleaner.closeBrowsersBeforeClean`; the Material panel should retain the explicit warning/opt-in toggle.
- Cleanup navigation currently exposes `CleanupReceipts` only on Windows and its receipt panel result is routed into Windows `AppSpacePanel`. The POSIX path needs its own scanner panel and receipt tab routing while retaining the shared material receipt view.
- The migration ledger's Batch 71 entry explicitly leaves POSIX manual scan history and receipts open.
- The user-facing flow must distinguish unsupported platform targets and partial scans from complete coverage.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use the existing POSIX cleanup provider and extend its composition rather than duplicating its scan/recycle operations | Reuses the already implemented candidate/session safeguards and keeps platform behavior centralized. |
| Make receipt persistence specific to confirmed cleanup operations | Scheduled/manual scans are observations; they are not proof that the user approved or completed cleanup. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `init-session.sh` writes plans under `.planning/`, while AGENTS.md requires `documents/planning/` | Ran the initializer in a temporary directory and moved its generated plan files to `documents/planning/`; the temporary selector files were removed with `unlink` and `rmdir`. |
| First type search assumed flat `app-core/src/kudu_*.rs` paths | Located module files under `app-core/src/features/{cleanup,monitoring}/` and continued with the actual source paths. |
| Running rustfmt through `main.rs` also reformatted unrelated child modules | Restored unrelated files and kept only the Batch 85 main wiring. Focused formatting checks and diff review were rerun. |

## Batch 85 Implementation Review
- POSIX now has a separate manual cleaner instance from the scheduled runner, preserving the scan-session identity used during candidate review and retry.
- The manual Material flow is cancellable during scan, shows unsupported/admin-required targets, filters and paginates candidates, requires explicit selected-item confirmation, and calls the existing POSIX recycler, which revalidates candidate identity before moving files to system trash.
- Browser closing remains an explicit checkbox initialized from `cleaner.closeBrowsersBeforeClean`.
- Manual receipts are persisted separately from scan history. The receipt index is capped at 100 entries/4 MiB, detail files at 32 MiB, detail reads are paged by 50, and the receipt directory/files use private permissions and bounded atomic I/O.
- Receipt details follow `cleaner.keepDeletionLog` on write/export. Clearing first replaces the index and then removes details; a failed detail deletion leaves private orphan data but does not leave visible receipts pointing to missing details, and the clear action reports the failure.
- The shared receipt UI remains available on POSIX with retries, export, and clearing. POSIX does not show history sharing because it intentionally implements only the receipt store, not the full cloud/deletion-history contract.
- Host compilation proves the macOS cfg path only. Linux and Windows cross-target compilation, runtime/UI interaction, and tests remain unverified.

## Post-delivery Retry State Review
- The original Batch 85 code was already committed and present on `origin/main` as `9554dceb` when this task resumed.
- The Unix `CleanupReceipts` route retrieved retry results but discarded both the execution and receipt, unlike the Windows route that updates its cleanup panel. After a successful POSIX retry, the provider had removed those candidates from its session while the manual UI still displayed them.
- The local correction routes retry results into `PosixSystemCleanupPanel::apply_retry_result`: only successfully recycled IDs leave the active scan/selection; failed IDs remain, and confirmation is reset so the user must reconfirm. Receipt errors are also surfaced.
- The focused macOS host Cargo check validates this macOS cfg path. Linux target/runtime, tests, and GUI interaction remain unverified. The correction will be delivered as a follow-up because the original Batch 85 commit is already pushed and must not be rewritten.
- Candidate removal now uses a `HashSet` of successful IDs, keeping reconciliation bounded for large scan results; both initial cleanup and receipt retry share this path.

## Resources
- `runtimes/app-platform-posix/src/features/cleanup/kudu_system_cleaner.rs`
- `runtimes/app-platform-posix/src/features/monitoring/kudu_scan_history.rs`
- `runtimes/app-unified/src/features/cleanup/cleanup_ui.rs`
- `runtimes/app-unified/src/main.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
