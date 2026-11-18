# Findings

## Confirmed scope
- Upstream Darwin system rules have 27 directory targets. Linux has 23 directory targets and one single-file target.
- Linux `/var/log/journal` requests a managed `journal-vacuum` operation; it must not become a normal file candidate in a scan-only path.
- POSIX has no Kudu schedule runtime, system-cleaner provider, or scan-history provider. `app-unified` schedule UI, runner, and main wiring are Windows-only today.
- The shared Kudu schedule policy already models calendar recurrence in local civil time and has a provider/runtime contract. Its Windows-only clock fallback treats civil time as UTC and is not suitable for POSIX.
- Schedule/history persistence should reuse the existing POSIX Kudu data-directory override and the current `history.json` format. Config storage already demonstrates no-follow reads, identity checks, private temporary writes, fsync, and atomic rename.

## Validation limits
- POSIX runner stores only schedule name, category names, counts, duration and timestamps in each scheduled history entry; it never copies candidate paths, file names, size values or cleanup receipts.
- `KuduScanHistoryStore` writes the existing `history.json` array with validation, 200-entry/4 MiB limits, private permissions, no-follow reads and atomic writes. Its generic shared history contract does not globally prohibit path-valued optional fields; the POSIX schedule runner leaves those fields unset.
- POSIX schedule conditions for idle, AC power and game mode remain fail-closed when an old persisted schedule requests them. New/edit-saved POSIX schedules clear those unsupported conditions; disk free-space is sampled only when requested.
- Upstream repository and license metadata remain the existing pinned Kudu source record: v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT. This slice consumes existing checked-in Darwin/Linux JSON rules and does not update or copy upstream files.
- Locked/offline macOS host `cargo check --jobs 6 -p app-unified` passed after fixing one nested-`Result` issue in the cleaner and generic-panel platform/borrow errors. Targeted Rust 2021 rustfmt and `git diff --check` passed.
- No tests, Linux target build, DST runtime exercise, actual system scan, GUI interaction or package assembly were run. The check does not prove Windows cfg compilation or macOS/Linux behavior.
- The app must remain open for scheduled work; no LaunchAgent/systemd service is in scope.
- POSIX scanning uses bounded path-based metadata/enumeration checks and does not use descriptor-relative traversal, so filesystem changes can race those checks. The scheduled runner only reads candidate metadata, records counts, and never invokes deletion; this limitation must be revisited before any POSIX cleanup/apply path is added.
- Second independent review confirmed lifecycle wiring and count-only history in the POSIX runner, and found two gaps: worker shutdown was not joined, and POSIX status strings missed the shared panel's localizer. It also identified that POSIX `complete()` treats stale/interrupted runs as successful no-ops, which could make the runner write history after the runtime had marked the run interrupted.
- Follow-up fix distinguishes committed from stale/interrupted runs, preserves count-only history after a completed scan even if the schedule definition changed, suppresses history when the scan itself is cancelled, confirms a deferred trigger was committed before reporting it as deferred, and bounds worker shutdown waiting to eight seconds. POSIX runner messages and authorization reasons are localized in all three supported UI languages.
