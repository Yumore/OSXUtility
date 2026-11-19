# Findings & Decisions

## Requirements

- POSIX `KuduSystemCleanerProvider::recycle_selected` must handle macOS/Linux selected candidates instead of returning unsupported.
- Require `validate_system_clean_request`, including the exact `RECYCLE-SELECTED-KUDU-SYSTEM-FILES` confirmation phrase and current scan ID.
- Revalidate each selected ID against the active scan, current file identity, exclusions, and recency immediately before moving.
- Move candidates to the operating-system Trash; do not permanently delete on failure.
- Return recycled IDs, failed IDs/reasons, and recovered byte counts so existing App Space history/receipts work.

## Research Findings

- Pinned Kudu v3.8.0 (`f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT) `system-cleaner.ipc.ts` allows selected local system targets through `cleanItems`; `cleanItems` uses `safeDelete` and is destructive. The unified Rust app intentionally uses a stronger recoverable Trash operation contract.
- `PosixKuduSystemCleaner::scan` currently creates `KuduSystemCleanItem` records but stores no scan session or identity; `recycle_selected` always returns “scan only”.
- The POSIX scanner emits regular files only: recursive directories are traversed, and configured single-file targets must be regular non-symlink files.
- `trash` 5.3.0 is already a workspace dependency used by the unified app. `tempfile` is also available workspace-wide.
- Current Kudu settings are accessible through the provider's `KuduSettingsProvider`; defaults include `exclusions: []` and `cleaner.skipRecentMinutes: 60`.
- Existing scan code captures size/mtime; selected execution must also preserve device/inode and change-time identity from the exact scan metadata.
- The shared App Space UI exposes optional browser termination; this POSIX provider rejects that option explicitly rather than silently ignoring it. The caller can retry after unchecking it.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Retain opaque candidate IDs and scan-time metadata privately in a provider session. | The UI already receives paths, but mutation authorization must be tied to a live scan. |
| Keep a same-parent hard-link recovery copy and call Trash on the original path. | Preserves the OS restore location while retaining a recoverable copy for failed or ambiguous Trash operations. |
| On identity/Trash failure, restore the candidate where safe; otherwise preserve the recovery copy and report its location. | Never turn an interrupted Trash operation into permanent loss. |
| Re-read Kudu settings during cleanup and reject excluded or newly recent files. | Settings can change after scanning. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| No POSIX implementation existed for the provider's required recycle method. | Add the platform implementation and cache verified scan identities. |

## Resources

- Upstream Kudu IPC: `scripts/kudu/upstream/src/main/ipc/system-cleaner.ipc.ts`
- Upstream selected cleanup: `scripts/kudu/upstream/src/main/services/file-utils.ts`
- POSIX provider: `runtimes/app-platform-posix/src/features/cleanup/kudu_system_cleaner.rs`
- Shared contract: `runtimes/app-core/src/features/cleanup/kudu_system_cleaner.rs`
- Unified App Space caller: `runtimes/app-unified/src/features/cleanup/app_space.rs`
- Workspace Trash dependency: `Cargo.toml`, `runtimes/app-unified/Cargo.toml`
