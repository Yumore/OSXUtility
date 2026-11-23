# Findings & Decisions

## Requirements
- Interpret “clean non-Rust resources” in light of the standing full-Rust migration: remove retired first-party source implementations, not runtime assets or operational tooling by extension alone.
- Preserve resources still needed for build, packaging, platform integration, policy data, localization, certificates/licenses, and vendored sources unless current references prove them unused.
- Preserve the clean task-start worktree and avoid altering unrelated files.

## Research Findings
- At task start, branch `main` was at `13ad5f8b` (`资源整理和 UI 调整`) and the worktree was clean.
- `documents/planning/.active_plan` points to the completed `2026-11-20-rust-migration-batch-56-pi-share`; its plan/progress/findings all report Phase 5 complete. This cleanup therefore has its own plan under `documents/planning/2026-11-23-cleanup-non-rust-resources/`.
- The Rust cross-platform integration demand says `configs`, `assets`, `licenses`, Win11Debloat data, platform runtime files, ClamAV/YARA databases, and diagnostics/documents have separate build/runtime/documentation roles; it also reports remaining Swift feature parity and unfinished migration work.
- The tracked tree contains many non-Rust file extensions, including JSON policy/model data, YARA rules/databases, DLL/EXE runtime dependencies, PowerShell helpers, upstream TS/JS/Python trees, icons, fonts, and project documentation. These require reference-based classification; deleting by extension would break features and third-party notices.
- `documents/loggers/2026-11-20-rust-migration-batch-86-pi-message-copy.md` explicitly states the whole project is not yet Rust-complete and lists remaining migration audits, so retained code still requires reachability checks before cleanup.
- Initial first-party source inventory (excluding vendored `upstream/`, portable runtime files, backups, diagnostic scripts, and archives) found no tracked `.swift` or `.cs` files. The apparent Python sources are in the vendored `scripts/cCleanerPlus/upstream` tree, not first-party replacement candidates.
- The main remaining first-party non-Rust source volume is PowerShell (`scripts/modules`, Windows release/orchestration scripts, and a third-party Win11Debloat integration). These must be checked for active Rust build/runtime references and migration parity before removal.
- A focused reference scan of `scripts/modules/*.psm1` found no non-archival source references to `HostsUpdate.psm1`, `PowerShellRuntime.psm1`, `ReleasePackage.psm1`, `ReportWriter.psm1`, `SoftwareUpdateStore.psm1`, or `YaraXScan.psm1`; other modules remain imported by `scripts/DefenderMaintenance.Tests.ps1` or called by those modules. This is only a candidate list until package manifests, historical references, and Rust feature parity are verified.
- The migration demand already records `HostsUpdate` as superseded by Rust, `ReportWriter` as unused in active product/release paths and replaced by Rust, and `PowerShellRuntime` as unreachable from the current app. The same demand cautions that historical hashes, compatibility scripts, third-party sources, and tests must not be mistaken for product code.
- `Sha256Sums.txt` contains hash entries for some legacy PowerShell modules and is still consumed by Rust Windows release staging; any deletions must remove only the stale file-specific entries without perturbing active runtime hashes or manifest format.
- Classification after checking the active release path and prior migration audit:
  - **Delete:** `scripts/modules/PowerShellRuntime.psm1` (no active callsite; its only executable reference is in a legacy backup; the current release excludes scripts and bundled PowerShell); `scripts/modules/ReleasePackage.psm1` (no active callsite; Rust `ReleasePackageService` and Rust orchestration handle staging, validation, manifests, and archives); `scripts/modules/ReportWriter.psm1` (no active callsite or release inclusion; Rust report generation/redaction is active).
  - **Keep:** `HostsUpdate.psm1` because historical custom-source usage is unresolved; `SoftwareUpdateStore.psm1` because behavior still differs from the Rust policy; `YaraXScan.psm1` because parity/Windows behavior has not been fully audited; test-imported PowerShell modules; build/compatibility scripts; Win11Debloat/other vendored upstream code; platform/runtime assets and policy data.
- Rust Windows release packaging explicitly excludes `scripts/` except allowlisted Win11Debloat/Cleaner Plus JSON and registry resource files, and excludes `runtimes/powershell/`. Deleting the three source modules therefore cannot remove any packaged runtime resource.
- `Sha256Sums.txt` contains one historical file entry for each of the three deleted modules. The Rust manifest builder skips absent files and excludes non-allowlisted scripts, but those three entries will be removed to keep the source manifest accurate.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Limit deletion to first-party code proven unused because equivalent Rust functionality is active. | The request follows an ongoing migration; deleting active legacy code before parity is established would remove functionality. |
| Retain uncertain and upstream sources even where Rust already covers common paths. | Custom source behavior, policy differences, and Windows scanner behavior remain explicit parity gaps or lack reachability evidence. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| First attempt to invoke the plan initializer failed because shell expansion occurred before the inline environment assignment. | Set the skill directory variable before invoking the initializer; no project source files were affected. |

## Resources
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/loggers/2026-11-20-rust-migration-batch-86-pi-message-copy.md`
