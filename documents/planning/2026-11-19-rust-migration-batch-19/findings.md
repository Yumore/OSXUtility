# Findings & Decisions

## Requirements
- Preserve the requested Rust implementation, unified egui + Material UI, Windows/macOS/Linux runtime differences, and Simplified Chinese/Traditional Chinese/English support.
- Do not add or run tests without an explicit request. Keep high-risk operations behind existing identity, confirmation, cancellation, and recovery contracts.
- A parity audit with no safe implementation is not a migration completion result.

## Initial Findings
- Batch 18 is pushed and the working tree was clean at `1781524eedc563f14fb69b361cf15f2f20307270`.
- Batch 18 added local-only Android `adapt` help, Overview initial application loading state, and a three-language Cleaner Plus large-file skip explanation.
- Batch 18 kept Windows registry MRU, macOS quarantine SQLite, pi-rust durable SQLite integration, and pi-rust loader diagnostics open because their current APIs do not preserve required snapshot, canonical history, or extension lifecycle contracts.
- Batch 18's combined `app-unified` + `app-cli` macOS host check failed in unchanged `app-platform-windows` source; the isolated macOS host `app-unified` check passed. No Windows/Linux target or runtime validation was performed.
- Windows Kudu invalid-shortcut scanning has a source-proven false-positive risk: upstream only treats a target as missing after a reachable drive/UNC root and explicit ENOENT/ENOTDIR; Rust currently uses `Path::exists()`, which folds access-denied/offline-share errors into `false`. The existing Rust quarantine flow retains scan fingerprint revalidation and confirmation. A Windows-provider-only fix is underway to make ambiguous errors unknown/skipped.
- Kudu database optimization's macOS path is not migrated: upstream scans by path and runs path-based SQLite `VACUUM`, while the Rust optimizer/UI are Windows-only and the POSIX provider has no identity-anchored VFS for the database and sidecars or cancellation/partial-result contract. Do not add a path-only macOS implementation.
- The pinned pi-rust TUI offers `/` command autocomplete, but OSXUtility's prompt autocomplete is currently for `@workspace-path`; extension commands use a distinct invocation route from `send_prompt`. An autocomplete-only port would send command text as ordinary prompt content, so command discovery and dispatch must be designed together.
- Machunt's pinned section 19 check uses Bash `-r` to test authorized_keys under the effective identity; Rust's prior `access()` checked real-ID semantics. The provider remains bounded to a no-follow/nonblocking ordinary-file path and a 1 MiB read cap; `faccessat(..., AT_EACCESS)` now aligns the permission test.
- Android upstream `input_blocked` is only used for Xiaomi-family devices and checks the fixed `INJECT_EVENTS` marker from `input keyevent 0`. The Rust CLI check now reports four states (not applicable, no denial observed, blocked, unknown), exposes no raw ADB output, and does not touch settings. The status-json schema remains unchanged and unconfirmed.

## Research Queue
- Compare distinct product/platform source slices to their active Rust entry points and identify the next concrete behavior delta.
- Record the selected source revision/license where an upstream implementation is used.
- Prefer read-only/local UI or CLI parity when the destructive provider contract is incomplete.

## Batch 19 Implemented Slices
- Windows Kudu shortcuts: only classify a target as missing when its drive/UNC root is reachable and target metadata returns explicit `NotFound`; ambiguous errors are skipped. Commit `6cffe56d`.
- macOS Machunt: use effective-UID access semantics for authorized_keys. Commit `3b0f061b` (amended from agent commit to satisfy rustfmt).
- Android CLI: bounded Xiaomi-family input-injection permission probe for `android check`; status-json remains untouched. Commit `13a3a896`.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Delegate source-disjoint reviews and require the root to integrate/review their commits. | The user explicitly requested parallel subtask work, and each lane must remain auditable. |
| Keep Batch 18 safety blockers open unless their missing APIs are supplied or safely implemented. | Do not weaken identity, history, or extension lifecycle guarantees for partial parity. |
