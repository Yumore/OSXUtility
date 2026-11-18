# Findings & Decisions

## Requirements
- Continue the active project-wide Rust migration with the established egui + Material UI, runtime/build-time platform differences, and Simplified Chinese, Traditional Chinese, and English.
- Preserve legacy source files until full behavior parity and reachability have been reviewed.
- Do not run tests unless explicitly requested. Root owns shared UI translations, integration, project documents, independent review, checks, commits, and push.

## Confirmed Starting State
- The repository is on `main`; local `HEAD` and `origin/main` both resolve to `2c5fea6f` at batch start, with no reported staged or unstaged changes.
- Tracked source counts from the migration demand: Swift 0, C# 0, Python 3, PowerShell-family 220, Rust 723. Other languages and vendored/upstream sources remain outside this count.
- POSIX Kudu Privacy Traces currently handles common shell/REPL history, Linux GTK/KDE recent lists, and macOS SharedFileList recent items. Its UI uses opaque candidates, defaults to no selection, and requires explicit confirmation.
- Upstream Kudu 3.8.0 (`f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT) also supports home-contained custom `HISTFILE` and macOS quarantine-event rows with a SQLite `secure_delete`/WAL checkpoint flow. Both remain documented gaps and require careful safety review.
- Upstream Windows Kudu Privacy Traces source supports direct `.lnk` children of Recent and Office Recent. Rust already routes both through `kudu-system-win32.json`, the Kudu system-cleaner provider, and App Space review. The later migration-demand statement saying Windows Privacy Traces remains pending is stale; only other Windows upstream scopes such as registry MRU and Jump Lists remain outside this slice.
- Pi TUI demand lists yank-pop and character jumps as pending, while the editor already contains a kill ring and a `yank_pop` path. The lane must compare actual key binding/semantics before editing.
- Cleaner Plus page-operation logging has been closed. Python workflow parity and remaining non-operation diagnostics are not complete; avoid another Activity-only implementation without an evidenced behavior gap.
- Pi editor parity was confirmed from source: bounded kill-ring yank-pop is wired to `Ctrl+Y`/`Alt+Y`, and Unicode scalar character jumps are wired to `Ctrl+]`/`Ctrl+Alt+]`; the pinned upstream implements the same semantics. The Pi demand's two listed gaps are stale.
- Cleaner Plus More Clean mode accepts multiple selected drives and hashes duplicates across roots. Rust Cleanup currently scans one path, so it can miss duplicate copies split across volumes. Full parity requires cross-root grouping and retaining each path's safety checks before deletion; the Cleaner lane is extending the Rust flow rather than adding a superficial multi-picker.
- Windows Privacy Traces lane found no feature gap: direct Recent and Office Recent `.lnk` targets are already user-reachable through App Space and protected by per-item review, explicit confirmation, cached identities, and recycle-bin removal. Only documentation reconciliation is required.

## Scope Boundaries
- POSIX lane edits only `runtimes/app-platform-posix/src/features/cleanup/kudu_privacy_traces.rs`.
- Windows lane owns the Windows provider/core implementation and module declarations needed to expose it; root owns shared UI routing and language tables.
- Cleaner Plus lane edits only the Rust feature files for one evidenced workflow and does not modify upstream Python.
- Pi lane edits only the Agent prompt editor feature file and does not change shared language/UI integration.
- Root owns batch documentation, integrations across shared files, final independent review, verification, commits, and push.
