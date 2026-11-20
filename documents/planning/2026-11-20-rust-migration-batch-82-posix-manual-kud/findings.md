# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration with the existing egui + Material interface and Windows/macOS/Linux platform split.
- Avoid presenting source-file counts as a migration percentage.
- Preserve old serialized data and do not remove legacy/upstream sources without parity and reachability evidence.

## Research Findings
- `KuduScheduleRuntimeProvider::run_now` records a matching entry in the provider's in-memory `manual` map on both POSIX and Windows.
- Both providers compute `is_manual` before dispatch, but `KuduScheduleRunTrigger` previously omitted trigger origin.
- The POSIX and Windows schedule runners both wrote `scheduled: Some(true)` for every completed scan, including user-triggered Run now executions.
- Batch 71 dashboard history reads the existing `PosixKuduScanHistory`; adding a separate manual scan writer would have invented an operation path. The actual gap is classification of user-triggered schedule runs.
- The Windows-specific App Space scanner/recycle workflow remains outside this change; it must not be conflated with the POSIX scan-history store.
- Current baseline before this batch: Rust 769, JS/TS 553, PowerShell family 227 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift 0, C# 0 tracked files. Counts include upstream/support/packaging and do not represent feature completion.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Carry a `scheduled` boolean on the shared run trigger | The platform runtimes know whether dispatch came from a due occurrence or an explicit Run now request. |
| Missing serialized values default to `true` | Existing trigger payloads had no origin field and were historically recorded as scheduled. |
| Keep history schema unchanged | `ScanHistoryEntry.scheduled` already expresses the required distinction. |
| Update both platform providers and runners | Keeps behavior aligned even though this host validates only the macOS/POSIX build. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial combined patch failed a context match | Reapplied as focused patches and confirmed every trigger constructor and history writer. |

## Resources
- `runtimes/app-core/src/features/automation/kudu_schedule.rs`
- `runtimes/app-platform-posix/src/features/automation/kudu_schedule.rs`
- `runtimes/app-platform-windows/src/features/automation/kudu_schedule.rs`
- `runtimes/app-unified/src/features/automation/{posix_kudu_schedule_runner,kudu_schedule_runner}.rs`
