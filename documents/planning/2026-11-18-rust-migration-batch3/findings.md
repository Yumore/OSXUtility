# Findings & Decisions

## Requirements

- Continue migrating all first-party behavior to Rust; preserve cross-platform runtime/build detection, egui + Material UI, system/light/dark themes, left-aligned navigation, and Simplified Chinese/Traditional Chinese/English localization.
- Work in four disjoint lanes: Linux standalone YARA-X resource packaging, POSIX Kudu stage parity, Cleaner Plus Python behavior parity, and first-party PowerShell module parity/reachability.
- Keep external upstream and vendored sources within their recorded provenance/license boundaries.
- Do not add or run tests unless the user asks.
- Do not delete legacy code until behavior parity and product/build/release reachability are reviewed.

## Research Findings

- Starting state is clean `main` at `3dce0b67`, matching `origin/main`; batch 2 includes Windows Store preflight and POSIX YARA archive cache changes.
- Current tracked and non-ignored worktree counts on 2026-11-19: Swift 0, C# 0, Python 3, PowerShell-family 220, JS/TS 552, Rust 716, shell 6, cmd/batch 1. The three Python files remain under `scripts/cCleanerPlus`; the external `runtimes/android-cleanad` gitlink is excluded.
- Linux standalone YARA-X packaging already validates and copies the active bundle. Review confirmed the Linux packager checks active version, manifest source/commit/engine metadata, MIT license text, compiled rules SHA-256, deserialization, and rule count; the macOS packager has corresponding validation. No packaging code change was needed.
- The POSIX Kudu stage comparison confirmed the macOS LaunchAgent/LaunchDaemon plist heuristic was missing from Rust. Existing code-signature and persistence scans do not implement its temp/hidden-path, downloader, obfuscated-script, aggressive persistence, and orphaned-program issue checks.
- The Kudu UI shares its file-threat panel. A newly added partial-warning key and plist detection/detail keys cover Simplified Chinese, Traditional Chinese, and English. Findings use the safe file bytes' SHA-256 and existing POSIX action authorization.
- Cleaner Plus rule-store row double-click previously only selected an item in Rust; upstream double-click resolves/downloads and imports. The Rust double-click now invokes the existing provider import path.
- `scripts/modules/ReportWriter.psm1` is not used by active product/release paths; the only matching reference was duplicate archived code. Active audit report writing is Rust; recursive path redaction now covers JSON and Markdown report strings, including the top-level summary.
- `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false because other POSIX Kudu stages still require source-to-Rust coverage review. Python and PowerShell files remain in place because project-wide parity and cleanup gates are still open.
- `runtimes/android-cleanad` is an external Git checkout and is not part of the first-party migration denominator.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Use the existing macOS resource validation and Rust Linux packager contracts rather than inventing a second YARA manifest | Keep installed resources bound to the same engine/version/license/hash checks. |
| Compare actual upstream POSIX stage wiring before editing | The full-coverage marker is an explicit gate and must follow evidence. |
| Keep macOS plist parsing bounded and pipe safe bytes to plutil via stdin | Supports XML and binary plist parsing without reopening the discovered path after hashing; per-file, aggregate, output, command-time, and scan-time limits bound the work. |
| Keep legacy sources until the project-wide parity and reachability gate passes | This batch closes one behavior gap but does not complete Cleaner Plus, Kudu, or PowerShell migration. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Cargo rejected the Gradle-only `--no-parallel` option | Reran the offline check with Cargo's `--jobs 6` option. |
| Initial plist scanner compile called `Path::extension()` after shadowing the path with a string | Called `extension()` before formatting the path; subsequent macOS app check passed. |
| Windows provider compile could not be validated on this Mac | No Windows target standard library is installed; the host attempt fails in Windows-only sources and an unrelated existing duplicate function. |

## Resources

- `documents/planning/2026-11-13-rust-migration/task_plan.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/loggers/2026-11-15-legacy-source-cleanup.md`
- `runtimes/app-linux-packager/`
- `runtimes/app-unified/src/features/security/posix_yara_scanner/`
- `runtimes/app-unified/src/features/cleanup/`
- `scripts/modules/`

## Four Work Lanes

1. Linux YARA resource packaging: audit `app-linux-packager` and POSIX standalone updater resources; add validated bundle support if missing.
2. POSIX Kudu: compare upstream platform scan-stage contracts with the current Rust scanner and port one concrete bounded gap.
3. Cleaner Plus Python: compare one remaining user workflow with Rust UI/providers and port a concrete gap without editing upstream Python.
4. PowerShell: audit one live first-party module against Rust callers and product/release paths; port a concrete behavior or establish that it is legacy-only.


## Coordinator Assignments

- `/root/linux_yara_packaging_batch3`: Rust Linux packager/YARA resource support.
- `/root/cleaner_python_gap_batch3`: one disjoint Cleaner Plus workflow parity gap; no edits to upstream Python.
- `/root/powershell_module_gap_batch3`: audit `scripts/modules/ReportWriter.psm1` against Rust and product references; no checksum/docs edits.
- Coordinator: compare upstream Kudu POSIX scan-stage coverage and implement one confirmed missing stage.

Workers must not edit planning/demand/logger records or commit. No tests are authorized.
