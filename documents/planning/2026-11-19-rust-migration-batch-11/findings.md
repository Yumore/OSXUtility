# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration with the existing egui + Material UI, three supported languages, and platform detection.
- User requested four parallel subtask lanes; preserve legacy sources until feature parity and reachability audits are complete.
- Keep agent source edits disjoint. Root owns shared `documents/` files, integration, validation, commits, and push.
- Do not run tests unless explicitly requested; a locked offline Cargo check is allowed.

## Research Findings
- Latest committed batch 10 is on `origin/main` at code commit `b619f0c8`; documentation delivery is at `1a7a3d5d`. Batch 10 leaves the overall migration and Kudu full-coverage gate open.
- Candidate open gaps include pi-rust Material rendering of status values consumed by TUI-only widgets (`UiComponent`), Cleaner Plus per-page log/export parity, POSIX Kudu Privacy Traces reachability, and the Defender maintenance PowerShell wrapper's active CLI parity. Each candidate must be revalidated against current Rust routes and upstream source before editing.
- Do not treat stale planning statements as proof: current Rust includes a Cleaner Plus Rule Store UI; the previously noted `scripts/compute/InstallHTCondor.ps1` does not exist in the current tracked tree, although its Rust installer does. A lane must locate a concrete missing behavior before coding.
- POSIX Kudu audit found real Linux/macOS Privacy Traces upstream behavior, but no safe POSIX-only slice can be connected to users: current POSIX system cleanup rejects deletion and unified App Space directly owns a Windows-only provider. This requires a dedicated provider/UI integration design, not a scanner-only patch.
- Cleaner Plus audit confirmed Python exports four page-log sections (`clean_log`, `big_log`, `uninst_log`, `more_log`) alongside the session log. Unified Activity export includes diagnostics, task logs, and operation history but not those four page-specific log buffers; a complete migration spans several panels and export, so a single-panel patch would be inconsistent.
- Defender CLI audit found `scripts/InvokeDefenderMaintenance.ps1` is a thin compatibility launcher. Its exposed modes are parsed/dispatched by Rust `app-cli`; native handlers cover scans, management, migration, cleanup, Win11 compatibility, and release-asset preparation. The wrapper still expects root `antidefender-cli.exe`, built/deployed through `BuildDefenderExe.ps1` and `BuildRust.ps1`; the separate PowerShell test file targets legacy modules, so it is not evidence that the wrapper can be removed.
- Pi status implementation maps the pinned `rpi.pet` v1 payload to a bounded Material card with mood/voice labels in three languages, animated faces and mood meter. Unknown fields, versions, types, or oversized values keep the generic status-text fallback. The upstream `layout=work` transcript-plus-pet layout remains a gap; this slice intentionally does not claim that layout is migrated.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Four lanes own Pi-rust, Cleaner Plus, POSIX Kudu, and Defender maintenance CLI parity respectively | Keeps edits in separate feature trees while addressing remaining product/UI and cross-platform gaps. |
| Agents do not modify shared demand/logger/planning records | One owner maintains complete, non-conflicting batch records. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Prior migration notes contain stale descriptions of absent UIs and pending commits | Recheck current files and Git state before selecting implementation scope. |

## Resources
- `documents/planning/2026-11-13-rust-migration/findings.md`
- `documents/demands/2026-11-15-pi-rust-full-integration.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `scripts/cCleanerPlus/upstream/main.py`
- `scripts/kudu/upstream/src/main/services/privacy-traces-windows.ts`
- `scripts/InvokeDefenderMaintenance.ps1`
- `scripts/DefenderMaintenance.Tests.ps1`
- `runtimes/app-cli/src/features/`
