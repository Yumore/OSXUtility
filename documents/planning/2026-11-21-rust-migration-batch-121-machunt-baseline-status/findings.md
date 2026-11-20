# Findings & Decisions

## Requirements
- Match `OSXUtility/Resources/machunt.sh` section 17 baseline behavior in the Rust report.
- Report baseline creation/clean comparison as complete, newly added persistence or login items as review, and unavailable/unsafe inventories or baseline I/O failures as incomplete.
- Preserve removal-only informational behavior, baseline storage semantics, and the existing no-score-change contract.
- Expose the structured status in Material and standalone CLI without changing the JSON schema or app-integration scan scope.

## Research Findings
- Batch 118's current coverage audit lists the persistent baseline collector as lacking a `CheckStatus`; Batch 120 changed only the neighboring section 16 quarantine collector and did not modify baseline behavior.
- Legacy section 17 is disabled when `APP_INTEGRATION=1`. On a first standalone scan it saves a baseline and reports success; later scans alert on additions, report removals as usually normal, and keep the saved baseline unchanged until the user accepts the current state.
- Rust `baseline::scan` already implements a bounded snapshot, baseline creation/comparison, informational removal notes, and a `baseline_snapshot` for the Material accept-current action. It currently returns no `CheckStatus` on any branch.
- The Material action updates baseline-related notes after success/failure; Batch 121 must update the corresponding structured baseline status in the same action so the UI does not keep showing a stale scan result.
- A baseline comparison that detects additions applies the existing score penalty and emits warning findings. This behavior is established Rust behavior and must remain unchanged; removals alone do not add findings or penalty.
- `machunt_audit::CheckStatus`, `CheckOutcome`, and `Report.check_statuses` are macOS-only, while `security_ui.rs` is compiled for all targets. Batch 120's new direct Material read therefore needs a `#[cfg(target_os = "macos")]` guard; Batch 121's new UI and accept-action status updates must use the same guard.
- The main Machunt audit has `app_integration=false` by default for both Material and standalone scans, and `scan_macos` skips the baseline only when app integration is enabled. `merge_native_report` forwards baseline statuses into the common report.
- `accept_machunt_baseline` runs in the shared `UnifiedApp` impl, updates/removes baseline notes, and must put any `CheckStatus` mutation in a macOS cfg block. On successful acceptance, existing baseline `REVIEW` findings must remain visible; accepting the snapshot must not erase their risk signal.
- The pre-existing `release_package.rs` formatting edit remains unrelated and must stay untouched.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Extend the Rust baseline report through the shared `CheckStatus` model. | CLI text/HTML and Material can consume the same status without a new export schema. |
| Treat additions as REVIEW, removals alone as CLEAR, and unsafe/failed baseline inventory as INCOMPLETE. | The shell alerts on added items but describes removed items as usually fine; partial comparisons must not be presented as clear. |
| First-run baseline creation is CLEAR only after the snapshot is fully collected and saved. | A valid initial baseline is the successful first state of the shell workflow. |
| Keep a baseline `REVIEW` outcome after accepting the current snapshot when the report already contains added-item findings. | Updating the saved comparison point must not erase the scan's review evidence or its score penalty. |
| Report a successful accept action as CLEAR only when it resolves a write/read status and no additions remain; retain INCOMPLETE after truncated findings and REVIEW when prior additions are still listed. | The action replaces the comparison baseline but cannot erase scan-time evidence or hidden-item limits. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
