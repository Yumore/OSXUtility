# Findings & Decisions

## Requirements

- Implement the fixed-upstream Kudu v3.8.0 macOS quarantine clear action in Rust Material only if identity anchoring, SQLite locking/recovery, symlink/path replacement safety, and partial result semantics can be made reliable.
- Reuse existing explicit confirmation. Do not run tests, commit, or push. Run rustfmt, `git diff --check`, and a focused macOS Cargo check.
- Do not modify Android, Pi, or Batch 85 files.

## Research Findings

- The fixed source manifest is `scripts/kudu/SourceManifest.json`: AdventDevInc/kudu v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT.
- Upstream `privacy-traces-macos.ts` exposes `findMacQuarantineTraces`, `clearQuarantineEvents`, and `walCheckpointBusy`. It runs `PRAGMA secure_delete = ON; DELETE FROM LSQuarantineEvent; PRAGMA wal_checkpoint(TRUNCATE);`, keeps the database file, and treats a busy checkpoint as partial/skipped. Upstream tests cover DB replacement before/during clear and WAL-busy.
- Rust currently reads a count-only summary from the pinned DB using read-only/immutable mode and rejects present `-wal`, `-shm`, and `-journal` files. `KuduPrivacyTraceSummary` is separate from selectable candidates. The POSIX `clean_selected` path accepts only in-memory cached generic file traces and maps actions to truncate/unlink; it cannot clear SQLite rows.
- `rusqlite` is a macOS-only dependency of app-platform-posix, pinned workspace-wide at `=0.39.0` with `bundled` and `hooks`; Linux and Windows do not enable this dependency in app-platform-posix.
- In the pinned rusqlite 0.39 API, `Connection::open_with_flags_and_vfs` accepts a path plus an already-registered VFS name; rusqlite itself does not provide a safe custom VFS abstraction. The transitive `libsqlite3-sys` exposes raw `sqlite3_vfs`/`sqlite3_io_methods` FFI, but a custom implementation must supply file open, locks, WAL shared memory, and sidecar behavior.
- SQLite `SQLITE_FCNTL_HAS_MOVED` reports if the already-opened DB file was later renamed/moved/deleted; it does not compare the opened file to the scan-time inode if replacement happened before SQLite opened it. `SQLITE_FCNTL_FILE_POINTER` exposes an opaque `sqlite3_file*`, not a stable POSIX fd identity API.
- Therefore `openat` plus before/after identity checks around a pathname SQLite open does not rule out a regular-file swap before `xOpen`. `/dev/fd/<dirfd>/basename` anchors parent resolution but not the basename inode. Opening `/dev/fd/<dbfd>` anchors the main inode but does not provide a safe, same-directory WAL/SHM/journal and locking/recovery path. No existing project VFS or equivalent capability was found.
- Safety decision: do not implement SQL writes or expose quarantine clearing through the existing generic file action. A complete custom VFS/sidecar/recovery design is a prerequisite; current evidence does not prove it safe within this slice.
- Root worktree has unrelated Android/Pi/legacy audit changes (Batch 93–95). Do not alter them. Batch 85 files are also out of scope.

| Question | Finding |
|----------|---------|
| How does Material reach the action? | `cleanup_ui.rs` routes `CleanupTab::KuduPrivacyTraces` to `KuduPrivacyTracesPanel`; the panel calls `provider.clean_selected` only after explicit confirmation. |
| Why is quarantine not cleanable now? | Provider returns `KuduPrivacyTraceSummary` in `read_only_summaries`; only candidates are rendered as checkboxes and cached for clean. `clean_selected` only handles cached `TraceAction::{Truncate,Delete}`. |
| What must a safe migration preserve? | Fixed database location below retained `Library/Preferences`; scan-time and operation-time identity checks; `secure_delete`; table-scoped delete; checkpoint result including busy; no false success after DB replacement or partial checkpoint. SQLite sidecars and locking must be considered together. |

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Do not reuse generic `remove_verified_trace` for the database | It unlinks/truncates filesystem entries; SQLite requires transactional SQL and coordinated sidecar locking/checkpoint behavior. |
| Add a candidate/action to the existing provider/session only if an identity-anchored SQLite write mechanism is proven | The current UI's explicit confirmation can be reused without bypassing scan-session identity. |
| Fail closed and stop code changes if SQLite cannot bind main DB plus sidecars to verified identities | Path-based SQLite open after a check leaves a replacement race; WAL/SHM state can affect whether deletion actually clears persisted rows. |
| Stop this Batch 96 implementation at the safety gate | Existing rusqlite APIs do not provide the required inode-bound open; raw custom VFS callbacks require a separate complete design/review for locking, WAL shared memory, and recovery. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Planning initializer places named plans under `.planning/` by default, conflicting with repository documentation policy | Initialized using the skill, then moved its generated plan directory to `documents/planning/`; no planning files remain under `.planning/`. |
| Existing SQLite open APIs cannot prove scan-time inode identity after a race before open | Stop before changing product code; record the prerequisite VFS/sidecar/recovery work instead of falling back to path-based SQL writes. |

## Resources

- `scripts/kudu/SourceManifest.json`
- `scripts/kudu/upstream/src/main/services/privacy-traces-macos.ts`
- `scripts/kudu/upstream/src/main/services/privacy-traces-macos.test.ts`
- `runtimes/app-platform-posix/src/features/cleanup/kudu_privacy_traces.rs`
- `runtimes/app-unified/src/features/cleanup/kudu_privacy_traces_panel.rs`
- `runtimes/app-core/src/features/cleanup/kudu_privacy_trace_{provider,scan,candidate,summary,clean_result}.rs`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
