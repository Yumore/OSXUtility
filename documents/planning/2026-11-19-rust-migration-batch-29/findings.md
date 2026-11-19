# Findings & Decisions

## Requirements
- Continue the active goal to migrate the full project to Rust while retaining unified egui + Material UI, cross-platform platform gates, and zh-CN/zh-TW/en localization.
- Target four explicitly tracked open areas: Android CLI, pi-rust Material command parity, Windows Kudu registry MRU, and macOS quarantine-event SQLite.
- Preserve Python, PowerShell, JavaScript/TypeScript, and upstream sources until feature parity and reachability are independently established.
- Do not add or run tests unless the user requests them. Keep static checks, builds, runtime/UI verification distinct.

## Research Findings
- Batch 28 is delivered at `1a895a18`; `HEAD` and `origin/main` matched and the worktree was clean at batch start.
- The Rust migration demand identifies Android status/CLI, pi-rust built-ins/help, Windows Kudu registry MRU, and macOS quarantine SQLite as still-open areas. Exact behavior must be rechecked against current local sources before coding.
- Windows target standard libraries were unavailable during Batch 28; recheck if needed, and do not claim Windows target compilation from a macOS host check.
- Android diagnostics had the status-enum support but did not carry screen size or input-injection status through the shared device-check summary to the unified Material panel. The CLI separately re-ran the Xiaomi probe after the summary had already been obtained.
- pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT) exposes tree and fork/clone actions that map to existing guarded Rust UI actions; only `/tree`, `/fork`, and `/clone` plus autocomplete were needed in this slice.
- Kudu v3.8.0 commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` (MIT) Windows MRU paths need list-level grouping and safe pre-delete revalidation. Current Rust cleaner deletes individual values and the existing privacy trace Material panel is POSIX-bound. The safe migration needs a Windows provider/UI contract and non-admin recoverable backup.
- The same Kudu upstream macOS quarantine path counts records through `sqlite3 -readonly -nofollow`, deletes rows with secure delete, then truncates WAL checkpoint. Existing Rust POSIX APIs do not expose SQLite locking/VFS or a partial-checkpoint result; a descriptor-anchored database and sidecar contract is required.
- Current tracked source inventory using fixed groups (`.rs`; JS/TS; PowerShell including `.ps1xml`; Python; shell; cmd/batch; Swift; C#): 728, 552, 229, 3, 4, 1, 0, 0. These counts are not a feature-completion metric.
- `kudu_recovery.rs` originally defined the DPAPI `unprotect_legacy_body` unconditionally and again for `#[cfg(not(windows))]`; the DPAPI helper is now gated with `#[cfg(windows)]`. A subsequent `app-ui` check on macOS still fails because the target compiles the Windows-only provider with Windows standard-library APIs on a non-Windows host. The locked offline `app-unified` macOS host check passes; this does not validate Windows targets.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Previous batch: `documents/planning/2026-11-19-rust-migration-batch-28/`.
