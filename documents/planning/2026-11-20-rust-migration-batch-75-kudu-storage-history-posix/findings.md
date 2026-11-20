# Findings & Decisions

## Verified Gap

- Pinned Kudu v3.8.0 at `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` exposes Storage History on all supported platforms. Only the power/Game Mode probe is Windows-specific.
- Rust already defines `KuduStorageHistoryProvider` in `runtimes/app-core/src/features/storage/kudu_storage_history.rs` and a complete egui Material panel in `runtimes/app-unified/src/features/storage/storage_history.rs`.
- `WindowsKuduStorageHistory` is the only implementation. Navigation, panel state and periodic polling are currently `cfg(windows)`.
- The POSIX crate exports `kudu_user_data_directory`, but that function only returns a path; safe directory creation/ownership validation is private to `PosixKuduScanHistory`.

## POSIX Safety Evidence

- `MetadataExt::dev()/ino()` helpers in the POSIX cleaner/privacy modules are file identities, not persistent volume IDs and cannot identify same-device bind mounts.
- `kudu_system_cleaner` recursive scanning does not preserve directory handles or detect same-device mount boundaries; do not copy it as a Storage History scanner.
- `kudu_privacy_traces` has fd-relative `openat(O_DIRECTORY|O_NOFOLLOW)` patterns, but its helpers are private, fixed-root and do not enforce mount identity.
- `kudu_scan_history.rs` has private-directory ownership/mode checks, `O_NOFOLLOW` reads, `flock`, identity-checked atomic writes and directory fsync. Its single-file helper is not directly reusable for an index plus per-snapshot detail store.
- Linux requires mount-table identity (including bind mounts); macOS requires mount enumeration and its own volume identity. Neither exists in the current POSIX crate. `statvfs` exists only as a private HOME free-percent helper.

## Decisions

- Extend the existing provider contract and UI; do not add a second Storage History page.
- Preserve Windows behavior unchanged.
- Fail closed on unknown/remote filesystems and on any root whose current identity cannot be revalidated.
- Never treat `st_dev` alone as a durable volume identity.
- Daily capture must not become an unconditional background scan when POSIX idle/power state is unknown.

## Open Questions

- Daily capture remains unsupported on POSIX because no verified idle and external-power probes were found; the UI hides the toggle and does not start its periodic worker.
- Linux target compilation and runtime behavior remain unverified because the active MacPorts Rust sysroot does not include `x86_64-unknown-linux-gnu` `core` and this environment has no `rustup`, Docker, or Podman.

## Progress Checkpoint (2026-11-20)

- Tracked source inventory: 758 `.rs`, 553 `.js/.mjs/.ts/.tsx`, 227 PowerShell-family files, 3 `.py`, 4 `.sh`, 1 `.cmd`, and 0 `.swift`/`.cs`. These include upstream/support code and are not a migration percentage.
- `main` and `origin/main` are synchronized at `db919113` (Batch 74). Batch 75 has uncommitted planning files, the `posix_volume.rs` helper, and its POSIX module declaration.
- The volume helper is not yet connected to a `KuduStorageHistoryProvider`, and Unix navigation, panel startup, and polling are still Windows-gated. Therefore no user-facing POSIX Storage History parity is complete yet.
- The helper's Linux filesystem allowlist, mount-table identity and macOS mount key still need review for stability and safe fail-closed behavior. It now passes a macOS host crate check, but has no Linux target or runtime validation.
- The Windows provider's reusable behavior includes the bounded index/detail format, SHA-256 verification, 90-day/900-snapshot retention, alert calculations, capture lifecycle, and comparison/export operations. Its root validation, `read_dir` scanner, Windows file identity, storage paths, open action, and daily idle/AC gate are platform-specific and must not be copied as-is.
- The current Windows scan uses path-based `read_dir` plus before/after identity checks. POSIX implementation must use fd-relative traversal with no-follow opens and mount-ID checks at each child; identity checks around a pathname alone are insufficient for the stronger POSIX requirement established for this batch.
- POSIX `kudu_scan_history.rs` provides reusable design precedent for private user-owned directories/files (`0700`/`0600`), no-follow file opens, lock files with `flock`, capped reads, checksummed/atomic replacement, file and directory fsync. Its helpers are private to the module and currently cover one JSON array only.
- `app-platform-posix` already depends on `libc`, `serde`, `serde_json`, and `sha2`, sufficient for a POSIX implementation without adding dependencies. The unified Storage History field/init/poll and the Cleanup tab/navigation arm are currently Windows-only; making the page cross-platform also requires `cfg(unix)` platform construction and moving common poll/render/event handling out of Windows-only blocks.
- The POSIX schedule provider explicitly documents that desktop-idle and power-source probes are not implemented (`kudu_schedule.rs:265-271`). Therefore daily Storage History capture cannot safely run on POSIX yet; it must remain disabled or explicitly unsupported until those conditions are verifiable.
- The current macOS/Linux volume-key derivation is only a candidate identity scheme. No remount/reboot stability evidence has been collected; the provider must not claim durable scope identity until that is verified or fail closed when it cannot be established.
- The shared panel module is already compiled for non-Windows builds (with dead-code allowance), but its `App` field, construction, cleanup navigation entry/arm, and polling/event forwarding remain `cfg(windows)`. UI portability requires changing all of those sites together.
- The panel currently presents the daily-capture toggle unconditionally and polls `run_daily_capture()` every ten minutes even while hidden. POSIX must suppress the toggle and skip the daily worker until safe idle/AC probes exist; returning `Ok(None)` alone would leave a misleading setting.
- Windows capture also imports Kudu exclusion paths and the notification preference through its downloads-review feature. The POSIX provider has no corresponding exported helper found so far; the Rust port must read the same Kudu settings schema rather than silently scan excluded paths or discard configured alert behavior.
- The Windows adapter confirms the shared settings keys: top-level `settings.exclusions` (string array; extension entries like `*.tmp` are supported) and `settings.showNotificationOnComplete` (bool, default true). POSIX reads its own `config.json` from `kudu_user_data_directory()` and must resolve/canonicalize path exclusions with POSIX case-sensitive boundary semantics.
- The provider's `open` action needs a POSIX launcher path (macOS `open`, Linux `xdg-open`) after validating that the snapshot row remains under the tracked directory and is not a symlink/mount escape. A general POSIX path-opening helper was not found in this crate.
- `kudu_privacy_traces.rs` already has audited local patterns for `openat(O_DIRECTORY|O_NOFOLLOW)`, `fdopendir/readdir`, and descriptor-relative child opens. These can form the scanner foundation, with per-directory mount identity added rather than using path-based `read_dir`.
- `PosixKuduSettingsStore` reads the canonical Kudu config with a 1 MiB cap and `O_NOFOLLOW`; the provider can use that same config source for exclusions/notification preferences after mapping the exact setting paths from the Windows adapter.
- The existing `StorageHistoryProvider` trait has no capability query for daily capture. The shared panel needs one so POSIX can hide the daily toggle and avoid a misleading background poll while Windows keeps its current behavior.
- `cleanup_ui.rs` separates the Windows-only overview/navigation/content dispatcher from the non-Windows dispatcher. POSIX integration must add Storage History to each corresponding Unix path rather than only widening the existing Windows match arm.
- The first unified-app integration now widens the tab/field, adds Unix overview/navigation/content arms, constructs the POSIX provider, and polls it on Unix using common cleanup/security busy state. Focused app compilation is required next to catch cfg and constructor issues.

## Batch 75 Implementation Update (2026-11-20)

- Added `PosixKuduStorageHistory` with the shared provider contract, private bounded/checksummed storage, retention, alert calculations, cancellable scans, snapshot compare/export/open/delete actions, and Kudu exclusions.
- The scanner uses descriptor-relative no-follow traversal and checks opened directories plus regular files against the root mount identity. Snapshot compare/export/open now load their index and details under one store lock; export writes a private temporary file and atomically renames it into the selected parent directory.
- macOS persisted volume identity uses Apple's persistent volume UUID resource property (`kCFURLVolumeUUIDStringKey`); missing or malformed IDs fail closed. Linux resolves the mount's major/minor to exactly one `/dev/disk/by-uuid` block-device mapping and includes that UUID plus filesystem type and mount root; missing or ambiguous mappings fail closed. Filesystems without durable block UUIDs, including `tmpfs` and `ramfs`, are rejected. Cloned Linux filesystem UUIDs remain a possible identity collision if only one clone is mounted at a time.
- Added file-mount checks for regular files as well as directories. Unrepresentable non-UTF-8 names now make a snapshot partial rather than silently complete.
- Added a provider daily-capture capability, localized unavailable text in all three languages, Unix Cleanup navigation/rendering, provider construction, operation exclusion, polling, and automation-event forwarding.
- Primary references: [Apple `volumeUUIDString`](https://developer.apple.com/documentation/foundation/urlresourcevalues/volumeuuidstring) documents the volume UUID as persistent and optional; [Linux `mount(8)`](https://man7.org/linux/man-pages/man8/mount.8.html) and [`fstab(5)`](https://www.man7.org/linux/man-pages/man5/fstab.5.html) describe UUID-based filesystem identity and warn that copied UUIDs need not be unique.
- Validation: focused `rustfmt` and `git diff --check` pass. Locked offline macOS host checks pass for `app-platform-posix` and `app-unified`. Linux `cargo check` was attempted but cannot find target `core`; no Linux target standard library is installed. No tests, release build, runtime UI, or device validation were run.
