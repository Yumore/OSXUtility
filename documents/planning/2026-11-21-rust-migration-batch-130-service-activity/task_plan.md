# Task Plan: Batch 130 Windows Service Manager Activity Events

## Goal
Connect the unified Windows Service Manager's asynchronous scan, recovery-record load, and confirmed service operations to the shared Activity `TaskEvent` stream. Preserve provider behavior and confirmations, report running duration and typed terminal status, and keep Activity summaries localized and free of service names, IDs, paths, and provider diagnostics.

## Next Step
No remaining work after the scoped commit is pushed and the remote/worktree state is confirmed.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the existing shared `ActivityTaskHandle` / `ActivityTaskReporter` contract.
- [x] Trace the Windows service scan, recovery-load, and operation worker lifecycles.
- [x] Revalidate and correct the stale Kudu YARA fallback finding encountered during task selection.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep Activity instrumentation at the panel boundary; do not change service providers or confirmation policy.
- [x] Define localized count-only summaries and typed `Success` / `Partial` / `Failure` outcomes.
- **Status:** complete

### Phase 3: Implementation
- [x] Inject the shared Activity handle and publish start/stage/terminal events for all three worker classes.
- [x] Localize new task labels and summaries in Simplified Chinese, Traditional Chinese, and English.
- [x] Snapshot the task-start language so terminal summaries remain consistent if the UI locale changes during work.
- **Status:** complete

### Phase 4: Verification
- [x] Run formatter, whitespace check, and locked offline host `cargo check` (no tests).
- [x] Independently review all terminal paths, privacy boundaries, and unrelated worktree changes.
- [x] Record that Windows-only cfg code was not target-compiled because Windows Rust standard libraries are not installed on this macOS host.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration progress/demand records and this task log.
- [x] Commit only this batch and push to the already-authorized remote.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use non-cancellable task metadata because the current provider methods expose no cancellation contract. | Activity must describe actual behavior and not promise cancellation that the worker cannot honor. |
| Use count-only summaries and fixed localized errors. | Service names, recovery IDs, paths, and provider messages can contain machine-specific information. |
| Mark scan/recovery results partial when they report truncation or unreadable entries. | A successful worker return can still represent incomplete coverage. |
| Keep the Kudu YARA source-recovery code unchanged. | Shared fallback already exists for Windows and POSIX in commit `ddc1584b`; the earlier audit claim was stale. |
| Preserve `release_package.rs` and avoid tests. | The file contains a pre-existing user edit, and this session's instructions prohibit tests unless requested. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
