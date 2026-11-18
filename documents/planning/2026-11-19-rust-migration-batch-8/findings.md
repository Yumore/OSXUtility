# Findings & Decisions

## Current Repository State
- Worktree was clean at 794a2ad867f58234da2d08c38730233eea9de06d; origin/main matched. Batch 7 was pushed and verified.
- The full Rust migration remains active. Kudu full-stage coverage is false; old-language cleanup remains gated.

## Candidate Gap: Kudu CVE Scheduled Task
- KuduScheduleTaskType::CveScan remains in the serialized task enum and can load from a saved schedule. The unified task creation list intentionally omits it; the legacy app UI labels it as a compatibility task.
- The active schedule runner currently marks this task partial with “CVE scan provider not migrated” and does not query results.
- The checked-in upstream useScheduledScan cve-scan branch calls window.kudu.cveFetch() and adds the returned result count to the scheduled history category. The separate cloud-agent cve-scan command submits inventory, but that is not the local schedule hook's behavior.
- Rust already has KuduCveScannerProvider, a saved-credential adapter, and a Windows Cloud API provider. The panel and app-cli use the same read-only query path.
- The proposed schedule slice fetches the first page with severity all, search empty, counts returned vulnerabilities, records only a count in schedule history, and leaves autoApply unused. A failed query becomes partial; cancellation is checked before and after the bounded synchronous network request.
- Platform scope is Windows: the current saved-credential CVE panel/provider are Windows-only, and the schedule runner is driven by WindowsKuduScheduleRuntimeProvider. Non-Windows persisted compatibility entries must retain an explicit partial status without making a network call.

## Parallel Audits
- Cleaner Plus audit found one user-visible Rust mismatch: icon activation restored only and never toggled a visible window to the tray. It also confirmed the old Python app and installer are not in the OSXUtility release allowlist.
- PowerShell audit found no first-party module gap reachable from the current product/release path. One historical CombinedScanFlow difference is only imported by Pester tests; do not reintroduce its global ClamAV gate into Rust.
- Kudu schedule audit found no POSIX schedule runtime, schedule panel, runner, Kudu system-cleaner provider, or Kudu scan-history provider. Do not just remove cfg(windows): existing runner services are Windows-specific. The smallest future POSIX slice should be application-running, scan-only CleanerSystem after implementing the POSIX runtime, safe local clock/DST handling, provider, and bounded history storage.

## Verification Limits
- Targeted Rust 2021 rustfmt and `git diff --check` pass for the touched Rust implementation files. No build, tests, Windows/Linux target compile, Cloud query, or desktop runtime validation was performed.
- The schedule/CVE change is Windows-only and app-ui/unified both construct the shared runner; macOS/Linux schedule functionality remains unimplemented.
