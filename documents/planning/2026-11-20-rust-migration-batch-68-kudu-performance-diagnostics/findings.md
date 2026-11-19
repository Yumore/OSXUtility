# Findings & Decisions

## Requirements
- Preserve the reachable upstream Kudu Performance Diagnostics feature, including local capture/session management/export and its Cloud analysis flow.
- Support Windows, macOS, and Linux through Rust platform detection and the unified Material UI.
- Keep process metrics opt-in both for local capture and Cloud sharing; never include notes, credentials, account fingerprints, or unknown fields in upload JSON.
- Preserve secure local session storage, size/count bounds, explicit upload preview/consent, safe ambiguous-request handling, and Cloud deletion rules.
- Keep the Kudu upstream source and license until complete feature parity and reachability review.

## Source Findings
- The pinned Kudu UI exposes `/performance-diagnostics` at `scripts/kudu/upstream/src/renderer/src/App.tsx`; its service, recorder, store, cloud protocol, shared model, and UI are under `scripts/kudu/upstream/src/{main,shared,renderer}`.
- The upstream recorder supports 120, 300, or 900 seconds at one-second cadence, optional process samples every ten seconds, sparse disk samples every five seconds, and checkpoints every ten samples.
- The upstream store encrypts local records, caps files at 2 MiB, retains at most 30 sessions, and supports up to 100 records in history enumeration.
- Cloud uploads are capped at 1 MiB; preview tokens expire after five minutes; consent/reference is saved before network submission; ambiguous errors retain a refresh/delete reference; the fixed origin is `https://cloud.usekudu.com`.
- The Rust app previously had live performance monitoring and Activity diagnostics, but no matching recorder/session feature. Batch 68 now adds the diagnostics page, capture, session history, editing/pinning/export, metrics and process views, preview/consent, Cloud actions, and report display.
- Kudu Cloud credentials now use the platform settings provider. Windows retains the existing DPAPI/Electron safeStorage path; POSIX migrates legacy plaintext keys into macOS Keychain or Linux Secret Service. There is no plaintext/file fallback, and Electron `v1:enc:` values fail closed on POSIX.
- Diagnostic records are encrypted through the existing Windows safeStorage codec or a POSIX AES-256-GCM envelope whose key is held in the native secret store. Records are capped at 2 MiB, 30 saved sessions, and 100 listed summaries. POSIX create uses an atomic same-directory hard link to avoid replacing a concurrent existing ID.
- Store APIs fail closed when a record cannot be decrypted, preserve upload consent and Cloud metadata outside the ordinary edit path, and block local removal while a Cloud report is retained. Cloud service rolls back rejected 4xx uploads to the previous known consent/reference; ambiguous transport and 5xx failures preserve a reference so removal cannot proceed silently.
- Recording writes and finalization require a non-cloneable worker lease. Ordinary saves cannot change sample payload, recording state, consent, or Cloud metadata; new recording creation rejects preexisting upload/Cloud state. History refresh recovers inactive `Recording` rows before listing, so a failed worker does not leave an undeletable row until app restart.
- Upload previews are single-use, five-minute tokens. Resetting a visible preview or switching sessions discards its pending token. Upload JSON is built from an allow-list; local title and notes, credentials, and account fingerprints are excluded.
- The local Cloud account fingerprint uses HMAC-SHA256 with a domain separator and device identifier, keyed by the Cloud API key. It is local metadata and excluded from upload JSON; this intentionally differs from the upstream scrypt derivation.
- The native UI reports the most recent sampled top-five process snapshot. Process sampling defaults off and runs every ten seconds only when enabled. Cloud sharing has a separate opt-in and shows the exact JSON before confirmation.

## Open Questions
- The unified UI currently has a single `Page::Monitoring`; `show_monitoring` owns the cross-platform snapshot, while the extra Kudu chart panel is `#[cfg(windows)]`. Diagnostics needs explicit navigation wiring and three-language strings.
- `app-unified` already depends on `sysinfo`, `reqwest`, `url`, `serde_json`, `sha2`, and `zeroize`. The generic monitor uses `sysinfo`, but does not expose the upstream recorder cadence or cross-platform disk I/O rates.
- The unified sampler uses `sysinfo::used_memory`, which can differ from upstream `systeminformation.mem.active` on Linux. Windows uses performance counters with a `sysinfo` fallback for disk I/O; macOS/Linux use `sysinfo` aggregate disk counters. These sources can differ from upstream `fsStats`, so the port should not claim exact metric equivalence.
- Credentials and records have bounded, fail-closed OS-backed storage implementations, but only the macOS host compile has completed so far. Windows and Linux builds and native runtime checks still need their respective environments.
- The integration passed `cargo check --locked --offline --jobs 6 -p app-unified` on macOS. This proves host compilation only; no tests, actual recorder run, GUI rendering, process capture, Cloud request, or upload has been exercised.
- The diagnostics page is a separate sidebar destination, leaving the existing Monitoring page and Windows-only live Kudu chart behavior unchanged.
- Independent failure-path review found that a dropped worker lease could leave a persisted `Recording` row. The UI now recovers inactive rows before each history refresh; the active lease prevents recovery from touching a still-running worker, and a selected detail view reloads if its state became stale.
