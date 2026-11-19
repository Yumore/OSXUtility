# Findings & Decisions

## Requirements
- Continue the cross-platform first-party migration; Batch 36 covers only macOS quarantine-event history and does not complete the overall migration.
- Preserve the existing Material Privacy Traces workflow and its explicit candidate selection/confirmation contract.
- Do not delete the SQLite database file. Restrict mutations to `LSQuarantineEvent` rows and report checkpoint-busy/partial outcomes honestly.
- Do not add or run tests unless explicitly requested. Document compile, static, platform, and runtime validation separately.

## Research Findings
- The pinned Kudu v3.8.0 implementation uses `~/Library/Preferences/com.apple.LaunchServices.QuarantineEventsV2`, queries `COUNT(*)`, enables `secure_delete`, deletes rows in place, then runs `wal_checkpoint(TRUNCATE)`. If checkpoint output reports busy, it reports the rows cleared but old entries may remain in WAL until the other connection closes.
- Upstream currently opens the path with `sqlite3 -nofollow` after separately validating the file; its own comments acknowledge a regular-file replacement race, and it does not anchor WAL/SHM identity. The Rust port needs a stronger retained-directory-fd design.
- The POSIX provider already has descriptor-relative directory traversal and identity checks for file candidates, but does not pass an anchored database file to SQLite.
- The workspace pins `rusqlite` 0.39.0 with bundled SQLite and hooks. `app-platform-posix` currently has no `rusqlite` dependency, so adding it should be macOS-target-only unless the implementation proves it belongs in shared POSIX code.
- In the pinned `rusqlite` source, `Connection::open_with_flags_and_vfs` accepts a registered SQLite VFS name, but rusqlite does not provide a high-level Rust VFS trait. A constrained VFS would need carefully scoped `sqlite3_vfs` callbacks through `rusqlite::ffi`, or a separately audited wrapper; no safe-by-default custom VFS has yet been found in the workspace.
- `rusqlite` 0.39.0 exposes the `SQLITE_OPEN_NOFOLLOW` flag and `Connection::progress_handler` behind the already enabled `hooks` feature. The existing default unix VFS can be selected by name through FFI; any wrapper must preserve its locking/read/write methods while constraining path callbacks and setting no-follow on every database/sidecar open.
- The existing `CachedTrace` retains an `Arc<File>` parent directory descriptor, an `OsString` basename, and a full file identity. A quarantine candidate can reuse that anchored parent and identity; macOS scan currently returns early when SharedFileList folders are unavailable, so quarantine scanning must be inserted before those optional paths can return.
- POSIX directories are opened component-by-component using `openat(O_DIRECTORY|O_NOFOLLOW)`. Candidate files are opened `O_NOFOLLOW`, must be regular files with one link, and their device/inode/size/timestamps are rechecked before destructive operations.
- SQLite's default unix VFS already provides the platform's locking, WAL shared-memory, fsync, and file-control behavior. A wrapper may delegate its `sqlite3_io_methods` by setting `szOsFile` to the parent VFS size and forwarding `xOpen` to the parent with an anchored `/dev/fd/<retained-dirfd>/<fixed-basename>` path, provided it also constrains all VFS path callbacks and enforces no-follow for database and sidecar opens. This requires ABI-focused review; it is not yet accepted as safe.
- The generated `libsqlite3-sys` bindings expose `sqlite3_vfs`, `sqlite3_vfs_find/register/unregister`, and all VFS callbacks. SQLite's VFS struct is a low-level unsafe ABI; a Rust wrapper must keep its backing VFS state/name alive until after the connection closes and must avoid delegating callbacks that interpret the wrapper's `pAppData` as the parent VFS state.
- SQLite's default Unix VFS may use internal OS calls for WAL `-shm` that bypass the VFS `xOpen` callback. Unless those paths are also proven constrained, the implementation must either safely support them through a stronger custom VFS or explicitly fail closed on WAL mode rather than claiming full sidecar protection.
- The pinned bundled SQLite unix VFS sets `O_NOFOLLOW` on ordinary opens (and `O_EXCL|O_NOFOLLOW` on exclusive creation), and stores the exact pathname in its file handle. This protects final symlinks but does not prevent a regular-file swap between a Rust identity check and SQLite's path open.
- The bundled unix VFS's WAL `xShmMap` constructs `<db-path>-shm` and opens it with `O_NOFOLLOW`; its mappings/byte-range locks are tied to the shm inode. This confirms that a same-filesystem hard-link workspace can keep the original database, WAL, and SHM inodes shared while SQLite uses a private directory path, but journal deletion and sidecar cleanup still need an exact lifecycle proof before implementation.
- The shared candidate supports optional `entry_count`; the Material UI currently displays a row count without exposing paths. Existing clean results count successful candidates and skipped candidates, not a typed partial-success state.

## Feasibility Decision
- Do not implement this migration with the current POSIX provider and SQLite VFS APIs. SQLite must coordinate the exact database, WAL/SHM, and rollback-journal inodes with other processes, and a failed/interrupted write must retain SQLite's rollback/recovery path.
- A same-directory hard-link workspace does not solve rollback-journal durability: SQLite creates/deletes journal files relative to its workspace pathname, and cleanup/crash handling cannot safely mirror those lifecycle operations to the original directory without a reviewed VFS. WAL mode also requires shared-memory locking on the same sidecar inode; creating it only under the workspace can make concurrent connections coordinate on different files.
- Opening the scanned path with the default VFS after `openat` identity checks still permits replacement between verification and SQLite's path open. Checking the main database afterward does not prove which inode SQLite modified.
- A custom VFS that wraps the platform Unix VFS would require an ABI-reviewed xOpen/xDelete/xAccess/xFullPathname implementation and proof that the Unix VFS's internal `xShmMap` path/locking behavior remains anchored. The available rusqlite API exposes raw FFI but no high-level VFS trait, so a narrow wrapper has not been established as safe here.
- Result: defer macOS quarantine event cleanup. Keep it unavailable and retain the explicit limitation text until an implementation can preserve descriptor identity, sidecar locking, cancellation, rollback recovery, and partial checkpoint reporting end to end. This is a feasibility audit outcome, not completed feature parity.

## Next Audited Migration Slice
- Continue with the pinned pi-rust Material transcript gap: make Markdown links usable from the existing Rust Material renderer. Source and current demand records confirm the link target is presently shown as text only; use explicit click interaction and allow only validated HTTP(S) destinations.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Prefer a native Rust SQLite connection over `sqlite3` subprocess calls. | It avoids path-based subprocess mutation and gives explicit control over database open, transactions, cancellation, and checkpoint return values. |
| Do not implement a custom VFS until the exact `rusqlite`/SQLite APIs and sidecar behavior are verified. | A partial VFS that misses `-wal`, `-shm`, journal, or temp paths could follow a replaced file or escape the retained directory. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
- Planning initializer slug was truncated to 40 characters; an initial shell variable expansion left the script path empty. | Re-ran with the skill's absolute script path and used the actual created task directory; removed the temporary `.planning` symlink. |

## Resources
- `scripts/kudu/upstream/src/main/services/privacy-traces-macos.ts` (pinned Kudu v3.8.0, MIT; current cleanup and limitations).
- `runtimes/app-platform-posix/src/features/cleanup/kudu_privacy_traces.rs` (existing Rust provider and POSIX file identity model).
- Root `Cargo.toml` (pinned bundled `rusqlite` 0.39.0 dependency).
