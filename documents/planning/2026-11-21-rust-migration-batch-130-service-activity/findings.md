# Findings & Decisions

## Requirements
- Publish Activity events for Windows service inventory scans, recovery-record reads, and confirmed change/restore/delete operations.
- Reflect running duration and typed terminal outcomes without changing service control behavior.
- Localize task titles, stages, and summaries in Simplified Chinese, Traditional Chinese, and English.
- Keep global Activity records privacy-minimized: no service names, recovery IDs, filesystem paths, or raw provider diagnostics.
- Do not run tests; preserve the unrelated `release_package.rs` edit.

## Research Findings
- `ActivityTaskCenter`, `ActivityTaskHandle`, and `ActivityTaskReporter` already implement the shared event path, elapsed time, progress stages, typed status, and bounded task history.
- `KuduServiceManagerPanel` starts three worker classes through channels but has no Activity handle: `provider.scan()`, `provider.list_recovery()`, and confirmed `apply_batch` / `restore` / `remove_recovery` operations.
- `ServiceScanReport` exposes total count, truncation, and warnings. `ServiceRecoveryListing` exposes entry and unreadable counts. `ServiceBatchResult` exposes succeeded and failed rows. These support count-only summaries and success/partial/failure classification.
- Provider error strings and service names are shown locally in the existing panel; they must not be copied into shared Activity records.
- Current HEAD is `a60f64f0056891097df14b0805d530a63f3bc67e`; the existing modified `release_package.rs` lines are unrelated and must remain unstaged.
- Task-selection revalidation found the old Batch 95 YARA gap was closed in commit `ddc1584b` (Batch 104): the Windows YARA worker and POSIX updater both call `compile_rule_sources_with_fallback`; both disable includes, persist bounded compilation summaries, and expose partial coverage. The Batch 95 statement was stale and is corrected in the existing audit.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Give scan, recovery, and action reporters separate lifetimes tied to their channel receivers. | A task completes only when its own worker outcome arrives; disconnects must become failures. |
| Report indeterminate stage progress rather than invented percentages. | Provider methods return one result and do not expose item-level progress. |
| Classify mixed batch results as `Partial`, all-failed batches as `Failure`, and clean results as `Success`. | This matches the actual per-item outcome contract. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The first candidate gap, YARA per-source fallback, was already implemented after the older audit was written. | Revalidated both platform call paths, traced the implementation to `ddc1584b`, and corrected the existing audit instead of duplicating it. |

## Resources
- `runtimes/app-unified/src/features/system/kudu_service_manager_panel.rs`
- `runtimes/app-unified/src/features/automation/activity_task_handle.rs`
- `runtimes/app-unified/src/features/automation/activity_task_reporter.rs`
- `runtimes/app-unified/src/features/automation/activity_task_center.rs`
- `runtimes/app-core/src/features/system/kudu_service_manager.rs`
- `documents/planning/2026-11-20-rust-migration-batch-95-legacy-source-audit/findings.md`
- `documents/planning/2026-11-20-rust-migration-batch-104-kudu-yara-partial-fallback/`

## Implementation Review
- Scan and recovery workers report `Success` only for complete results; scan truncation/warnings and unreadable recovery entries report `Partial`.
- Service change/restore/delete results report `Success`, `Partial`, or `Failure` from per-item counts. Worker errors and disconnects report fixed localized failure summaries.
- Activity summaries include only counts and localized action categories. Provider diagnostic strings remain in the existing panel error surface and are not copied into shared Activity.
- The panel serializes its worker classes; `activity_language` is captured at task start, so the terminal summary matches the task title even if the UI locale changes before completion.
- The independent review found no uncovered terminal channel path or change to confirmations/provider behavior. The separate `release_package.rs` formatting edit remains outside this batch.

## Verification Limits
- Locked offline macOS host `cargo check` passed for `app-unified`; this validates the host build only.
- Windows Rust standard libraries are absent on this host, so the The Windows-only panel was formatted and statically reviewed; constructor wiring in `main.rs` was reviewed directly because that file has pre-existing rustfmt drift. Neither was Windows-target-compiled.
- No tests, Windows runtime, GUI, or device checks were run.
