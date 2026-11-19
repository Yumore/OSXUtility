# Findings & Decisions

## Requirements
- Continue the user-authorized project-wide Rust migration; do not report a percentage from raw file counts.
- Preserve existing Cleaner Plus user-visible behavior, operation safety, and Simplified Chinese / Traditional Chinese / English localization.
- Keep upstream Python source and its license until Rust parity and runtime reachability have been reviewed.
- Do not run tests unless requested; distinguish compilation from tests and runtime/UI validation.

## Research Findings
- Batch 68 is pushed at `c553b5c4`; local `main` and `origin/main` match and the worktree is clean.
- Current tracked counts after Batch 68: Rust 755, JS/TS 552, PowerShell 219, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. These counts include upstream/support code and are not a migration percentage.
- Batch 67 identified remaining Cleaner Plus background-error call sites in `scripts/cCleanerPlus/upstream/main.py` as a candidate; validate against the current tree before implementation.
- The upstream Python app centralizes global diagnostics in `format_exception_text`, `log_background_error`, and `log_sampled_background_error` near lines 200-215; many call sites route errors into that handler.
- Rust Activity/session diagnostics live under `runtimes/app-unified/src/features/automation/activity_task_handle.rs` and `activity_task_center.rs`, not an `activity/` directory. The first path probe used nonexistent `features/activity/` paths and produced only path-not-found errors; no files changed.
- `runtimes/cCleanerPlus/src` is not present. Current C Cleaner Plus Rust feature code is spread between `runtimes/app-core/src/features/cleanup/` and `runtimes/app-unified/src/features/cleanup/`; the portable packaged upstream binary is also present and must not be mistaken for editable source.
- The suspected background-error parity gap is not confirmed: Rust `ActivityTaskHandle` already has bounded, sampled session diagnostics, `ActivityTaskCenter` writes them into the session log, and the Activity diagnostics UI includes redacted session-log export. `record_sampled_session_error` has numerous existing call sites across Cleaner Plus panels and `main.rs`.
- Therefore the Batch 67 note identifies a useful completed audit task, not yet a concrete feature to implement. Avoid adding a duplicate session logger; inspect specific remaining Cleaner Plus behavior and revalidate candidates against current main.
- A second older Batch 17 candidate, Cleaner Plus path-cell copy/open/reveal actions, is also already implemented in the current Rule Manager UI through `show_rule_path_context_menu`; do not repeat it.
- The November 8 demand's statement that POSIX malware actions were missing is stale: current `PosixMalwareActionProvider` implements the shared `MalwareActionProvider`, is wired into the POSIX Kudu panel, and the Rust UI has quarantine/restore/allowlist workflows. Broader scan-phase coverage remains a distinct candidate and requires source-by-source review.
- Current Kudu scan coverage is explicit in `malware-scan-coverage.ts`, which calls `platform.paths.malwareScanDirs()` and `platform.malware.scannableExtensions()`. The `malware-paths.ts` files are action-path allowlists, not scan-root definitions; do not compare them as if they were scanner coverage. Rust exposes its own bounded roots and extension set in the UI, but a root difference is not yet confirmed.
- The Kudu source snapshot identifies itself as v3.8.0, MIT. The Rust repository's `git -C scripts/kudu/upstream rev-parse HEAD` resolves to the parent repository commit, not an upstream source commit; provenance should use the previously recorded pinned Kudu commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` and verify the matching vendored files before a migration.
- Darwin and Linux Kudu malware scan roots, depth/file caps, and scannable extension sets are already represented in the Rust POSIX scanner. The 2026-11-08 inventory description that POSIX scans only three common folders is outdated for YARA-X/script/macOS code-sign discovery; Rust deliberately limits recursive ClamAV to those common folders. Inspect whether that narrower ClamAV scope is an intentional safety/performance boundary or a specific parity gap before changing it.
- Upstream Linux's native AV step processes the discovered `exeFiles` list, while Rust has both recursive ClamAV over the common roots and a discovered-file pass outside those roots. The current `script_paths` variable is populated from YARA discovery, so its actual contents and filtering must be traced before concluding that either design omits files.
- The trace is complete for target selection: Rust YARA discovery returns all files matching the platform extension set (plus double-extension heuristic inputs), and Linux's out-of-root ClamAV pass filters those paths back to the same scannable extension set. Files under the three common roots are covered by bounded recursive ClamAV. No POSIX root/extension/native-AV scope gap is confirmed for the pinned v3.8.0 rules.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| No source gap is considered confirmed until it is traced from the current Python call site through the existing Rust module and user-facing page. | Prevents duplicate telemetry and work on stale audit findings. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Planning initializer's default slug mode emitted files below `documents/planning/.planning/`, contrary to the project path rule. | Relocated the selected plan to the required `documents/planning/` task directory and removed the generated pointer. |

## Resources
- `documents/planning/2026-11-19-rust-migration-batch-67-gap-revalidation/findings.md`
- `scripts/cCleanerPlus/upstream/main.py`
- `runtimes/cCleanerPlus/`
- `runtimes/app-unified/src/features/automation/activity_task_handle.rs`
- `runtimes/app-unified/src/features/automation/activity_task_center.rs`

## Batch 69 Selection
- `OSXUtility/Resources/machunt.sh` always writes a text report and can optionally write JSON and standalone HTML. In the native Rust app, `machunt_audit::Report` was rendered in the Material Security panel but had no user-directed file export action.
- Selected this user-visible parity slice: export the current Rust report as text, JSON, or standalone HTML via a native save dialog. Do not write exports automatically, copy them to Desktop, or include report bodies in operation history.
- Keep each encoded export at or below 2 MiB. HTML output must escape all dynamic report strings. UI must disclose that paths, network notes, and finding details are included, with simplified/traditional Chinese and English labels.
- Preserve the optional deep unified-log requested/incomplete state in all exported formats, including when the query produces no findings.
- The previous Windows MRU audit candidate is already implemented in `runtimes/app-platform-windows/src/features/cleanup/kudu_privacy_traces.rs`: eight fixed groups are snapshotted and revalidated, entries are deleted before order values, each group reports independently, and a shared recoverable registry backup is mandatory before mutation. Do not implement it again.
- The old Cleaner Plus diagnostics candidate is also covered by Rust Activity/session diagnostics and should not be duplicated.
