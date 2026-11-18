# Findings & Decisions

## Requirements
- Continue the user's project-wide Rust migration request with egui + Material UI and preserve platform-specific behavior.
- Keep source attribution and license/provenance records intact; don't delete first-party or upstream files until feature parity and reachability review pass.
- Do not add/run tests in this session; perform source review, `git diff --check`, targeted formatting review, and host Cargo check when Rust source changes.

## Research Findings
- Batch 15 is pushed; current clean `main` is `77a32a65`.
- Batch 15 source counts remain Swift 0, C# 0, Python 3, PowerShell 220, JS/TS 553, Rust 724, shell 4, cmd/batch 1. These counts are not a migration percentage.
- Existing Kudu Privacy Traces demand identifies Windows Registry MRU/Jump Lists and macOS `LSQuarantineEvent` as unfinished; Batch 14 deferred SQLite mutation because a pathname subprocess would break the retained-directory-fd identity boundary.
- Pi demand identifies the durable journal SQLite backend and remaining host hooks/extension diagnostics as unfinished; the root `Cargo.toml` already includes bundled `rusqlite`, but the pinned upstream API and persistence semantics must be verified.
- Current tracked source counts (file counts, not feature completion): Rust 724, JS/TS 553, PowerShell-family 220, Python 3, shell 4, cmd/batch 1, Swift 0, C# 0.

## Batch 16 Audit Results
- Windows Kudu v3.8.0 at `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` supports eight bounded registry MRUs in addition to direct Recent/Office `.lnk` entries. Registry mutation requires an exact scan-time value snapshot, explicit confirmation, and a successful backup before mutation. Current Privacy Traces plumbing only supports identity-checked filesystem recycling; the registry cleaner lacks scan-time value drift checks and the same confirmation contract. Do not delete Jump List files: upstream excludes AutomaticDestinations and CustomDestinations because pinned entries are mixed in.
- macOS quarantine cleanup cannot safely use a pathname subprocess. The current POSIX provider retains a parent directory descriptor and file identity, not a SQLite database descriptor; a safe implementation needs an identity-anchored SQLite VFS for main DB/WAL/SHM/journal, bounded cancellation/busy behavior, and an explicit partial result for a busy checkpoint.
- Pinned `rpi-durable` revision `668d7d7b570954715f7781bf22e005ad83d51b2e` exposes an opt-in SQLite journal backend, but it does not replace canonical JSONL session history or define session ID/lineage, fork/rebind, migration/export, replay/recovery, or retention/delete behavior.
- The app already summarizes extension registrations and renders `UiComponent` in Material. Startup extension diagnostics are still lost because pinned `rpi-cli::session::prepare_extensions` supplies `NullDiagnostics`; the app's current upstream API call has no diagnostics injection parameter. A future fix needs an upstream extension or app-owned loader boundary that exposes bounded, sanitized diagnostics without changing approval/session semantics.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
- Treat absence of a safe SQLite identity-anchored mechanism or unverified session migration semantics as a documented blocker for that slice, not as permission to approximate. | Trace deletion and durable recovery require exact identity, journaling, and compatibility guarantees. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Planning initializer writes into `.planning/`, while project instructions require planning files only in `documents/planning/`. | Move the initialized named plan into the required directory and remove the temporary generated root/pointer. |
| All four Batch 16 areas depend on missing safety contracts or upstream injection points. | Close this batch as audit-only, keep the corresponding migration items open, and record the concrete prerequisites for a later implementation. |

## Resources
-
