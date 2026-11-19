# macOS Quarantine SQLite Audit

## Result

No source change is safe in the current architecture. The Rust POSIX privacy provider does not yet have the SQLite file-descriptor/VFS contract needed to clear `LSQuarantineEvent` without a pathname replacement race or unverified sidecar writes.

## Evidence

- Pinned Kudu upstream `scripts/kudu/upstream/src/main/services/privacy-traces-macos.ts` counts rows by invoking `/usr/bin/sqlite3 -readonly -nofollow` on the database path (lines 135–159). For cleanup it verifies the scanned path identity, then invokes `sqlite3 -bail -nofollow` with `PRAGMA secure_delete=ON; DELETE FROM LSQuarantineEvent; PRAGMA wal_checkpoint(TRUNCATE);` (lines 96–112). It checks identity again only after SQLite has closed and reports a busy checkpoint as partial (lines 114–130).
- `-nofollow` rejects a symlink, but SQLite still resolves the path after the prior identity check. A regular database file can be replaced between verification and open. The flow does not snapshot identities for `-wal`, `-shm`, or journal files, and the post-check cannot undo a write to a replacement database.
- Rust `PosixPrivacyTraceKind` has no quarantine database candidate, `TraceAction` only supports `Truncate` and `Delete`, and `scan_macos_traces` currently enumerates shell history and Finder recent-list files only (`runtimes/app-platform-posix/src/features/cleanup/kudu_privacy_traces.rs:16-23, 89-93, 292-347`).
- Rust's current clean result reports counts, cancellation, and removed opaque IDs, not affected row counts or the distinct state “rows deleted but WAL checkpoint remained busy” (`kudu_privacy_traces.rs:38-44`). The existing cleaner opens ordinary files with `openat` relative to a retained directory fd and validates file identity before truncate/unlink; it does not pass an anchored database handle into SQLite (`kudu_privacy_traces.rs:647-683`).
- The POSIX platform crate has no `rusqlite` dependency. The workspace pin enables `bundled` and `hooks` at `Cargo.toml:69`, while the consumer is `app-platform-windows` (`runtimes/app-platform-windows/Cargo.toml:7-17`). The locked `rsqlite-vfs` package is pulled through `sqlite-wasm-rs`, not used by the POSIX provider (`Cargo.lock:6767-6775, 7399-7408`). No native descriptor-anchored VFS implementation or integration exists.

## Required Contract Before Implementation

- A native SQLite VFS must resolve the main database and sidecars beneath the retained parent directory fd using no-follow relative opens, and prevent creating or replacing the main database.
- Scan-time identity must cover the database and any existing sidecars; the same identities must be revalidated before mutation. Path-only reopen or a symlink-only check is insufficient.
- The operation must be bounded and cancellable around SQLite locking/transactions, enable secure deletion, and report affected rows and checkpoint status separately so a busy checkpoint is an explicit partial result.
- The UI/provider result must retain the existing explicit user confirmation and avoid placing the database path in receipts or activity logs.

No tests, builds, UI runs, or database operations were performed. Legacy upstream code remains in place.
