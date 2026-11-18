# Findings & Decisions

## Requirements

- Continue the project-wide Rust migration in four bounded, non-overlapping work lanes.
- Preserve the egui + Material UI, platform-specific runtime detection, and cross-platform behavior.
- Do not remove first-party legacy source until corresponding Rust behavior and live/package references are verified.
- No tests were requested; do not add or run tests.

## Research Findings

- Repository is on `main`, clean, and at `18087f2a feat(migration): enable POSIX Kudu settings`; `origin/main` is aligned.
- The previous four-way batch is complete and documents remaining PowerShell compatibility and release gaps.
- Tracked first-party source is predominantly PowerShell; earlier audit found zero tracked Swift and C# source. Python files under the Cleaner Plus upstream tree require provenance review before treating them as first-party.
- A pending candidate from the previous audit is `scripts/modules/SoftwareUpdateStore.psm1`; its Rust equivalent and reachability must be verified before removal.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Give each worker a disjoint feature/source area and keep shared planning and project documents coordinator-owned | Prevent conflicting edits in the shared worktree. |
| Prefer porting live behavior; delete legacy code only after parity and reachability evidence is conclusive | Preserve migration semantics and avoid breaking compatibility. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Planning initializer uses a fixed `.planning/` root | Removed the generated plan and created this task under the required `documents/planning/` root. |
| Initial patch did not match the planning template table | Recreated files using the template's phase/status structure and direct writes. |

## Resources

- `documents/planning/2026-11-18-four-way-rust-migration/`
- `scripts/modules/SoftwareUpdateStore.psm1`
- Rust Windows Store bootstrap and software update integration (to be verified)

## Visual/Browser Findings

- None.

## Four Work Lanes

1. Software Update Store registration: `/root/defender_maintenance_audit` verifies parity and references, then ports a gap or removes only a proven-dead duplicate.
2. Hosts update: `/root/linux_yara_packaging` compares the PowerShell contract with Rust and ports a confirmed gap.
3. Download cache: `/root/posix_yara_update` compares the PowerShell cache cleanup behavior with Rust and ports a confirmed gap.
4. PowerShell runtime: `/root/powershell_runtime_gap_batch2` checks `PowerShellRuntime.psm1` against Rust runtime management and ports one confirmed gap.

Workers must not modify shared project records or checksum manifests. No test additions or runs are authorized.

## Worker Lane: Hosts Update

- Static review found the Rust core covers source parsing/normalization, conflict detection, managed-block replacement, and stale mapping counts. The Windows integration preserves UTF-8/UTF-16/GB18030 decoding, reparse-point rejection, preview validation, backup, and privileged writes.
- Product UI calls Rust `hosts::preview/apply`; `ApplyHostsUpdate.ps1` forwards to the Rust CLI. No code calls the legacy `HostsUpdate.psm1` exports, and release staging excludes `scripts/`.
- The legacy module accepts a custom HTTPS source while the Rust UI uses a fixed source. With no caller for the module, this is not confirmed as a live user-facing feature; no implementation was added in this lane.

## Worker Lane: Download Cache

- The legacy `DownloadCache.psm1` is used by the YARA-X runtime/rules and ClamAV update paths.
- Rust POSIX YARA rules currently use a uniquely named temporary archive deleted on drop. This differs from the Windows Rust maintainer and legacy behavior, which retain a validated rules archive for reuse by commit.
- The POSIX updater now reuses only a regular bounded ZIP whose SHA-256 matches a matching active manifest; the archive is re-hashed on the same safe file handle used for extraction. Invalid regular caches are removed and re-downloaded; symlinks and non-regular paths fail closed.
- Cache publication is best-effort: an unsupported hard-link or directory sync failure is surfaced in result output but does not prevent activating an already verified rule version. Temporary partial downloads are removed on drop. The Windows GNU target is not installed, so only the POSIX path was compiled here.

## Coordinator Review: Rootkit Detection

The coordinator separately compared all five legacy Rootkit checks with `app-core` and the Windows provider. The Rust core covers hidden processes, services, startup values, Hosts entries, and running driver names. Startup roots match HKCU/HKLM Run and RunOnce. Rust uses three Toolhelp snapshots around CIM enumeration to reduce process-race false positives, versus two in the legacy implementation. Rust reports unavailable checks as partial/failure while the PowerShell code suppressed some CIM errors. No definite missing behavior was found. The legacy module remains imported by `DefenderMaintenance.Tests.ps1`; the compatibility dispatcher forwards its mode to the Rust CLI rather than invoking the module. Deletion is not justified while the test import/reference remains.

## Worker Lane: Software Update Store Registration

- Rust now retains a current-user Store query error as diagnostic context, then checks whether the Store package is installed device-wide before deciding whether to register the current user. This matches the legacy fallback more closely.
- The old module has no exact import or function call in live source and is absent from release staging, but it remains in `Sha256Sums.txt`. It was retained because parity is still partial and the user requested cleanup only after full migration.
- Remaining behavior differences: PowerShell warns on `RemoveWindowsStore=1` but can still try registration; Rust honors the policy and skips registration. PowerShell suppresses policy-read errors; Rust reports them. Both continue the selected update engine unless canceled.
- The Windows-only AppX code was reviewed statically; the Windows target libraries are not installed here, so it was not type-checked or run against AppX.

## Worker Lane: PowerShell Runtime

- No active product callsite was found for `PowerShellRuntime.psm1`; related calls remain only in archived legacy scripts. The release orchestrator excludes the scripts directory and `runtimes/powershell/`, and existing demand notes say bundled PowerShell is not an application runtime.
- No Rust runtime downloader was added without an active product behavior to replace. The source and hash entries remain for the future cleanup audit.


## Final Batch Outcome

- Two Rust gaps were fixed: Store device-package fallback after a current-user query error, and validated POSIX ReversingLabs archive cache reuse.
- Hosts and PowerShell runtime lanes found no confirmed live migration gap; Rootkit parity was independently reviewed. No legacy module was deleted because the overall cleanup condition remains unmet.
- Static review and locked/offline macOS app-unified compilation passed after correcting one compile-time result-call mismatch. Windows AppX type-checking/runtime and all tests remain unverified.
