# Task Plan: Rust Migration Batch 8 (2026-11-19)

## Goal
Continue the full migration by restoring Cleaner Plus tray activation parity and replacing the Windows Kudu saved-CVE scheduled-task no-op with the existing Rust Cloud query path. Keep the overall migration active and document newly confirmed cross-platform gaps.

## Next Step
Complete independent review, separate local commits for the tray and CVE issues, push them under the existing authorization, then begin the larger POSIX Kudu schedule slice. The POSIX scheduler requires its own runtime, scan-only system-cleaner provider, scan-history storage, and local-time/DST-safe scheduling; do not unlock Windows-only UI cfgs without those providers.

## Current Phase
Phase 2

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm clean main/origin state after batch 7
- [x] Find the tray activation and persisted CVE schedule parity gaps
- [x] Trace product, upstream, provider, history, and platform call chains
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define four lanes: tray/CVE implementation; Cleaner Plus Python parity; Kudu schedule scope; PowerShell reachability
- [x] Create this plan under documents/planning
- [x] Confirm service wiring and execution/history contract from source
- **Status:** complete

### Phase 3: Implementation
- [x] Toggle tray window visibility on icon activation; preserve menu Restore and suppress duplicate double-click events
- [x] Run the existing read-only Kudu CVE page query for persisted cve-scan tasks on Windows in both schedule-runner callers
- [x] Record count-only CVE findings in schedule history; preserve partial/error and cancellation behavior
- [x] Keep CVE unavailable for new schedule creation; accurately document that scheduler/runtime itself is Windows-only
- **Status:** complete

### Phase 4: Verification
- [x] Independently review changed tray and schedule call paths, provider visibility, platform cfgs, and history contract
- [x] Run targeted formatting and diff checks; do not add/run tests unless requested
- [x] Record compile/runtime/platform limits
- **Status:** complete

### Phase 5: Delivery
- [ ] Stage each issue separately and make local commits; push under existing authorization
- [ ] Verify remote main and clean worktree
- **Status:** pending

## Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve cve-scan as a legacy persisted-task compatibility item; do not add it to the new-task list | The active unified scheduler task list excludes it, and app-ui labels it as legacy compatibility. Existing saved entries still deserialize and run. |
| Reuse the existing Rust read-only Kudu CVE provider | Upstream local schedule calls cveFetch and records returned result count; it does not submit installed-app inventory itself. |
| Keep the schedule summary count-only | Existing history contract stores category counts; CVE names, descriptions, and app inventory should not be copied into schedule history. |
| Treat the scheduler as Windows-only in this slice | The schedule panel, runner, runtime, and provider construction are all cfg(windows); POSIX has no schedule runtime/history/system-cleaner provider. |
| Start POSIX scheduling with an application-running, scan-only system task | This requires a POSIX runtime with local timezone/DST handling, a real system-cleaner provider, and bounded scan-history storage before UI integration. |
| Keep full migration active | Other Kudu stages, Cleaner Plus/PowerShell reachability, pi-rust diagnostics/CLI, and platform verification remain open. |

## Errors
| Error | Resolution |
|-------|------------|
| An exploratory search targeted a nonexistent app-integration CVE file path | Located the provider in app-platform-windows and its adapters in app-unified and app-ui. |
