# Findings & Decisions

## Requirements
- Continue the active whole-project migration to Rust while retaining the unified egui + Material UI and three-language support.
- Do not add or run tests without explicit user request. Never mutate real registry, quarantine, or session data during parity research.
- A blocked high-risk API contract must be reported precisely; do not bypass it with path-only or unauthenticated shortcuts.

## Research Findings
- Batch 17 is pushed: `HEAD == origin/main == 7b9997b5407b7daf80b5bb75c6bf212976a4ce0f`; worktree was clean before this plan.
- Batch 16 left four high-risk gaps documented in the cross-platform and cleaner/Pi records: Windows registry MRUs, macOS `LSQuarantineEvent` SQLite, Pi durable SQLite versus JSONL history, and Pi loader diagnostics.
- Pinned Kudu upstream is v3.8.0 MIT commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`.
- Pinned pi-rust is MIT commit `668d7d7b570954715f7781bf22e005ad83d51b2e`.
- Initial Pi loader inspection confirms public `rpi-cli::session::prepare_extensions` calls `load_session_mixed_guarded` with `NullDiagnostics`; `PreparedExtensions` has private lifecycle fields. The lower-level loader accepts a diagnostics sink but bypassing the higher-level preparation would need to preserve resource preflight, extension approval, durable policy, and resource leases.
- Windows MRU is not representable through the generic registry cleaner: the scan snapshot omits raw `REG_SZ`/`REG_EXPAND_SZ`/`REG_BINARY` values, writes lack exact scan-time value revalidation, and per-entry fixes cannot guarantee grouped MRU ordering values are deleted last. POSIX privacy UI is file-only. Safe work needs a dedicated typed snapshot/backup/grouped plan and Windows UI contract.
- macOS quarantine cannot use the current POSIX file provider. The upstream calls `sqlite3 -nofollow` but still opens by path; the repository's cached `rsqlite-vfs` is an in-memory wasm VFS with unimplemented shared-memory operations and no-op file locks. Safe access needs a native descriptor-anchored SQLite VFS for DB/WAL/SHM/journal, locking/cancellation, and a partial checkpoint outcome.
- Pi durable SQLite is a journal capability separate from `SessionStorage`; it has no canonical session identity/lineage or JSONL replay/migration contract. `set_storage` clears durable-writer binding. Enabling it independently would create a parallel history.
- The custom diagnostics sink is accepted by lower-level `load_session_mixed_guarded`, but the app's pinned public `prepare_extensions` hardcodes `NullDiagnostics`. The returned `PreparedExtensions` only exposes `extension_session`; private lifecycle state prevents a safe app-side reconstruction without a new upstream wrapper or maintained fork.
- Existing POSIX custom `HISTFILE` support intentionally rejects in-home symlink parents; upstream accepts them after real-path containment checks. Safe parity needs fd-anchored symlink resolution and containment, because a plain realpath/prefix check weakens current race resistance. Shell/REPL, XBEL/KDE, and Finder recent-list coverage otherwise matches upstream.
- The Android CLI pivot found a local-only help gap: upstream dispatches `adapt` to `adapt.py`, which exits successfully for no arguments or `-h/--help`; Rust previously returned error 2. Rust now prints bounded help limited to implemented offline draft commands and keeps unknown subcommands failing. Commit: `044579ce`.
- The prior right-pane loading request had a reachable startup gap in `show_system_overview`: app inventory refresh starts while Overview is visible, but the page showed an empty zero count. The Rust UI now renders an inline spinner with existing `apps_scanning` localization while the first scan is pending and no prior inventory exists; refreshes retain an existing count.
- Windows Kudu scanner phases 2–7 were compared with the pinned source; supported detections align, Windows native AV is skipped by both, and Rust adds stricter partial/fail-closed handling. No source-proven safe behavior change was found.
- Cleaner Plus Large Files skip explanation was compared against `app-core::should_skip_large_file`, the Windows NTFS scanner, and Python `BIGFILE_SKIP_EXT`, `BIGFILE_OPTIONAL_SKIP_NAMES`, and `BIGFILE_OPTIONAL_SKIP_EXT`. Rust always skips `.sys`; when the checkbox is enabled it additionally skips the listed page/hibernation/swap/memory dump names and VM disk extensions. The new zh-CN/zh-TW/en tooltip states this behavior without broadening it.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Root owns the Pi loader diagnostics integration review; child lanes own Windows MRU, macOS quarantine, and Pi durable history. | Keeps the four areas source-disjoint. |
| Implement only where current contracts support required identity, confirmation, cancellation, and recovery guarantees. | Avoids marking unsafe approximations as migrated features. |
| Keep legacy source until the feature parity and reachability review passes. | Full-project source cleanup remains gated. |
| If a high-risk lane has no complete safe seam, pivot to an adjacent source-proven feature with a narrower read-only/local boundary. | Keeps migration work moving without weakening blocker protections. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `documents/planning/2026-11-19-rust-migration-batch-16/`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/loggers/2026-11-19-rust-cleaner-privacy-traces.md`
- `documents/loggers/2026-11-15-pi-rust-integration.md`
