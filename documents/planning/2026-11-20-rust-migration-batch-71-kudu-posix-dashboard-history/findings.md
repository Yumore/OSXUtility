# Findings & Decisions

## Requirements
- Continue complete project-wide Rust migration with unified egui + Material UI and cross-platform behavior.
- On macOS/Linux, make Kudu dashboard scan-history counters available from the real POSIX Rust history store.
- Keep missing/unsupported history distinct from a successfully loaded empty history; do not fabricate zeros.
- Preserve existing Windows history behavior and do not fake the broader provider contract.
- Do not add or run tests unless requested; record host compile and runtime validation separately.

## Research Findings
- The project baseline is `7e142a2e`; `HEAD == origin/main` and the tracked tree was clean before this batch.
- Pinned Kudu v3.8.0 uses a shared `history.json`-style history model. The existing Material dashboard displays lifetime items cleaned, bytes saved, and scan totals from `summarize_history`.
- `runtimes/app-unified/src/features/platform/kudu_dashboard_counts.rs` only calls `load`; it does not use cloud history, cleanup receipts, deletion queries/exports, or reveal operations.
- `runtimes/app-core/src/features/monitoring/kudu_history.rs` defines the narrow `KuduScanHistoryStore` contract (`load` and `record`). `KuduHistoryProvider` already implements that narrow trait through a blanket impl.
- `runtimes/app-platform-posix/src/features/monitoring/kudu_scan_history.rs` implements `KuduScanHistoryStore` and is already passed to `PosixKuduScheduleRunner`. Its JSON is validated and bounded; the provider uses the existing Kudu data directory, safe metadata checks, a cross-process lock, and atomic replacement.
- The POSIX store resolves the same Kudu user-data directory as `PosixKuduSettingsStore` (`~/Library/Application Support/Kudu[-Dev]` on macOS and `${XDG_CONFIG_HOME:-~/.config}/Kudu[-Dev]` on Linux) and reads/writes `history.json` there.
- Current `UnifiedApp::refresh_dashboard_counts` passes `Some(AppSpacePanel::history_provider())` only on Windows and `None` on non-Windows targets, making those dashboard counters explicitly unavailable even though a real POSIX scan-history provider exists.
- The existing POSIX provider currently records scheduled scan runs. This batch exposes whatever valid Kudu history is already present to the dashboard; it does not add history recording to manual POSIX scan or cleanup flows, and it does not claim that unsupported POSIX App Space receipts/deletion logs are migrated.
- `AppSpacePanel` itself remains backed by Windows cleanup providers. This batch only wires its existing scan-history data to the shared dashboard; it does not claim that Windows-only App Space cleanup, receipts, or deletion history are migrated to POSIX.
- Earlier stale migration claims were rechecked: Kudu Registry MRU is already in the Rust POSIX/Windows privacy-traces implementation; the open macOS quarantine SQLite mutation remains deferred by the existing VFS/sidecar safety audit.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Change dashboard aggregation to accept `KuduScanHistoryStore`. | That is the exact read capability needed and prevents coupling dashboard summaries to unrelated Windows history operations. |
| Reuse `PosixKuduScanHistory` on `cfg(unix)` (macOS/Linux). | It is the current real POSIX source of validated Kudu scan-history rows. |
| Preserve `None` on platforms with no provider; keep failures unavailable. | A missing provider or read error is not evidence of an empty history. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `runtimes/app-core/src/features/monitoring/kudu_history.rs`
- `runtimes/app-platform-posix/src/features/monitoring/kudu_scan_history.rs`
- `runtimes/app-platform-windows/src/features/monitoring/kudu_history.rs`
- `runtimes/app-unified/src/features/platform/kudu_dashboard_counts.rs`
- `runtimes/app-unified/src/main.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`

## Visual/Browser Findings
-
