# POSIX Kudu Scheduled System Scan

## Goal
Expose Kudu's existing daily/weekly/monthly `cleaner:system` schedules on macOS/Linux while the app is running. The first POSIX slice only scans and records counts; it never automatically removes files.

## Scope
- Add a POSIX schedule store, local clock with explicit DST behavior, environment provider, and runtime.
- Add bounded POSIX scan-history storage using the existing `ScanHistoryEntry` format.
- Add a bounded scan-only system-cleaner provider using upstream Darwin/Linux rules.
- Generalize the shared schedule panel/runtime seam and add a POSIX runner that accepts only `CleanerSystem`, ignores `auto_apply`, and records count-only history.
- Connect the feature in app-unified for macOS/Linux; schedule execution stops when the app exits.

## Safety and parity decisions
- Scheduled workflows are process-local, with a five-second initial check and minute polling, matching the existing contract.
- DST gaps are skipped; a repeated wall-clock time in a fall-back fold runs once using the earlier UTC instant. Never claim a future UTC occurrence.
- POSIX UI permits only `CleanerSystem`; unknown tasks loaded from saved schedules become explicit partial results and are not run.
- `auto_apply` is forced off for POSIX runs. Linux `journal-vacuum` is a managed unsupported target, never a file-tree cleanup candidate.
- `needsAdmin` targets are skipped without elevation; path resolution accepts only known rule variables and rejects unsafe child targets/symlink traversal.
- Preserve the shared Kudu `config.json` and `history.json` contracts and do not implement placeholder versions of Windows-only history methods.

## Phases
1. Requirements, interfaces, bounded rules and DST behavior.
2. POSIX store/clock/runtime, history store and scan provider.
3. Generic schedule panel seam, scan-only runner and app-unified wiring.
4. Independent code review, targeted Rust formatting, diff checks, and an offline Cargo check after confirming no Cargo build is already running. No tests unless requested.
5. Update migration ledgers, make one local commit for this slice, push under standing authorization, verify remote and clean worktree.

## Open Questions
- Confirm the workspace's earliest supported Unix Rust/libc target and available host compilation target before relying on libc local-time conversion.
- Review POSIX schedule conditions; default all unsupported/unknown gates off or fail closed, and expose only conditions backed by a real provider.

## Status
Phases 1-4 are implemented and validated on the macOS host; independent review found no remaining concrete defects. Feature commit `2158fe97` and this delivery record are pushed to `origin/main`.
