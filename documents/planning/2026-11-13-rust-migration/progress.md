# Progress Log (updated 2026-11-18)

- 2026-11-18: Routed Cleaner Plus scheduled presets and app-cli scheduled logs through the selected Rust data directory. Preset migration preserves old Rust data first and imports Python data only when missing; directory switches merge current, previous Rust and Python logs, with same-name target priority and 100,000 scan-item, 20,000-file, 64 MiB/file, and 2 GiB total caps. Targeted rustfmt/diff checks and the temporary host compile harness pass. No tests or real task/log operations were run; the harness excludes Windows cfg/API branches. Commit `6a0a5859` pushed and verified at `origin/main`; worktree clean. Next: finish the residual Cleaner Plus Python diagnostics/workflow audit before removing its UI and two upstream test files.
- 2026-11-18: Refreshed tracked-source counts after the push: 3 Python, 227 PowerShell-family, 0 Swift and 0 C# files. PowerShell files include vendored modules, tests and compatibility/build/maintenance scripts; each source root needs a provenance and active-entry audit before cleanup.
- 2026-11-18: Pushed the file-manager failure diagnostic slice as `4929dbaf` and the soft-link toolbox data-directory migration as `5202842f`; remote `main` equals local `HEAD` and the worktree is clean. Tracked inventory remains three Python files (one product module plus two regression tests), zero Swift, and zero C#. PowerShell/CMD/Bash and vendored third-party assets still require their own behavior/provenance audits; no legacy files were deleted. Next Cleaner Plus data-directory gap: scheduled preset and log stores still use a separate `%LOCALAPPDATA%/AntiDefender/Ccleaner` root.
- 2026-11-18: Corrected the configuration-directory audit: Cleaner Plus rule files already follow the Rust directory pointer. Migrated soft-link history and journal to the same pointer, including bounded lazy copy from the old Python runtime directory and copy-on-switch. Targeted rustfmt passed; the `app-platform-windows` host check is invalid on macOS and failed in existing Windows-only code paths. Scheduled task preset/log storage remains outside the selected directory and is the next related audit item.
- 2026-11-18: Migrated Cleaner Plus cleanup path-menu launch failures into bounded, path-free Rust Activity diagnostics while retaining the existing page error. Locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed; no tests, GUI, process launch, or other-platform build was run. The Python UI/log audit remains open; no legacy source was deleted.
- 2026-11-18: Follow-up review of the Rust Kudu onboarding found that old Windows `settings.runAtStartup` was not imported for users whose legacy onboarding was already complete. Added a persisted one-time migration marker and pending value for both fresh and existing Rust preference files; successful login-item reconciliation clears the pending value, while failure retains it for a later launch. Locked offline macOS app `cargo check` and preference-file `rustfmt --check` pass. Windows-only code was manually reviewed because this host has no Windows target; no tests or Task Scheduler operation ran. Next: continue the remaining Python diagnostics/workflow audit and source-provenance inventory before cleanup.
- 2026-11-18: Committed and pushed the Kudu autostart migration as `d3563be6` and the Cleaner Plus rule-estimate Activity diagnostics as `d9d5f3e5`; remote `main` matches and the worktree is clean. Rule estimate diagnostics omit rule paths, keep page details, sample at most three events, and exclude user cancellation/safety-budget stops. Locked offline macOS app check and targeted estimate-panel rustfmt passed; Windows-only module compilation and behavior remain unverified. Refreshed PowerShell-family count: 227, including 119 third-party Win11Debloat files and 40 PowerShell-runtime files; first-party build/compatibility scripts still need lifecycle mapping. Python main and tests remain until the full audit is complete.

- 2026-11-16: Fast-forwarded `main` to `origin/main` at `8d1ffc881d76f8b231977d665734412fd384305a`. Remote migration removed the remaining tracked product Swift sources; current tracked inventory is 0 Swift, 0 C#, 3 Python and 230 PowerShell files. Fixed four Rust compile regressions from the merge; locked offline macOS app-unified `cargo check` passes. Preserved untracked local `runtimes/toolchains/`. Next slice is Cleaner Plus built-in-rule protection, deletion tombstones and reset behavior; Python remains until the other workflows are migrated.
- 2026-11-16: Migrated Cleaner Plus built-in-rule protection into the Rust rule manager. Protection defaults on; disabling it permits confirmed per-user tombstones, and a restore action clears them. Rule management retains the complete frozen catalog while estimate/audit/execution paths use the filtered set. Settings are bounded, versioned and atomically persisted. Targeted formatting, whitespace, and locked offline macOS app check passed; Windows target is unavailable, and no tests were run. Python Settings tray/config/diagnostics and other pages remain.
- 2026-11-16: Added a localized Activity-page diagnostic export for app/platform metadata, recent bounded background task logs, and recent Automation actions; known user-root paths are redacted. Targeted `rustfmt --check`, whitespace check, and locked offline macOS app Cargo check passed. No file-dialog runtime check or tests were run; Python's separate page-log text and other Settings workflows remain.
- 2026-11-16: Committed and pushed the diagnostic export as `d6aeceb9`; fetched `origin` and confirmed `main` matches the remote.

- 2026-11-15: Follow-up slice adds the pi-rust `httpProxy` setting to Agent Settings. Targeted formatting, seven-key locale audit, whitespace check, and locked offline macOS app check passed. The proxy is session-start configuration that uses process environment variables, so the UI states restart and environment precedence explicitly.
- 2026-11-15: Current checkpoint verified at `ac9f7c5b` (`main` matches `origin/main`); unrelated `.DS_Store`, deleted Xcode project files, and `security_ui.rs` edits remain user-owned. Persisted pi-rust Markdown theme selection in the existing cross-platform UI preferences; targeted formatting, three-locale key audit, whitespace check, and locked offline macOS app check passed. No tests, GUI, theme-file runtime, or Windows/Linux builds were run.

- 2026-11-14: Committed and pushed Kudu dashboard startup/lifetime counters as `a325f42d`; remote `main` matches the local commit. The only existing worktree change remains the user's unstaged `security_ui.rs` edit.
- 2026-11-14: Localized fixed text and known process errors across the unified Monitoring page in simplified Chinese, traditional Chinese, and English. Kept sampling timing, process authorization/confirmation, and menu-bar metric persistence unchanged; provider diagnostic details remain visible.
- Monitoring verification: targeted `rustfmt --check`, dictionary reference validation (no missing keys), `git diff --check`, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. No tests, GUI, process termination, login-item operation, or other-platform build was run.
- During compile, an extra dereference of a translated metric label produced `E0277`; passing the borrowed label fixed it. A review of the actual memory-pressure enum also corrected the locale mapping from the assumed state names to the provider's `Elevated` label.
- Localized the one fixed legacy-menu-bar-preference import success notice discovered during review; runtime error details remain intact.
- Initial desktop-overlay source lookup used the wrong Swift feature directory and made no changes; locate it with `rg --files` before continuing.
- 2026-11-14: While localizing Monitoring, two broad patch contexts matched text that had already changed in an earlier hunk and were rejected without applying. Re-read the current lines and reapplied the helper/signature edits as a narrower patch.
- The first locked offline Monitoring localization check caught that the localized metric label was already an `&str`; dereferencing it produced an unsized `str`. Pass the borrowed label directly and rerun the check.

## Session: 2026-11-13

### Current Status
- **Phase:** 3 - Implementation (next migration slice)
- **Started:** 2026-11-13

### Current continuation
- Investigated whether eframe exposes a safe macOS Finder document-open hook. It does not; replacing winit's application delegate is unsafe, so archive default-handler registration remains deferred.
- Started migrating the separate Swift `SMAppService.mainApp` login-at-startup control into the Rust Monitoring Material UI, reusing the existing objc2 ServiceManagement dependency.
- First locked offline `cargo check` found a missing `crate::service_management` module import in the new UI call; added the explicit cfg-gated import before retrying.
- A combined documentation patch did not match the existing logger paragraph and made no changes; will append the migration record using the actual file endings.
- Migrated the Swift main-app login item status/register/unregister controls to the Rust Material Monitoring card. Added an explicit settings handoff for approval and status refresh; independent review cleared stale state during refresh/failure.
- Targeted `rustfmt`, `git diff --check`, and the final locked offline macOS `cargo check -p app-unified -j 6` passed. No tests, login-item operations, app packaging, GUI or Windows/Linux target validation were run.
- Committed the login-item slice as `03fba5a4` and pushed it to `origin/main`; `git ls-remote` matched the local commit. The unrelated `security_ui.rs` modification remains unstaged.
- The first Kudu-leftovers wiring patch did not match the actual `cleanup_ui.rs` context and was rejected without changes; reapplying the module and host wiring in separate, narrower patches.
- Copied the existing Windows Kudu leftovers panel into `app-unified`, translated its controls into the unified English Material UI, added explicit loading status, and wired one shared Windows provider behind the scanner/cleaner contracts.
- `rustup target list --installed` could not run because `rustup` is not installed on this MacPorts Rust host; checking the active rustc sysroot directly for Windows target libraries instead.

### Actions Taken
- Restored repository state: clean `main` at `25e6dfd1`, tracking `origin/main`.
- Read Swift monitoring implementation and Rust monitoring/menu-bar code; selected GPU/temperature/fan parity as the next slice.
- Initialized this continuing migration plan after finding no existing `.planning` directory.
- Implemented macOS IOKit accelerator sampling, optional Snapshot fields, Material monitoring cards, and menu bar selection/rendering for GPU, temperature, and fan metrics.
- Added direct macOS-only objc2 IOKit/CoreFoundation dependencies and updated Cargo.lock.
- Updated the existing Rust migration demand/log and third-party notices.
- Committed and pushed the telemetry slice as `577586d6`; remote `origin/main` matches.
- Committed and pushed the CPU history slice as `7e7bf4fb`; remote `origin/main` matches.
- Began the next slice by comparing Swift's 60-point CPU chart with the existing Rust monitor snapshot and Automation history.
- Added a 60-point in-memory CPU history and Material line chart to Monitoring; it consumes existing periodic snapshots and remains separate from Automation's persisted 24-hour histories.
- Started the next parity slice: inspect old Swift per-core CPU/load details and port them through the Rust cross-platform `sysinfo` snapshot.
- Added CPU brand, logical core count, per-core usage, and optional 1/5/15-minute load averages to Rust Monitoring; rendered the data as a responsive Material card.
- Updated the existing demand and logger documents and independently reviewed the feature diff.
- Built the release binary and packaged v6 macOS preview; both app plists and main/helper ad-hoc signatures validate.
- Committed as `faa84c87` and pushed to `origin/main`; verified the remote branch points at the new commit and the working tree is clean.
- Continued the Monitoring parity slice with platform CPU tick providers (Mach, `/proc/stat`, `GetSystemTimes`), User/System percentages, and macOS Foundation thermal status.
- Recorded `libc`/`mach2` upstream and license details in both third-party notice files and updated the Monitoring demand/logger.
- Built the updated release binary and packaged v7 macOS preview; main/helper plists and signatures validate.
- Committed the CPU breakdown and thermal slice as `5a6a99d6` and pushed it to `origin/main`; final synchronization check is in progress.

### Test Results
| Test | Expected | Actual | Status |
|------|----------|--------|--------|
| Initial worktree inspection | No unrelated modifications | Clean before edits | passed |
| `cargo fmt --manifest-path Cargo.toml -p app-unified` | Rust files formatted | Passed | passed |
| `cargo check --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` | macOS code compiles without new diagnostics | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `cargo check --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after review optimization | Selected-only helper sensor reads compile | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `cargo fmt --manifest-path Cargo.toml -p app-unified` after CPU history implementation | Rust files formatted | Passed | passed |
| `cargo check --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU history implementation | CPU history state and Material chart compile | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `cargo build --release --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU history implementation | Release binary includes chart | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `scripts/package_unified_macos.sh` for v5 bundle | Release `.app` includes CPU history chart and validates | Passed; 46 Cargo packages lack local license files, so preview only | passed |
| `plutil -lint` and package signature checks during v5 build | Main/helper bundle metadata validates | Both plists OK; main and nested helper ad-hoc signatures valid | passed |
| `cargo build --release --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` | Release binary builds | Passed after sensor gating; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `scripts/package_unified_macos.sh` for v4 bundle | Release `.app` has valid plists/signature | Passed; 46 Cargo packages lack local license files, so preview only | passed |
| `plutil -lint`, `codesign --verify --strict`, `file` | Package metadata and binary validate | Both Info.plists OK; ad-hoc signature valid; x86_64 Mach-O | passed |
| `cargo fmt --manifest-path Cargo.toml -p app-unified -- --check` and `git diff --check` | Formatting and whitespace clean | Passed | passed |
| `cargo check --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU details | New snapshot fields and Material CPU details compile | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `cargo build --release --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU details | Release binary builds | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `scripts/package_unified_macos.sh` for v6 | Updated `.app` has validated metadata and signatures | Passed; 46 Cargo packages lack local license files, so preview only | passed |
| `plutil -lint`, `codesign --verify --strict`, `file` | Main/helper metadata, signatures, and binary format validate | Both Info.plists and main/helper signatures valid; x86_64 Mach-O | passed |
| GUI, Windows/Linux target build, tests | Validate actual UI and other operating systems | Not run; outside this slice's verification | not run |
| `cargo fmt --manifest-path Cargo.toml -p app-unified -- --check` and `git diff --check` after CPU breakdown | Formatting and whitespace clean | Passed | passed |
| `cargo check --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU breakdown | macOS native bindings and shared UI compile | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `cargo build --release --locked --offline --manifest-path Cargo.toml -p app-unified -j 6` after CPU breakdown | Updated release binary builds | Passed; existing `block 0.1.6` future-incompatibility notice remains | passed |
| `scripts/package_unified_macos.sh` and v7 plist/signature checks | Updated app bundle validates | Passed; 46 Cargo packages lack local license files, so preview only | passed |
| Windows/Linux target compilation and runtime | Validate cfg-specific providers on their target systems | Not available here; local rustc has only macOS stdlib installed | not run |

### Errors
| Error | Resolution |
|-------|------------|
| zsh unmatched wildcard while locating cached crate source | Use a path inventory/search rather than wildcard expansion. |
| First macOS `cargo check` found an unsafe `CFRetained::from_raw` call and unnecessary unsafe wrappers around safe IOKit helpers | Put retained-pointer construction in an explicit unsafe block and removed unnecessary unsafe wrappers; locked offline check then passed. |
| Independent review found helper sampled GPU sensors when not selected | Gate helper IOKit sampling on GPU, temperature, or fan preference; locked check and final release rebuild passed. |

## 2026-11-13 Battery and memory details
- Added macOS/Linux/Windows battery providers and macOS/Linux memory detail providers; connected optional values to the unified Material Monitoring page.
- `cargo fmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, package plist checks, and main/helper signature verification passed.
- Release preview: `dist/OSXUtility-Unified-Release-2026-11-13-v8.app`; 46 Cargo dependencies lack local license texts, so it is local preview only. Windows/Linux cross-compilation, GUI, tests, and hardware readings remain unverified.
- Next: continue the remaining demand-document migration and validate monitoring on target platforms when those toolchains/devices are available.

## 2026-11-13 Process sorting parity
- Added independent CPU-ranked and memory-ranked top-30 process lists to each Monitoring snapshot. Added a Material UI sort toggle that defaults to memory.
- Preserved the existing process termination identity and ownership safeguards.
- Formatter, locked offline macOS check, and release build passed. v9 package main/helper Info.plists and deep strict code signature passed; main and helper binaries are x86_64 Mach-O. The package records 46 dependency license files missing and is for local preview only. Windows/Linux cross-compilation, GUI, tests, and process behavior remain unverified.

## 2026-11-13 Kudu cleanup receipt action history
- Cleanup Receipts now records clear and JSON export outcomes in the unified Automation action history, and records failed retry outcomes. Existing cleanup and successful retry history remains connected.
- Formatter, `git diff --check`, locked offline macOS check, and release build passed. v10 main/helper Info.plists and deep strict signatures validate; both binaries are x86_64 Mach-O.
- `dist/OSXUtility-Unified-Release-2026-11-13-v10.app` is a local preview only because 46 Cargo dependencies lack local license texts. No tests, Windows UI, or real cleanup/export/retry operation was run.

## 2026-11-13 Windows Firewall audit
- Ported the existing firewall panel behavior to the unified Material Security page using the existing app-core contract and Windows provider. Rule filtering and safe selection, snapshot revalidation, confirmation before disabling/deleting, action history, and shared operation locking are connected.
- The panel is created only for Windows builds; its worker and history events are polled by the app-wide Windows update loop, even when the Security page is not selected.
- Formatter, whitespace check, and locked offline macOS check passed. The final v12 release build and bundle passed main/helper Info.plist, deep strict signature, and x86_64 Mach-O checks. The package has 46 missing local crate license texts and is for local preview only. The module's Windows-only execution paths cannot be compiled or run on this Mac host; no firewall scan, change, UI, or test was run.
- Committed the firewall UI migration as `4f66c619` and pushed it; local `main` and `origin/main` were verified synchronized. The follow-up logger edit records the completed v12 validation after the push and will be committed without rewriting the published commit.

## 2026-11-13 Windows Kudu Cloud CVE scanner
- Migrated the read-only CVE browser into the unified Material Security page. Saved Cloud credentials are read only after an explicit query; the Windows provider and panel worker are polled app-wide and share the security-operation lock.
- Preserved severity/search/pagination, summary/details, NVD links, and routed fix-version actions to the unified package scan confirmation.
- `rustfmt --edition 2021 --check` on the new modules, `git diff --check`, locked offline macOS check, release build, v14 app bundle plist/signature/Mach-O checks passed. The bundle is local preview only because 46 local dependency license texts are missing. Windows target, GUI, real Cloud data, and tests remain unverified.
- Next: continue remaining Windows security capabilities, then audit the remaining platform and legacy functionality in the demand document.

## 2026-11-13 Windows app privacy history
- Added a Windows-only Material panel over the existing read-only `WindowsKuduAppPrivacy` provider. The scan is explicit and asynchronous; capability summaries, app/path search, recent filter, incremental display, and explicit Windows Settings links are connected.
- Added its task to the shared security-operation lock and app-wide poll loop. macOS locked offline check and formatter/whitespace checks passed; Windows registry path, GUI, and real history are not validated.
- Next: continue migrating remaining Windows privacy settings and other uncovered legacy capabilities.

## Windows Kudu Privacy Shield settings
- Added the settings half of the legacy privacy shield to the unified Material Security page, reusing its fixed app-core catalog and Windows recovery provider. Retained scan score/progress, unknown-state disabling, per-setting reversible toggles, category/all protect actions, Kudu history for bulk operations, and unified Automation events.
- Security-page entry scan is read-only and queues behind the firewall scan; operations and scans use app-wide polling and security mutual exclusion.
- Formatter, diff whitespace check, and locked offline macOS `cargo check` pass. Windows provider/UI remains target-uncompiled. Release build and package verification still pending.
- Release build and v16 package checks completed: both Info.plists, main/helper deep strict signatures, and x86_64 Mach-O passed. The bundle is local preview only with 46 missing local Cargo license texts.
- Committed the Kudu Privacy Shield slice as `3dde1119` and pushed it. `main`/`origin/main` are synchronized; the worktree is clean.

## 2026-11-13 Kudu Cloud connection and threat monitor
- Migrated link/reconnect/confirmed unlink/status controls and the read-only threat monitor into the unified Material Security page. Both panels share one `WindowsKuduCloudAgent`; startup auto-reconnect, notification overlay, threat snapshots, and generic Automation events are preserved.
- Updated the demand document and plan. New Rust panels pass standalone rustfmt and `git diff --check`; locked offline macOS `cargo check` passed. Windows-specific code remains uncompiled because this host lacks the Windows target/toolchain. Final release rebuild and v19 package completed after adding the Security navigation hit count.

- v19: release build passed; package plists and deep strict signature passed; main/helper are x86_64 Mach-O. Package is local preview only because 46 local Cargo license texts are missing. The installed Rust sysroot contains only `x86_64-apple-darwin`; Windows-only Cloud UI cannot be cross-compiled here.

- Committed and pushed Cloud connection/threat monitor migration as `14775a7e33b8a4308609137d82ead71f49203e25`; `HEAD` equals `origin/main`, and the worktree is clean. The overarching migration remains active; next slice is the Kudu Cloud breach monitor.

## 2026-11-13 Kudu Cloud breach monitor migration
- Added the Windows-only Material breach-monitor panel on the shared Cloud agent/provider. Preserved explicit fetches, in-memory session data, email add/remove/quota validation, filtering/sorting, individual/batch acknowledgement, subscription recovery links, reset on unlink, and sensitive-record masking. The Security navigation count now combines threat findings and unacknowledged breach events.
- Updated the existing demand document. Targeted formatter and macOS locked offline check passed; Windows-only UI/provider wiring is not compiled on this host. v21 release build, package checks, and page-level scrolling verification passed.

- v21: both app plists and deep strict signature passed; main/helper are x86_64 Mach-O. Bundle is local preview only due to 46 missing Cargo license texts. Windows-only code remains target-uncompiled; no tests or UI runtime were run.

- Committed and pushed Kudu Cloud breach-monitor migration as `ae938f161f79615b79bce8f887f4479448e834f8`; remote `origin/main` matches `HEAD` and the worktree is clean. The broader Rust migration remains in progress; the next work is the remaining Windows Security and platform gaps.

## 2026-11-13 Kudu Cloud threat preferences
- Added independent persisted controls for Cloud threat sharing and local in-app ThreatMonitor alerts to the shared Cloud card. Loads/saves run off the UI thread, reuse validated Kudu settings updates, restore the previous value on failure, and expose a retry when loading fails.
- Verification: standalone Windows panel rustfmt and `git diff --check` passed; locked offline macOS `cargo check` and release build passed; v23 bundle plists, deep strict signature, and x86_64 binaries passed. The 46 missing dependency license files keep the bundle local-preview only. Windows target std is absent, so Windows-specific code was not type-compiled or run; no tests or GUI were run.
- Continue auditing remaining Windows security/preferences and macOS/Linux platform gaps; overall migration remains in progress.

## 2026-11-13 Kudu cleanup share card
- Added a unified Material share dialog to the Windows Cleanup Receipts flow. A background history read combines the legacy scan-history projection with new receipts; only completed item/byte totals and allowlisted historical category IDs reach the card. Receipt names, raw categories, paths, errors, schedules, and device metadata are omitted. Theme/layout controls, category breakdown, PNG save, image/caption copy, and explicit platform links are retained.
- Reused `image`/`arboard`; added direct `ab_glyph` 0.2.32 and recorded/copied its Apache-2.0 license. `rustfmt --check`, locked offline macOS check, release build, and v25 package checks passed; both plists, deep strict signature, x86_64 binaries, and bundled ab_glyph license verified. The package is local-preview only due to 46 missing Cargo license texts. Windows-specific receipt-panel wiring remains uncompiled on this host; no tests or GUI were run.
- Continue the remaining project migration; the full legacy audit and platform parity work remain open.

## 2026-11-13 Windows Kudu Game Mode UI
- Migrated the existing game-mode configuration into the unified Material Automation page. The panel retains all 18 optimization choices, custom process lists, persisted `gameMode` settings, automatic game detection/activation/deactivation, and background status refresh. Manual activation shows the irreversible-impact confirmation; recoverable settings use the existing snapshot provider, with retry and explicit discard confirmation for pending snapshots.
- Activation, recovery, and recovery-discard outcomes enter unified Automation history without recording custom game names or provider error text. The panel participates in app-wide Windows cleanup/security/software operation locks.
- `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, and v28 app packaging passed. Main/helper Info.plists, deep strict code signature, and both x86_64 Mach-O binaries passed. Package has 46 missing local Cargo license texts and is local-preview only. The UI panel and provider trait calls were type-checked on macOS; the MacPorts Rust sysroot has only the macOS target, so Windows provider construction and `cfg(windows)` wiring remain target-uncompiled and unrun. No GUI or tests were run.
- Next: continue the full feature inventory, prioritizing Windows system/debloat integration and remaining platform parity; the project migration remains in progress.

## 2026-11-13 Windows Kudu Context Menu UI
- Migrated the Windows context-menu manager into a unified Material System page using the existing Rust provider contract. Preserved async scan/progress/cancel, scope/source/status/search filters, binary grouping, multi-select, enable/disable, delete confirmation, administrator relaunch, and persisted Windows 11 guidance. Cancelled scans remain read-only; the panel participates in app-wide maintenance locks and writes privacy-minimized Automation history.
- Updated the demand and engineering log. Targeted formatter, `git diff --check`, locked offline macOS `cargo check`, release build, v29 bundle plists, deep strict signature, and x86_64 Mach-O checks passed. The package is local-preview-only because 46 Cargo dependencies lack local license texts. Windows-only wiring remains target-uncompiled because the local Rust sysroot has only macOS. No tests or GUI were run.
- Committed and pushed as `ff96742c498006c5f0864260af166885912dd12d`; `HEAD` matches `origin/main` and the worktree is clean. Overall migration remains in progress.

## 2026-11-13 Windows Activation UI
- Added the activation-status Material page with asynchronous reads, manual refresh, Windows Settings shortcut, explicit installed-license attempt confirmation, the extra lawful-organization confirmation for KMS/GVLK, cancellation, status refresh after attempts, and masked process output through the existing integration service. Generic operation results enter Automation history; the page participates in app-wide maintenance locks.
- Targeted formatter, diff check, locked offline macOS check, release build, and v31 bundle plists/deep strict signature/x86_64 binary checks passed. Windows-specific adapter/wiring was not target-compiled because this host only has the macOS Rust standard library. No tests or GUI were run. The bundle is local-preview-only due to 46 missing Cargo license files.
- Committed and pushed as `0c3c05daedd4f9d4c802083cc902b37db5b07b32`; `HEAD` matches `origin/main` and the worktree is clean. Continue with remaining Windows system-maintenance pages, then re-audit Android and platform-specific legacy paths. Full Rust/UI parity remains in progress.

## 2026-11-13 Windows Kudu Service Manager UI
- Migrated Windows service inventory and recovery workflows into a unified Material System page. Preserved async inventory/recovery reads, search and safety/category/status filters, recommended and visible selection, validated batch start-type changes, recovery-state confirmation, deletion confirmation, and service detail/dependency display. Changes continue through the existing provider and encrypted recovery journal; scan truncation remains a hard write block. Automation history stores generic operation outcomes without service names/provider errors.
- Targeted formatter, `git diff --check`, locked offline macOS check, release build, and v33 bundle plists/deep strict signature/x86_64 checks passed. Windows-only provider construction and route wiring remain uncompiled due to the missing Windows standard library target; no tests or GUI were run. The bundle is local-preview-only due to 46 missing Cargo license texts.
- Independently reviewed the staged migration and committed/pushed as `2190281a990cebf9f4914a52981f206e6055264a`; `HEAD` matches `origin/main` and the worktree is clean. Overall Rust/UI parity remains in progress; continue with remaining driver, recovery, debloat, Android, and platform integration gaps.


## 2026-11-13 Windows Kudu Recovery Center
- Migrated paged recovery records and sealed registry backup inventory into the unified Material System page; preserved unreadable-record handling, explicit delete/restore confirmations, conflict-safe restore, sealed backup validation/admin gating, pre-restore snapshot, reveal/open-folder, and atomic JSON export. Recovery events use privacy-minimized Automation history and participate in app-wide maintenance locks. Game Mode recovery remains on its migrated Automation page.
- `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v34 plist/deep signature/x86_64 binary verification passed. Windows route/provider wiring remains uncompiled because the local sysroot lacks the Windows target; no tests or GUI were run. Next feature: Windows Kudu driver manager.
- Committed and pushed Kudu Recovery Center as `6c66a737`; `main` is synchronized with `origin/main` before beginning the driver-manager slice.

## 2026-11-13 Windows Kudu Driver Manager
- Migrated the existing driver inventory, Windows Update, stale-package cleanup, rollback restore, and package export flows into a shared Material System page. Inventory and rollback reads run asynchronously; Windows Update checks are explicit and post-action refreshes remain local. Unknown device binding remains distinct from no-device-record; provider rechecks inventory and active bindings before cleanup and exports rollback packages before deleting.
- Export and mutating actions show exact package confirmations; exports cap at 500 items, support cancellation, and report per-package results. Recovery output remains visible across all tabs, failed restores keep the backup available, and Automation history omits paths/package names. Added the page to app-level operation locks.
- Review caught and fixed hidden operation results, false removal of failed restore backups, and post-action Windows Update scans. `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v37 app plists/deep strict signature/x86_64 binary verification passed. The bundle is local-preview-only because 46 Cargo dependency license files are missing. Windows provider wiring remains target-uncompiled; no tests or GUI were run.
- Committed and pushed as `d26d8fd547cc9abc29e36ac2080f98595704229a`; `HEAD` matches `origin/main`. An unrelated pre-existing edit to `security_ui.rs` remains outside the commit. Continue with Win11 Debloat and the remaining platform/runtime audit.

## 2026-11-13 Windows Kudu Debloater
- Migrated Kudu's fixed-catalog AppX removal workflow to the unified Material System page with category/search filters, capped multi-select, virtualized rows, explicit current-user and provisioned-package confirmations, cancellation, per-item results, Kudu scan history, and privacy-minimized Automation history.
- Review fixed the scan empty-state behavior. `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build and v39 local-preview bundle validation passed. Windows-only route/provider wiring remains uncompiled because the local Rust sysroot lacks Windows; 46 dependency license texts are missing from the package input. No tests or GUI were run.
- Committed and pushed as `49af668bab631ec4dbf0845f62afa88598ad0f65`; `HEAD` and `origin/main` match. The pre-existing edit to `runtimes/app-unified/src/features/security/security_ui.rs` remains unstaged and excluded. Next: unified Win11 Debloat profile editor, registry preview, and subsequent backup/app/restore workflows.

## 2026-11-13 Win11 Debloat migration discovery
- The legacy Rust/egui app-ui already contains a complete Win11 Debloat workflow, while unified Material UI currently exposes only the separate Kudu AppX debloater. Existing Rust core provides validated profile/config parsing, category summaries, app selections, and registry-operation preview; the Windows platform crate provides catalog loading, apply, backup, restore, and related operations.
- Treat this as a staged UI migration. Begin with profile editing, config transfer, and read-only registry preview; then move mutation and recovery workflows before removing legacy UI/runtime paths. Keep upstream PowerShell/XAML resources and notices until functional parity is independently verified.

## 2026-11-13 Win11 Debloat unified profile editor
- Added a shared unified Material panel and Windows-only route/provider for Win11 Debloat: asynchronous catalog/profile load, category/group-aware feature editing, app search/defaults/presets with complete alias selection, deployment scope/restore-point profile fields, save-to-last-used, category-selective import/export, and read-only registry preview. The resource/provider contract now lives in app-core, so the panel compiles on macOS/Linux while the Windows catalog implementation and route stay platform-selected. Editing is disabled during async save/import/preview to prevent stale results; profile file I/O is bounded and validates file type/extension.
- Review corrected retry-after-load-error looping, empty app-selection handling, mutual-exclusion option rendering, alias expansion in presets, oversized binary preview display, and an async profile-edit race. This remains a first UI slice: live system-state detection, registry apply/backups/restores, app removal, Store/Edge/optional-feature/Start Menu actions remain open, as do legacy PowerShell/XAML resource retirement.
- `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check` (including the shared panel), release build, v43 package script, both bundle Info.plists, deep strict code signature, and x86_64 Mach-O checks passed. No Windows target is installed, so the Windows catalog adapter/route are not target-compiled or run. An earlier temporary forced host attempt failed in the Windows-only provider crate; all temporary manifest/cfg edits were reverted. The package is local-preview-only because 46 Cargo license files are missing. No tests or GUI were run.
- Committed and pushed this slice as `84263ceec49221704df6ea962f43cdc7300c43ab`; `HEAD` matches `origin/main`. The unrelated pre-existing `security_ui.rs` edit remains unstaged. Next migrate Win11 Debloat live-state detection and protected backup/apply/restore workflows.

## 2026-11-13 Win11 Debloat live system state
- Added a shared core state snapshot and provider contract; Windows provider reads registry-backed FeatureIds individually and retains independent special-probe results for Widgets, Store suggestions, Sandbox, and WSL. Each read has `Applied`/`NotApplied`/`Unknown` status so one failed query does not erase other results.
- Unified page now offers explicit asynchronous CurrentUser inspection with per-feature status/error details and a draft-only “Use known states” action. Unknown results and inconsistent/unknown option groups preserve the current profile; reconciliation invalidates the registry preview and does not persist until the user clicks Save.
- Independent review confirmed no registry writes or automatic profile persistence are introduced in this slice. `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check` including the shared panel, release build, v44 bundle plist/signature checks, and x86_64 main/helper executable checks pass. Windows provider/route remain uncompiled due missing Windows target; 46 dependency license texts are unavailable, so the package is local-preview-only. No tests or GUI were run.
- Next: migrate Win11 Debloat app removal and Store/optional-feature/Edge/Start Menu workflows; preserve the unrelated pre-existing `security_ui.rs` modification.

## 2026-11-13 Win11 Debloat protected registry workflow
- Unified Material page now creates and manages local registry backups, validates backup structure and feature allowlists, displays bounded restore diffs, requires separate Apply/Restore/delete confirmations, and rechecks restore differences immediately before writes. Apply requires a current-user backup with a feature set matching the displayed preview and delegates rollback capture, registry application, restore points, telemetry-task handling, and optional Explorer restart to the existing Windows provider.
- Profile edits invalidate the matching apply backup; Apply/Restore clear the system-state snapshot. Sensitive backup paths are not recorded in Automation history, while mutation outcomes are.
- `rustfmt --check` on the changed Rust feature modules, `git diff --check`, locked offline macOS `cargo check`, release build, and v46 bundle checks passed. Windows-only UI/provider paths remain uncompiled because this host has no Windows standard library target; the package is local-preview-only with 46 missing Cargo license texts. No tests or GUI were run.
- Independent review complete. Committed and pushed as `01de8db7e9adf40a3882b49644b545ae13091006`; `HEAD` matches `origin/main`. The unrelated `security_ui.rs` modification remains unstaged and excluded.
- Next: migrate Win11 Debloat application removal and then the Store, optional-feature, Edge, and Start Menu workflows.

## 2026-11-13 Win11 Debloat selected application removal
- Migrated selected AppX and WinGet removal into the unified Material Applications section using the existing Windows providers. The removal set derives from the validated profile, including gaming/HP feature-forced IDs; the app list mirrors these forced selections and locks section/list edits while removal runs. Search, presets, select-visible, clear-visible, exact confirmation, scope warnings, stop-later requests, per-ID outcomes, and count-only Automation history are wired.
- Review found and fixed two parity/safety gaps before validation: profile/scope edits now clear stale app-removal confirmations/results, and feature-forced app IDs now render checked and disabled. A launched AppX/WinGet uninstaller remains potentially non-interruptible; the UI states this. Live installed-app filtering and specialized Store/Widgets/optional-feature/Edge/Start Menu actions remain backlog items.
- `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS cargo check, release build, and v48 `.app` packaging passed. Both bundle plists and code signature passed package validation. The bundle is local-preview-only because 46 Cargo license texts are missing. No Windows target is installed, so the new `cfg(windows)` module was not type-compiled/run; no tests, app removals, or GUI were run.
- Independent review excluded the pre-existing `security_ui.rs` edit. Committed and pushed as `f25f18585c03c1a8630764b54683b20eb09daa0a`; remote `origin/main` matches. The unrelated `security_ui.rs` modification remains unstaged.
- Next: migrate Store/Widgets, optional-feature, forced Edge, and Start Menu actions.

## 2026-11-13 Win11 Debloat installed-app filter
- Added an async current-user inventory query using the existing AppX package-name and WinGet ID providers, then reused the core catalog matcher to filter visible application rows. The filter initializes when the Applications section is first opened, can be toggled/refreshed, and is explicit that inventory uses the current user regardless of removal scope. Missing WinGet falls back to AppX-only with a warning; query failures disable filtering and display the full catalog.
- Search/installed filtering never alters profile selections. Selected rows hidden by either filter are counted and remain part of the removal action. Inventory work participates in the Win11 Debloat busy state; no extra history or persisted inventory was introduced.
- `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS cargo check, release build, and v49 `.app` packaging passed. Both plists, deep strict signature, and x86_64 main/helper Mach-O checks passed. The package is local-preview-only due to 46 missing Cargo license texts. Windows target std is absent, so the new `cfg(windows)` integration remains uncompiled and unrun; no tests, inventory query, or GUI were run.
- Independent review completed; commit/push status pending. Next migrate Store/Widgets, optional-feature, forced Edge, and Start Menu actions, then continue the full platform/runtime audit.
## 2026-11-13 Win11 Debloat Store ACL
- Added asynchronous restore-state inspection and explicit apply/restore controls to the unified Material page using the existing Windows Rust ACL provider. Apply requires the selected profile feature and exact confirmation; restore requires a validated existing backup and its own exact confirmation. The provider preserves original DACL state and detects external changes before restore.
- Corrected the app-wide software busy check so the Win11 Debloat panel excludes its own activity while all other software pages still respect the panel lock; this keeps the app-removal stop action available during work.
- v50 release build and package, Info.plists, deep strict signature, and x86_64 main/helper binaries validated. Locked offline macOS cargo check and targeted formatter/whitespace checks passed. Windows target compilation/runtime, tests, ACL mutation, and GUI were not run; package is local-preview-only due to 46 missing dependency license texts.
- Committed and pushed as `be7e74c3`; remote `main` matches. The unrelated `security_ui.rs` change remains excluded. Next: Widgets, DISM optional feature, forced Edge, and Start Menu.

## 2026-11-13 Win11 Debloat Widgets
- Connected the unified Material page to the existing current-user Widgets AppX removal provider. The standalone action requires `DisableWidgets` plus explicit consent and its confirmation phrase; it supports cancellation between requests, per-package outcomes, and count-only Automation history.
- Profile changes invalidate confirmation and old results. An attempted package action clears the live state snapshot. The UI states that registry backups cannot restore removed packages and that an active Windows package action may finish after stop.
- Shared macOS cargo check, targeted `rustfmt --check`, `git diff --check`, release build, v51 packaging, both Info.plists, deep strict signature, and x86_64 main/helper binary checks passed. Windows target compilation/runtime, tests, actual package removal, and GUI validation are unavailable in this host environment.
- Committed and pushed as `ea828659`; remote `main` matches. The unrelated `security_ui.rs` change remains excluded.

## 2026-11-13 Win11 Debloat DISM optional features
- Added the Windows Sandbox/WSL control flow to the unified Material page using the existing Windows-only `app-integration` provider. Enable requires the matching profile feature; enable/disable have distinct confirmations. The page exposes async status, per-step result and reboot state, plus the partial-apply/no-rollback warning; Automation stores counts only.
- Targeted format/whitespace checks and locked offline macOS shared cargo check passed. A temporary attempt to compile the UI module unconditionally exposed that `app-integration` is a Windows-only dependency; Windows cfg boundaries were restored. The Windows UI/provider wiring remains uncompiled here.
- Release build and v52 package passed both Info.plist checks, deep strict signature, and x86_64 main/helper binary validation. The app bundle is local-preview-only because 46 Cargo license texts are missing. No Windows target build/runtime, tests, DISM operation or GUI check was run.
- Committed and pushed as `442702a1`; remote `main` matches. The unrelated `security_ui.rs` change remains excluded.
- 2026-11-13: Win11 Debloat Edge force-removal workflow is connected to the unified Material page. Targeted format/whitespace checks, locked offline macOS cargo check, release build, and v53 package validation passed. Windows cfg code is not target-compiled or run on this host. Next migrate Start Menu.
- 2026-11-13: Win11 Debloat Start Menu workflow is connected to the unified Material page. Current-user/all-profile clear, replace and restore actions reuse the existing Windows provider; scope-specific confirmations, profile feature gates, the .bin file picker, provider backups, and count-only Automation history are retained. Targeted formatting/whitespace, shared macOS cargo check and release build passed; Windows cfg code remains uncompiled here. v56 package/Info.plist/signature/binary validation passed. Next: continue the project-wide legacy-runtime parity audit.


## 2026-11-13 Windows invalid shortcut panel
- Migrated the former `app-ui` invalid `.lnk` cleanup panel into the unified Windows Material Cleanup tab. The page lists local fixed/removable volumes, runs an async cancellable scan, supports selection and Explorer reveal, and keeps full candidate identity revalidation, administrator check, exact confirmation, and reversible quarantine before moving files. Automation history contains generic action/count summaries only.
- `rustfmt --check`, `git diff --check`, locked offline host `cargo check`, release build, v57 `.app` metadata/signature checks, and main/helper x86_64 Mach-O checks passed. The host has no Windows Rust standard library target; Windows-only changes remain uncompiled and unrun. No tests, quarantine operation, or GUI verification were performed. Package is local-preview-only because 46 Cargo dependency license texts are missing.
- Review confirmed the shared cleanup busy lock still allows this panel's own scan cancellation while excluding it from other-operation checks. Existing unrelated `security_ui.rs` edits remain unstaged.


## 2026-11-13 Windows network cleanup panel
- Migrated the Windows Kudu network cleanup panel into unified Material Cleanup. It asynchronously scans DNS/ARP caches, saved Wi-Fi profiles, and network-history candidates; shows DNS configuration read-only; requires explicit checkbox consent to clean; refreshes after successful changes; and runs the fixed Google/Cloudflare TCP 53 connectivity probe without issuing DNS queries or changing settings. Scan/cleanup/benchmark history stores generic counts only, excluding SSIDs, network labels, and DNS addresses. The module is shared-compiled on macOS; its Windows provider construction and route remain target-gated.
- `rustfmt --check`, `git diff --check`, locked offline macOS cargo check, release build, and v58 app metadata/signature/x86_64 main/helper checks passed. No tests, network mutations, or GUI were run. Windows std target is unavailable, and the package remains local-preview-only with 46 missing Cargo license texts.
- Independent review cleared stale scan targets when scans/cleanup begin and confirmed the cross-feature busy lock blocks concurrent maintenance. The Windows Kudu registry-cleaner UI has since migrated into unified Material Cleanup, reusing the provider's scan-time repair eligibility and verified backup/recovery stores; cancellation and incomplete-result paths require a rescan.
- Registry-cleaner slice validation: targeted module `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v60 packaging, both Info.plists, deep strict signature, and x86_64 main/helper checks passed. No tests, registry operations, or GUI were run. Windows target compilation/runtime remain unverified; macOS cannot validate the Windows-only crate. Package is local-preview-only because 46 Cargo license files are missing.
- Migrated the Windows Kudu disk analyzer panel into the unified Material Cleanup page. It reuses the bounded read-only provider and supports fixed-drive selection, cancellable folder analysis, treemap drill-down, and file-type aggregation. Added loading/progress cards and mutual exclusion with maintenance tasks.
- Disk-analyzer validation: targeted `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v61 packaging, Info.plists, deep strict signature, and x86_64 main/helper checks passed. No tests, disk scan, or GUI were run. Windows target compilation/runtime remain unverified; 46 Cargo dependency license files are missing, so the bundle is local-preview-only.
- Migrated the Windows Kudu SSD/NVMe TRIM panel into unified Material Cleanup. The page reads drive/media/BitLocker/TRIM state asynchronously, filters recommendations, requires explicit confirmation, and relies on the provider to revalidate fixed SSD eligibility, administrator rights, and the 24-hour cooldown before each operation. Per-volume progress/results and logs remain available; overlapping maintenance work is blocked.
- Independent review hardened confirmation state and incomplete provider-result handling. Targeted rustfmt, `git diff --check`, locked offline macOS check, release build, v62 package Info.plists, deep strict signature, and x86_64 main/helper checks passed. Windows-only provider wiring, actual TRIM, GUI and tests remain unverified; 46 missing dependency license files make the package local-preview-only.
- Migrated Windows Kudu Downloads review into unified Material Cleanup. Preserved bounded async scan/cancel, filename/type/age filtering, sorting/paging, location reveal, exact phrase confirmation, and provider-side scan/file identity revalidation before same-volume staging and Recycle Bin. Automation history records generic counts only. Independent review clears trash confirmation before execution and requires reconfirmation after failure; it also added visible worker loading states.
- Targeted `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS check, release build, v63 package Info.plists, deep strict signature, and x86_64 main/helper checks passed. Windows provider/UI path, actual Recycle Bin operations, GUI and tests remain unverified; 46 missing crate license texts limit the app bundle to local preview.
- Migrated Windows Kudu storage history into unified Material Cleanup. Preserved bounded capture and cancellation, app-running idle/AC daily capture, alerts, comparison, folder reveal, JSON export, and confirmed deletion. Automation history stores only generic action/status/count data; independent review fixed the initial lazy-load case during daily capture and locks snapshot selectors while comparison runs.
- Storage-history validation: targeted `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check`, release build, and v67 bundle plist/deep-signature/x86_64 main/helper checks passed. Windows provider routing is not target-compiled or run here; no tests, storage operation, or GUI validation. Bundle remains local-preview-only due to 46 missing Cargo license files.
- Migrated the Windows Kudu file shredder into unified Material Cleanup using the existing provider. Preserved bounded file/folder scans, path review, exact double confirmation, cancellable random/zero overwrite, identity-checked removal, media limitations, and path-free count-only Automation records; capped displayed error details at 100.
- File-shredder validation: targeted Rust formatting, `git diff --check`, locked offline macOS `cargo check`, release build, and v68 bundle plist/deep-signature/x86_64 main/helper checks passed. Windows provider wiring remains uncompiled/unrun; no tests, shred operation, or GUI validation. Bundle is local-preview-only because 46 Cargo dependency licenses are missing.
- Continue the repository-wide parity audit across remaining Kudu/AntiDefender, macOS/Linux, Swift, C#, and PowerShell functionality; do not treat the Rust migration as complete.

## 2026-11-13 Rust archive chooser entry points
- The unified Material Archives page now opens a cross-platform native file dialog for an archive and immediately starts its existing asynchronous preview. Compression selection accepts one file or one directory; cancel preserves the old path, while a new selection clears stale preview/results/confirmation.
- Targeted formatter, whitespace check, locked offline macOS cargo check, release build, and v69 app package/plist/signature/x86_64 validation passed. No tests, GUI, chooser, archive operation, or Windows/Linux target validation was performed. The bundle remains local-preview-only due to 46 missing Cargo license texts.
- Independent review found no new stale-state or pending-operation issue in the chooser flow; it confirmed existing manual path input and archive confirmation behavior remain intact. Remaining gaps in this feature include multiple compression inputs, save-panel destination selection, selecting an extraction parent, macOS default-handler registration, and opening documents passed by Finder. Continue the whole-project parity audit.

## 2026-11-13 Rust archive multi-input and destination migration
- Compression can now accumulate file and folder selections across dialogs (maximum 256), removes nested selections covered by a selected folder, rejects duplicate archive entry names, and preserves the 100 GiB/100,000-entry bounds. The user can choose a save-panel destination; extension completion, canonical output parent checks and create-new writes prevent overwrites.
- Extraction can choose a parent folder, then derives a stable basename and chooses an unused numbered output directory. Before extraction it rescans archive entries and verifies the canonical parent and unused destination; repeated parent changes do not accumulate numeric suffixes.
- Targeted formatter, whitespace check, locked offline macOS cargo check, release build, and v71 app plist/signature/x86_64 checks passed. No tests, GUI, file dialogs, archive operations, or Windows/Linux builds/runs were performed. The app package is local-preview-only due to 46 missing Cargo license files.
- Independent review confirmed nested-root deduplication, filename collision refusal, output-extension handling, no-overwrite creation, stale-preview clearing and locking during background work, cancellation preservation, and stable extraction folder names. macOS default-handler registration, Finder file-open delivery, and unsupported archive codecs remain; continue the broader Swift/C#/PowerShell/Android and platform parity audit.


## 2026-11-13 Windows Kudu uninstall leftovers
- Ported the old `app-ui` uninstall-leftovers panel into unified Material Cleanup with entry-triggered asynchronous scanning, candidate selection, path review and confirmation, loading state, and mutually exclusive scan/cleanup operations. The same `WindowsKuduLeftoversScanner` instance backs scanner and cleaner traits so the provider session remains intact; provider-side session/path/file identity checks and Recycle Bin behavior are reused.
- Independent review checked all cleanup-tab description/control/content matches, entry lifecycle, operation exclusion, confirmation gating, stale scan handling, and the original provider contract. Targeted rustfmt, `git diff --check`, and locked offline macOS cargo check passed. Windows target compilation/runtime, tests, actual scanning/recycling, and GUI behavior were not validated.
- Updated the migration demand and logger, created commit `653b8ecc87fd7b99e251e1e5a6fb58b9efa99fcc`, pushed it, and verified `origin/main` matches. Existing `security_ui.rs` user changes remain unstaged.
- Whole-repository audit found remaining old Rust UI areas including CCleaner rule estimate/cache migration/download organizer/softlinks/space usage, Android device/help, Kudu dashboard/quarantine, and supporting settings/log panels. Next slice: migrate the bounded, read-only CCleaner rule-size estimator.


## 2026-11-13 C Cleaner Plus rule-size estimator
- Added safe Windows provider loading of the persisted custom rule pack; the reader requires an absolute LOCALAPPDATA path, a regular non-reparse file, the existing 4 MiB pack limit, and the shared Rust parser. Existing built-in rule state remains loaded by the provider.
- Ported the read-only estimate panel into unified Material Cleanup with automatic enabled-rule estimate on entry, full-set estimate, cancellation, progress, bounded results, loading state, and host operation exclusion.
- Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check` passed. The host has no Windows Rust target, so Windows provider/export and route were not target-compiled or run; no tests, rule scan, or GUI validation.
- Commit `4b94b86f0f66fd639ffe453b4351739fa3eff5ba` pushed to `origin/main` and verified. Existing `security_ui.rs` user change remains unstaged.
- Next: audit and port the read-only portion of CCleaner disk-space candidate scanning, then preserve its confirmation-gated cleanup modes.


## 2026-11-13 C Cleaner Plus disk-space analysis
- Ported the existing Windows disk-space panel into unified Material Cleanup. It scans local drives or a chosen directory with a minimum-size filter, shows bounded results and progress, supports reveal/selection, and preserves separate typed confirmations for Recycle Bin moves and permanent deletion. Provider reuses scan-session and FileIdentity checks; permanent deletion is handle-based and partial outcomes trigger a fresh scan.
- Review locked candidate/settings edits while the confirmation is visible, discards stale scan candidates after uncertain deletion errors, and resets entry state when leaving the main Cleanup page so returning refreshes the scan.
- Targeted rustfmt, `git diff --check`, and locked offline macOS cargo check passed. Windows-only route/provider were not target-compiled or run because this host lacks a Windows Rust target; no tests, actual scanning/deletion, or GUI validation.
- Commit `dc5353157045644f26f4f0ecc775a623e0478e00` pushed to `origin/main` and verified. Existing `security_ui.rs` user change remains unstaged.
- Next audit slice: C Cleaner Plus download organizer, then continue the remaining legacy UI/runtime inventory.


## 2026-11-13 C Cleaner Plus download organizer
- Ported the old Rust panel into unified Material Cleanup with a Material card, asynchronous scan/delete/reveal progress, category and size/age filters, sorting, search, pagination, selection, and separate exact confirmations for Recycle Bin versus permanent deletion. The existing Windows provider continues to enforce scan-session and file-identity validation. Entry scans are restricted to existing local download directories.
- Automation history records generic mode/count/status data only. If delete returns an error or the worker disconnects, stale candidates and confirmation are cleared and a fresh scan starts.
- Targeted formatting/whitespace checks and locked offline macOS `cargo check` passed. Temporarily compiling the platform-neutral panel module on macOS also completed type checking; Windows standard-library support is absent, so the Windows provider route was not target-built or run. No tests, file operations, or GUI verification.
- Independently reviewed the selected candidate lock, confirmation phrase binding, worker lifecycle, stale-result invalidation, history privacy, and host operation exclusion. Committed and pushed as `eb4fcda26313adfbb6492a072bbeb89d8ff080ef`. The unrelated pre-existing `security_ui.rs` edit remains unstaged.
- Next: port the C Cleaner Plus soft-link workflow and connect the related cache-migration panel.

## 2026-11-13 C Cleaner Plus soft-link workflow
- Migrated the old `app-ui` soft-link form into unified Material Cleanup: drive recommendations, manual file/folder/target selection, local-only automatic entry analysis, space/permission/journal analysis, resumable migration, progress/cancellation, migration history, and explicitly confirmed undo. The existing core contract and Windows provider remain responsible for validation and file operations; Automation records only generic status/mode/count details.
- Independent review corrected entry history loading when analysis is busy, prevented manual analysis from inheriting the automatic-entry restriction, invalidated stale undo/analysis state on prefill, and made worker disconnection observable by using a per-operation channel. A migration/undo worker disconnect now invalidates confirmation and refreshes history.
- `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6`, and a temporary shared-panel macOS type check all pass. The forced host check restored the original Windows cfg immediately after checking. The system exposes Windows target names, but its Rust standard library targets are absent; Windows provider/route were not Windows-target compiled or run. No tests, migration/undo actions, or GUI were run.
- Updated the existing Rust migration demand and logger. Commit `cc9193284a45d1abc4de0866ef8eec80afd06ae2` was pushed to `origin/main` and verified. The unrelated `security_ui.rs` modification remains excluded. Next: migrate the C Cleaner Plus cache-migration page and its handoff into this soft-link panel.

## 2026-11-13 C Cleaner Plus cache migration
- Added the unified Material cache migration page and connected it to Cleanup navigation. It reuses the existing Windows cache provider and the same shared soft-link provider as the standalone soft-link panel; one-item setup pre-fills the matching mirror destination parent.
- Preserved category/minimum-size selection, scan state, candidate review/location, exact batch phrase, cancellation/progress/per-item outcomes, stale-state invalidation, and path-free Automation summaries.
- Targeted formatter/whitespace checks, locked offline macOS cargo check, and temporary host type-check of the shared panel passed. Windows-only provider and route were not target-compiled/run; no tests, filesystem scans/migrations, or GUI verification. Commit `66efa3f1bb91687ec92f84f3d5d41f52abd9e7df` was pushed and verified. Existing `security_ui.rs` user modification remains unstaged.

## 2026-11-13 Android help page
- Migrated local Android help and settings-prompt presentation into the shared Material main navigation. The page preserves help rendering, manual USB-debugging connection instructions, explicit clipboard copy, and the user-initiated issue-template link; it does not call ADB or mutate a device.
- Rust 2021 targeted formatter, whitespace check, and locked offline macOS `cargo check` passed. No release build, GUI/device validation, or tests. Next: migrate the Windows Kudu malware quarantine workflow while retaining the shared scanner/action provider authorization ledger, then continue Android device and whole-project parity work.

## 2026-11-13 Windows Kudu malware protection
- Migrated the existing scan/quarantine/allowlist panel into unified Security Material UI. Windows scanner and actions share the same `WindowsMalwareActionProvider` so scan findings remain bound to the process-local digest ledger. Preserved manual YARA update, cancellation/progress, explicit phrases, provider validation, and path-free Automation summaries.
- Targeted `rustfmt --edition 2021 --check`, `git diff --check`, and `cargo check --locked --offline -p app-unified --jobs 6` passed. Only the macOS Rust std target is installed, so Windows composition and route were not target-compiled/run. No tests, security operations, release build, or GUI were performed. Review confirms Kudu scan coverage remains explicitly partial and old `app-ui` is retained pending full parity.
- Next: migrate Android device workflows, then continue Kudu dashboard and legacy runtime parity audit.

## 2026-11-13 Android ADB discovery and device list
- Made `app-integration` portable by target-gating Windows-only modules/dependencies, keeping Windows process logs conditional, and using shared streaming SHA-256 verification. Added host-specific ADB names and SDK paths for Windows/macOS/Linux.
- Added unified Material Android Devices navigation with async candidate validation/loading, explicit ADB candidate selection and async read-only device list. Serial-bearing objects are reduced to at most 256 short model/state rows before transfer to UI; paths/errors are not shown and no phone writes occur.
- `cargo check --locked --offline -p app-unified --jobs 6` passed. An initial `--locked` attempt correctly refused changed package dependency metadata; regenerated `Cargo.lock` offline, then locked check passed. No tests, GUI, ADB/device access, Windows/Linux target check or release build.
- Independent review found and fixed a stale-candidate fallback: device listing now revalidates and executes only the exact selected ADB path. Rechecked bounded serial-free UI projection, hidden paths/diagnostics, Windows-only process-log retention, and platform-specific managed-copy checks.
- Targeted rustfmt and `git diff --check` passed after the review fix; final locked offline app-unified cargo check passed with only expected Android rollback helper dead-code warnings. Commit `be752451f3ae1af98e1152a1478c4c56244fb976` was pushed to `origin/main` and verified. Existing `security_ui.rs` edit remains unstaged.

## 2026-11-13 Android read-only device status
- Extended the unified Android page with explicit selection of an authorized device and a cancellable, asynchronous status check using `AndroidDiagnosticsProvider`. It reports bounded device properties, lock/developer/charging state and local recipe/build match; no recipe, cleanup or device write is invoked.
- Added `AndroidAdbProvider::new_with_explicit_path`; session commands revalidate and stay pinned to the selected ADB binary. The device list is re-read before the check and must still contain the selected serial in ready state. UI selection changes invalidate stale summaries; serial remains non-displayed in process memory only, with no disk/log/history output.
- Review tightened page lifetime: navigation away cancels pending candidate/device/status work and clears candidate paths, device serials and result summaries. Candidate discovery now accepts a cancellation token and stops its current ADB version probe.
- First compile found a unit/egui `Response` match-arm mismatch; rendered the error arm in a block and reran `cargo check --locked --offline -p app-unified --jobs 6` successfully. Targeted Rustfmt and `git diff --check` pass. No tests, GUI, ADB/device access, release build, Windows/Linux target check.
- Independently reviewed the navigation lifecycle, shared sampler reuse, explicit Defender refresh, system-disk resolution per OS, invalid capacity handling, and loading/error states. Commit `1e1792c591e4b3d3f516118950ac10002ae71a84` was pushed to `origin/main` and verified; the unrelated `security_ui.rs` modification remains unstaged.

## 2026-11-13 Kudu dashboard resource summary
- Added a Kudu dashboard view beside System Overview in the unified Material workspace. It reuses the shared Rust monitoring snapshot for CPU, memory and system-disk usage, uses Windows `SystemDrive` or the Unix root mount to choose the system disk, and reuses the existing Defender status worker. First-load resource and protection states show loading; the page remains read-only.
- Added persisted theme and language preferences to the app shell: system/light/dark, simplified Chinese/traditional Chinese/English. egui's native system theme preference selects between separately configured Material palettes; the left navigation uses explicit left alignment. Top bar, navigation, and dashboard strings use the locale dictionary; other feature pages remain to be localized.
- Active threat count is not exposed by the shared Defender provider; startup-attention and lifetime-cleanup counters remain disconnected. The dashboard currently shows the OS family but not its detailed version. The legacy dashboard's available-update count was not populated by its collector, so it remains omitted.
- Targeted Rust formatting for `app-material`, user preferences and dashboard modules, `git diff --check`, and `cargo check --locked --offline -p app-unified --jobs 6` passed. Check output includes existing Android recovery-path dead-code warnings and the `block 0.1.6` future-incompatibility warning. Whole-workspace `cargo fmt --all --check` reports pre-existing formatting differences in unrelated files, which were left untouched. No tests, GUI, preference-file interaction, system-theme transition, Windows/Linux target build, or runtime sampling were performed.
- Commit `17ebc979a83a95ae93e4f654d15930efc24b82a6` was pushed to `origin/main` and verified; only the unrelated `security_ui.rs` worktree edit remains.
- Next: continue three-language localization across feature pages, connect shared startup/history counters, then continue the Android and whole-repository legacy-runtime parity audit. The existing `security_ui.rs` user edit remains excluded from this task.

## 2026-11-13 Android device page localization
- Added three-locale labels for ADB candidate sources/states, device connection states, read-only status fields, loading indicators, and generic errors. The page now reads the saved UI language directly; serial/path lifecycle and device operations are unchanged.
- The extended Android help prose and copied prompt remain Chinese-language resources and are still outstanding.
- Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, ADB/device access, GUI, or Windows/Linux target builds were run.
- Commit `63ab88eb520b4f3bd788413b401d2dca66b5cbec` was pushed to `origin/main` and verified. The unrelated `security_ui.rs` worktree edit remains excluded.

# 2026-11-14 BeagleX desktop performance overlay
- Added a three-language Monitoring toggle persisted in the shared UI preferences. Missing Rust overlay preference values import the prior macOS `BeagleX.desktopOverlayEnabled` value and save it into the Rust preference store.
- Added the 300×78 transparent egui viewport with CPU/RAM and aggregate download/upload display; unavailable rates remain `--`. The overlay keeps the shared five-second metrics refresh active while enabled.
- macOS uses `objc2-app-kit` 0.3.2 to set nonactivating borderless, floating, all-Spaces, stationary, ignore-cycle, click-through, and main-visible-frame positioning after the egui viewport appears. Windows/Linux use the common viewport; Wayland programmatic position is unsupported by the API.
- Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check` passed. Local sysroot only includes macOS; no tests, GUI/runtime, legacy UserDefaults import, Windows/Linux target, or Spaces behavior were run.

# 2026-11-14 BeagleX smart process suggestions
- Added up to five current-user non-self processes with known uptime >= 1 hour, memory >= 400 MiB, and finite CPU usage in [0%, 2%), sorted by memory from the full process snapshot.
- The card is advisory and three-language localized. Stop selections reuse the shared confirmation and provider identity/ownership rechecks; no automatic termination was added. The existing 24-hour history stays in Automation.
- Targeted formatting, whitespace check, and locked offline macOS `cargo check` passed. No tests, live candidates, process termination, GUI, or Windows/Linux targets were exercised.

# 2026-11-14 Monitoring system information
- Added the legacy Swift system information card to the unified Rust Material Monitoring page. The snapshot includes macOS model identifier, shared operating-system version and uptime, and reuses the current processor/core fields. Labels and uptime units resolve through all three supported locales.
- Confirmed the shared shell already uses `app-material`, persisted system/light/dark choice, three-language selection, and a left-side navigation layout with `Align::Min`.
- Targeted formatting, `git diff --check`, and locked offline macOS `cargo check` passed. No tests, GUI/theme changes, real UI interaction, or Windows/Linux target validation were run. A first draft called a `Button::halign` API absent from egui 0.33; the explicit parent layout already provides left alignment, so the unsupported call was removed.

# 2026-11-14 Installed applications page localization
- Localized fixed labels, controls, loading states, update report headings, source-kind names, the application collection selector/menu/create flow, and the macOS removal-review panel for all three locales. Kept application discovery, collection persistence, update/install conditions, residual selection, and confirmation-gated Trash behavior unchanged.
- Provider diagnostics, installer output, app/collection names, versions, and paths remain verbatim. The nested macOS uninstall-history panel remains untranslated follow-up work.
- Targeted formatting, `git diff --check`, and locked offline macOS `cargo check` passed. No tests, GUI, update/uninstall operation, or Windows/Linux target validation was run.

## 2026-11-13 Android help and prompt localization
- Added Simplified Chinese, Traditional Chinese, and English Markdown resources for the Android help page and the human-guided settings prompt. The selected language now controls local guide text, connection steps, feedback labels, the displayed prompt, and the text copied after explicit user action.
- Verified all CLI code blocks are byte-for-byte identical between Simplified Chinese and English guide resources; headings, bullet counts, and prose paragraph counts match in all three guides. Traditional resource conversion also retains the exact CLI code blocks. Privacy boundaries and manual confirmation language remain present in all prompt variants.
- Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No GUI, clipboard interaction, tests, ADB/device access, or Windows/Linux target builds were performed.
# 2026-11-13 Kudu dashboard counters

- Added background startup attention scanning using existing Windows, Linux, and macOS Rust providers; incomplete/truncated scans remain unavailable.
- Reused the Windows `AppSpacePanel` Kudu history provider for lifetime item, bytes, and scan totals. Linux/macOS remain explicitly unavailable until matching history providers exist.
- Added localized activity cards and manual refresh to the unified egui dashboard.
- Validation: targeted rustfmt, `git diff --check`, and `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. No tests, release build, GUI, or other-platform build was run.
- Formatting detour: formatting all of `main.rs` introduced unrelated churn; restored that previously clean file and reapplied only this slice, leaving the preserved `security_ui.rs` user edit untouched.

## 2026-11-14 macOS uninstall history localization
- Localized the uninstall-history panel actions, loading/empty states, unknown-version fallback, stored residual category names, fixed availability/safety reasons, and typed forget/restore notices across simplified Chinese, traditional Chinese, and English.
- Preserved the restore checks and operation boundaries. Automation restore details retain the previous English format; dynamic paths, provider/system errors, and per-item restore failures remain verbatim.
- `rustfmt --edition 2021 --config skip_children=true`, `git diff --check`, and `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. Only existing Android recovery dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, GUI, history operation, release build, or Windows/Linux target validation was run.
- An initial format command on the large `main.rs` introduced unrelated formatting churn; restored the file, reapplied only the one call-site change, and left the user's `security_ui.rs` modification untouched.

## 2026-11-14 Memory Automation localization
- Localized memory pressure controls, memory/process chart titles and units, latest-reading templates, alert levels and compatible stored alert messages, empty states, purge results, and manual/automatic purge confirmation windows.
- Kept JSON alert/action records, threshold normalization, persistence, sampling cadence, purge authorization, and operation flow unchanged. Free-form action details and dynamic errors remain verbatim; Windows scheduled cleanup and game-mode subpanels are separate remaining UI work.
- Targeted rustfmt, language-key reference audit, `git diff --check`, and `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. Only existing Android recovery dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, GUI, purge operation, release build, or Windows/Linux target validation was run.

## 2026-11-14 Android upstream version check
- Extended the existing AndroidAdCleaner checker from Windows-only to Windows/macOS/Linux. Windows retains WinHTTP; macOS/Linux detect fixed curl paths and use a shell-free, HTTPS-only request with cancellation, a process timeout, and a hard 64 KiB response limit.
- Added an explicit version-check section to the unified Android Material page, using the shared theme and three-language dictionary. The UI exposes only the fixed release URL and records generic success/failure history; page exit cancels the request.
- Targeted formatting, `git diff --check`, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. Existing Android recovery dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, network request, GUI, Windows/Linux target build, release build, or runtime curl behavior was verified.

## 2026-11-14 Android current-page toggle scan
- Wired the existing bounded `AndroidDiagnosticsProvider::ui_scan` into the unified Android Material page. The worker revalidates the selected ADB path and same authorized device, supports cancellation, and clears transient toggle labels on device/page changes.
- Added three-language consent/privacy/loading/result/error copy and generic completion history with only page/toggle counts. The UI discloses that scanning scrolls the current app and leaves the phone at its stopping position; the provider still owns lock/window/container checks and never taps controls.
- Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. Existing Android recovery dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, Android connection/scan, GUI, Windows/Linux target build, or release build was run.

## 2026-11-14 Android shared backup provider
- Moved the backup store into app-android-backup; app integration now uses it on all desktop targets and exposes backup list/export/delete/open operations. The Windows platform crate preserves WindowsAndroidBackupStore as a compatibility alias for app-ui.
- Kept the Windows LocalAppData path; added macOS Application Support and Linux XDG data roots. Unix backup root/stage permissions are 0700 and newly created manifest/export files are 0600. Legacy AndroidAdCleaner backup discovery remains Windows-only. AndroidCleanupScanner is now available from shared integration.
- Validation: targeted rustfmt, git diff --check, and locked offline cargo check --locked --offline --jobs 6 -p app-unified passed on macOS. The final check emitted only existing Android recovery dead-code and block 0.1.6 future-incompatibility warnings. No tests, GUI, backup filesystem operation, Android device operation, or Windows/Linux target build was run.

## 2026-11-14 Android component status scan UI
- Added a separate AndroidCleanupPanel to the unified Android page. It revalidates the chosen ADB path and authorized device, reads only installed entries from the fixed Android-cleanad policy, and displays translated component names/kinds/states plus running and policy-eligibility status.
- The scan is read-only, cancellable, and ephemeral. UI shows a loading indicator, exposes no action selection or phone writes, and clears results on ADB/device changes and page exit.
- Validation: targeted rustfmt, git diff --check, and locked offline cargo check --locked --offline --jobs 6 -p app-unified passed on macOS. Only existing Android recovery dead-code and block 0.1.6 future-incompatibility warnings remain. No tests, GUI, ADB, device scan, or Windows/Linux target build was run.


## 2026-11-14 Android component backup UI
- Added an async Material backup panel with localized create/list/loading/cancel/error states. Creation revalidates the selected ADB path and device, then scans supported fixed-policy component states and writes the manifest under the same session lock.
- Backup listing checks at most the newest 200 local summaries and shows only manifests whose device identity verifies against the selected authorized device; UI displays at most 10 summaries. ADB/device changes and page exit cancel work and clear results. Other Android device operations are serialized while backup work runs.
- Updated the demand matrix; the remaining Android UI migration includes component apply/restore, notification channels, quick apps, and old-backup import.
- Targeted rustfmt, `git diff --check`, static audit of all 14 backup-panel localization keys across three locales, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, Android device access, or Windows/Linux target validation.


## 2026-11-14 Android component suspension UI
- Extended the fixed-policy component panel with selection restricted to validated, currently enabled components, a same-device preview, visible MSA impact/warnings, explicit confirmation, and pre-change backup/apply. The shared provider revalidates the device and states under its exclusive session lock before applying.
- The async worker supports cancellation, clears pending plans on device/page changes, and refreshes component status after the action if the task remains active. Added translated state, warning, confirmation, loading, partial-result, and error copy for all three locales.
- Targeted Rust formatting, `git diff --check`, static audit of 38 referenced component-panel localization keys, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, Android device action, or Windows/Linux target validation was run.
- Next: add same-device preview/apply from a selected manifest backup, then migrate notification-channel and quick-app workflows.


## 2026-11-14 Android same-device backup restore UI
- Added a restore-preview action only for backup summaries verified against the selected device. The worker revalidates the selected ADB binary/device, builds a fresh fixed-policy restore plan, and shows source backup plus package/network changes.
- Confirmed apply reuses `AndroidCleanupScanner.apply_plan`, which checks device identity and current state, creates a pre-restore backup under the same session lock, then restores and verifies entries; result handling refreshes current component state. All new fixed labels support the three locales.
- Targeted formatter, `git diff --check`, localization-key audit, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, device restore, or Windows/Linux target build ran.
- Next: migrate stay-awake and other supported backup records, explicitly selected legacy suspended.txt restore, then notification-channel and quick-app flows.

2026-11-14 continuation: confirmed origin/main and HEAD at d4bf7086; worktree contains only the pre-existing `security_ui.rs` user edit. Began stay-awake restore migration after tracing the existing shared provider and its Windows-only compile gate. No Android device operation has been run.

2026-11-14 stay-awake restore slice implemented and macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Targeted panel and language formatting checks pass; a formatter check that included app-integration/lib.rs reported a pre-existing reflow in a separate release-package module and one existing export-wrap style, so those unrelated lines were left unchanged. One planning tool-call draft had a JavaScript syntax error and ran no repository command; corrected on retry. Pending independent diff review and commit/push.
Independent review completed: verified same-device manifest gating, ADB/device revalidation, apply-plan revalidation, write-before backup, readback/rollback delegation, cancellation/cleanup on page/device changes, one-at-a-time device task gating, localization, and preservation of the unrelated security_ui.rs edit. Fixed stale pending-plan lock on worker disconnect; reran targeted formatter, 12-key locale audit, diff whitespace check, and locked offline cargo check successfully. No known defect remains in this slice. Ready for its isolated commit and authorized push.

2026-11-14 Windows legacy suspended.txt import slice implemented in unified Android backup/cleanup panels. macOS locked offline `cargo check --jobs 6 -p app-unified`, targeted formatter checks, whitespace validation, and 24-key locale audit passed. The Windows-only file reader is gated on the platform-specific APPDATA source path; this Mac host cannot target-compile that branch. No test, file import, GUI, or Android device operation was run.

## 2026-11-14 Android notification-channel Material panel
- Added the shared cross-platform integration reexport and a dedicated unified Android panel for metadata-only scan, case-insensitive package/name/ID filtering, unchecked-by-default bounded selection, disable/enable previews, exact confirmation, apply, and verified same-device backup restore. The backup list offers channel restore only when its verified manifest contains channel records.
- Apply and restore reuse `AndroidNotificationChannelScanner`; the existing provider retains device identity checks, channel policy checks, pre-change snapshot, safe settings-page identity and switch checks, read-back, and fail-closed unknown OEM behavior. Panel cancellation and device/page lifecycle cleanup are integrated with existing Android operation serialization.
- Added three-language labels, progress, confirmation, error, and partial-stop copy. The shared shell already supplies egui + Material styling, system/light/dark selection, and left-aligned navigation; further feature pages continue staged localization.
- Targeted formatter, locked offline macOS app-unified cargo check, and diff whitespace validation passed. No tests, GUI, Android device action, release build, or Windows/Linux target build was run. Full migration remains active.

## 2026-11-14 Android quick-app Material panel
- Added a unified panel for service status and fixed `hap://` handler recognition, ephemeral fixed-list usage counts, disable preview/apply, verified same-device restore, and Windows-only legacy JSON import. The existing provider still owns exact setting validation, device binding, pre-change backup, readback verification, and the fixed force-stop behavior.
- Exposed the existing quick-app integration provider on non-Windows desktop targets, added typed legacy backup reading to the integration backup wrapper, and gated device operations across quick-app, component, channel, backup, and stay-awake panels. Completed apply attempts reload the verified backup list.
- Added 47 referenced quick-app UI/error localization keys across simplified Chinese, traditional Chinese, and English; updated the existing Android demand table and added a feature migration logger.
- Targeted rustfmt and `git diff --check` pass. Localization audit reports 47 references, all translated once in three languages. Locked offline macOS `cargo check --jobs 6 -p app-unified` passes; only existing recovery helper dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, Android device operation, Windows/Linux target build, or release packaging ran.
- Independent review verified manifest gating on the fixed setting key, source/device binding and apply-time state revalidation, stale preview-state clearing, cancellation on device/page changes, Android task serialization, backup refresh after every apply outcome, and preservation of the unrelated `security_ui.rs` user edit. No migration-slice defect remains. Committed and pushed as `9022cc21f7ce2c0b7f62f425d6f0eec06217262d`; `origin/main` was directly verified at the same SHA. The only worktree edit is the original `security_ui.rs` user change. Next continue the Android backup and whole-repository legacy-runtime parity audits.

## 2026-11-14 Android manual ADB settings
- Added unified Material controls for choosing an ADB executable or Platform-Tools folder, validating with `adb version` off the UI thread, saving only after success, and clearing the override to resume automatic discovery. Validation failures preserve the existing setting; the provider continues to put the selected override first and records no path in operation history.
- Windows reuses its strict LocalAppData settings store. macOS/Linux now use strict bounded JSON, a temporary file plus atomic replace, 0700/0600 permissions, and symlink-ancestor checks under platform-local configuration roots. The ADB validation process accepts the panel cancellation token.
- Updated the existing Android demand table and added a focused migration logger. All 20 new localization references have Simplified Chinese, Traditional Chinese, and English entries. Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` pass. No tests, GUI, ADB command, Windows/Linux target build, or release package ran.
- Independent review checked that load/save/clear preserve automatic discovery and prior configuration on failure, configured-path ordering is retained, control edits are disabled during device operations, cancellation is wired to validation, and the unrelated `security_ui.rs` user edit remains excluded. Continue with Windows Android USB/Platform-Tools UI parity and the broader legacy-runtime audit.

## 2026-11-14 Android Platform-Tools install panel
- Began migrating the fixed Google Platform-Tools installer into a Windows-only section of the unified Android Material page, reusing the existing pinned installer and integrity checks. The UI requires fresh explicit confirmation, shows version/source/license, supports cancellation, keeps installation local, and does not run USB driver or phone operations.
- Added generic Automation outcomes, a page-active guard before post-install ADB rescan, and three-language UI/error text. Updated the existing Android demand mapping and added a focused logger.
- Targeted `rustfmt --check`, `git diff --check`, a 12-key three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. Existing Android recovery helper dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. Windows-specific wiring cannot be target-compiled on this Mac host; no tests, GUI, actual download, driver action, Windows build, or device operation ran.
- Independent review checked build-time Windows gating, fixed-source display, manifest gating, fresh consent per attempt, cancellation and retention of the operation lock until worker completion, page-exit cancellation, local-only install, path-free Automation history, ADB candidate rescan while visible, and preservation of the unrelated `security_ui.rs` edit. It also found that the existing installer's post-install ADB version checks were not cancellable; both now use the operation token and the UI distinguishes cancellation from failure. Continue with the Windows USB device and driver UI migration.

## 2026-11-14 Android USB scan panel
- Migrated Windows PnP Android USB scan and vendor guidance into a cfg-gated unified Material panel. It calls the existing provider asynchronously with cancellation checks between PnP entries, shows only vendor/index/health/ADB-interface state and embedded vendor links, limits rendering to 128 rows, discards results across page-generation changes, and logs only generic completion status.
- Added Simplified Chinese, Traditional Chinese, and English copy, including Windows-only platform notice and Huawei/Honor/Samsung guidance. Google driver package preflight and signed driver installation remain separate pending slices.
- Targeted formatter and whitespace checks, a 24-key three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, GUI, Windows PnP scan, Windows target build, or device/driver operation ran. The Windows provider and page cannot be target-compiled on this Mac host.
- Independent review verified that instance/hardware IDs and raw PnP names are never rendered or logged, scan results are discarded after page-generation changes, error strings are replaced with localized generic copy, only 128 rows are shown, and ADB/install/device work is gated while scanning. Added cancellation checks between PnP entries; individual Windows API calls remain synchronous. Google package preflight and signed driver installation are still pending.

## 2026-11-14 Google USB driver package preflight
- Migrated the Google USB driver download/preflight action into the Windows-only unified USB panel. It reuses the existing fixed-source installer, rechecks the selected PnP instance and hardware IDs, stages locally, and verifies the package/CAT signer without calling PnPUtil.
- The UI keeps the INF path private in memory, cancels on page exit, rejects results after selection/page generation changes, reports generic path-free Automation outcomes, and states that the driver is not installed. Signed INF install remains a separate pending slice.
- Targeted formatter and whitespace checks, a 32-key three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, GUI, actual network download, Windows target build, CAT verification, or driver install ran. Windows target behavior cannot be compiled on this Mac host.
- Independent review verified that the preflight is limited to Google VID 18D1, provider-side instance/hardware ID and CAT signer checks remain authoritative, cancellation reaches device rescan/download/extraction, stale results and local paths do not escape page memory, result wording never says the driver was installed, and the unrelated `security_ui.rs` edit remains unstaged. Continue with confirmed signed INF installation UI.

## 2026-11-14 Google USB signed INF installation
- Added the unified Android UI action that installs only the INF produced by the current device's successful Google package preflight. Each attempt requires a fresh confirmation checkbox that warns PnPUtil may update other compatible devices; the existing installer still checks administrator rights, device identity/hardware IDs, package path, CAT signer and INF/CAT hashes before invoking PnPUtil.
- Installation runs off the UI thread with cancellation, operation gating and page-generation checks. USB scan, preflight and install progress/cancel status stays visible at the top of the panel while a worker finishes, including after returning from another page. The UI and Automation history only retain generic localized outcomes; cancellation or incomplete success warns about possible partial system changes and requests a USB rescan. Updated the Android demand mapping and the existing USB migration logger.
- Targeted formatting and whitespace checks, 43-key three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The local Rust sysroot contains only `x86_64-apple-darwin`; Windows target compilation, tests, GUI, CAT trust verification and PnPUtil execution were not performed.
- Independent review confirmed that install is gated on a verified in-memory Google INF and explicit consent; retry needs fresh consent, selection changes invalidate the verified path, background results are rejected after page changes, errors do not expose paths/device IDs/raw process output, and provider rechecks the current device before install. The pre-existing `security_ui.rs` edit remains excluded. Continue the broad Rust/legacy runtime parity audit.

## 2026-11-14 Downloads page localization
- Connected all fixed Downloads page controls, task states, removal confirmation, engine-generated notices/errors and completion/failure notifications to the persisted app language. Dynamic user-facing state is translated; filenames, paths, links and aria2/source error details retain their original text.
- Updated the existing internationalization demand to include Traditional Chinese and added a focused logger.
- Targeted formatting and whitespace checks, 82-key three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, GUI, aria2 engine startup or actual download ran.
- Independent review confirmed that link/torrent success messages still trigger input clearing, status translation is display-only, notifications use the language active at refresh time, confirmation still preserves the downloaded file, and source-provided content remains intact. The unrelated `security_ui.rs` edit remains excluded. Continue auditing remaining Swift/C#/PowerShell runtime and UI parity gaps.

## 2026-11-14 Archives page localization
- Localized the unified egui + Material Archives controls, preview summaries, confirmations, progress/cancellation copy, and common application-generated results/errors in simplified Chinese, traditional Chinese, and English. Archive entries, names, user paths, technical format labels, and unrecognized low-level diagnostic details remain source text. Extraction/compression validation and confirmation behavior is unchanged.
- The 70 referenced Archives keys all have one definition per locale. Targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` passed. No tests, GUI, file dialogs or archive operations ran.
- Independent review confirmed the change only alters display strings and passes the selected locale into existing page methods; preview invalidation, background operation state, overwrite refusal, cancellation and explicit confirmations remain intact. Keep the unrelated `security_ui.rs` edit unstaged and continue the broad Rust/legacy runtime parity and page-localization audit.
- Committed and pushed as `9628263ef24fcb1c63451246447ea833b293ae13`; `origin/main` was verified at that SHA.

## 2026-11-14 Screenshots page localization
- Localized all fixed Screenshots page controls, drawing tools, stroke widths, loading states, pinned preview title, PNG file-dialog filter/default name, and app-generated completion/error feedback for simplified Chinese, traditional Chinese, and English. Display names/dimensions, paths, OCR results, and underlying system/Tesseract diagnostics stay verbatim after localized context prefixes.
- Removed the now-unused English `Tool::label` helper after replacing its only caller with locale-aware labels; tool values and drawing behavior remain unchanged.
- The 84 referenced Screenshots keys all have unique three-language entries. Targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` pass. No tests, GUI, screen capture, clipboard, pinned window, or OCR operation ran.
- Continue the full migration and localization audit; keep the pre-existing unrelated `security_ui.rs` edit out of this slice.
- Committed and pushed as `a288a0d31795c2135339077f709e5ef808a8fc3e`; `origin/main` was verified at that SHA.

## 2026-11-14 Hosts page localization
- Localized the unified egui + Material Hosts controls, managed-block integrity statuses, preview/count summaries, conflict rows, confirmation copy, common provider errors, and Windows/macOS/Linux DNS outcomes for simplified Chinese, traditional Chinese, and English. Paths, hashes and raw system diagnostics remain intact; preview validation, admin confirmation, backup, atomic replace, post-write verification, and DNS operations are unchanged.
- Targeted Rust formatting, `git diff --check`, static audit of 103 referenced keys and locale placeholders, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, Hosts download/write, or Windows/Linux target build was run.
- Independent review corrected whole-sentence Windows errors that were initially matched as prefixes, preventing duplicated translated tails. Committed and pushed as `fa80274465252888f7e9611d8278d25fc0d74bc5`; direct `ls-remote` confirms origin/main matches. The pre-existing `security_ui.rs` edit remains untouched and uncommitted.
- Next: migrate remaining Android finalization flows into the shared Rust Material page, then continue whole-repository legacy runtime/UI parity audit.

## 2026-11-14 Android developer-options/debug shutdown
- Added the old Rust Android UI's reachable developer-options shutdown workflow to the unified Material page. Preview binds the selected device and reads wireless debugging, Developer options, and USB debugging; apply rechecks all three and preserves the provider order of wireless debugging, Developer options, then USB debugging. A visible confirmation phrase and checkbox gate writes. USB debugging disconnect/read-back ambiguity is shown as unconfirmed or partial, never as success; cancellation and page-exit cleanup are wired, and generic path/serial-free outcomes enter Automation.
- The `AndroidFinalizeProvider.plan_finish/apply_finish` methods have no existing UI caller, so this slice does not invent a return-HOME operation. Stay-awake-only restore continues to avoid HOME. The old `app-ui` page remains for later parity review.
- Targeted formatting, three-locale audit of 23 shutdown keys and their placeholders, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, ADB/Android device operation, or Windows/Linux target builds ran.
- Committed and pushed as `6385b7dce091e194276fdf7970419f78c314fa51`; direct `ls-remote` confirms origin/main matches. The pre-existing `security_ui.rs` edit remains uncommitted. Next: inventory remaining legacy Swift/C#/PowerShell runtime paths and feature-localization gaps; preserve old entries until parity review.

## 2026-11-14 Unified Startup localization
- Localized the unified Rust Startup page across Windows, macOS, and Linux: headings, descriptions, counts, filters, source/impact labels, actions, safety confirmations, boot performance labels, and generic operation outcomes now use simplified Chinese, traditional Chinese, and English. Item names, commands, paths, and dynamic provider diagnostics remain verbatim.
- Presentation-only slice; startup scanning, platform routing, authorization and mutation behavior are unchanged. Targeted formatting, 105-key/10-template placeholder audit, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, GUI, startup operation, or Windows/Linux target build was run.
- Independent review is pending before commit. Continue whole-project legacy/runtime parity and page-localization audit afterward; retain unrelated `security_ui.rs` user edit outside the commit.

## 2026-11-14 Unified Windows Game Mode localization
- Localized all fixed Windows Game Mode panel text, its 18 optimization labels/descriptions, and core configuration/snapshot validation messages. Loading/completion/recovery summaries follow the selected simplified Chinese, traditional Chinese, or English locale; process names, timestamps, and dynamic provider details remain verbatim. Automation events keep their current English format.
- Passed targeted formatting, 95-key/6-template placeholder audit, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`. No tests, GUI, Windows provider operation, or Windows target compilation ran.
- Independent review confirmed only localized presentation, validation-message mapping, and language propagation changed; game-mode configuration shape, process detection, operation locks, provider sequencing and recovery snapshots remain unchanged. The unrelated `security_ui.rs` edit stayed unstaged.
- Committed and pushed as `d304899e42beae18c3834c0c4e0b9c81a6ce0036`; `origin/main` was verified at that SHA. Next: localize the Windows Scheduled Cleanup panel, then continue the remaining Rust/legacy runtime parity audit.

## 2026-11-14 Unified Windows Scheduled Cleanup localization
- Localized the Windows scheduled-cleanup form, schedule/weekday options, cleanup feature labels, deletion modes, legacy-task review, task and log summaries, operation notices, and fixed validation messages for simplified Chinese, traditional Chinese, and English. Task names, scheduler state/results, paths, filenames, log contents, and dynamic provider errors remain verbatim; Automation keeps its stable English event format.
- Only display strings and language propagation changed. Confirmation tokens, task settings, CLI/provider calls, authorization gates, and scheduling behavior are unchanged. Updated the existing demand and logger documents.
- Targeted `rustfmt --check`, 66-key/11-template locale-placeholder audit, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, GUI, task-scheduler operation, or cleanup ran. The panel is behind `cfg(windows)` and no Windows Rust target is installed, so Windows type checking was unavailable.
- Independent review confirmed the patch changes only presentation strings and language propagation; task construction, schedule identifiers, authorization checks, provider sequencing, and stable Automation history were not changed. Committed and pushed as `0dc52f85e170fdb2c77b8970a837a49359ed0726`; `origin/main` was verified at the same SHA. Keep the unrelated pre-existing `security_ui.rs` change unstaged; next audit remaining old Swift/C#/PowerShell functionality and localization gaps.

## 2026-11-14 UI baseline and RAR migration
- Verified the requested egui + app-material shell, persisted System/Light/Dark choice, simplified/traditional/English selector, and left-aligned sidebar are present. Page-local translations remain incremental.
- Selected the still-missing RAR reader as the next cross-platform migration slice. Candidate `rars` 0.12.4 is Apache-2.0, requires Rust 1.89, and offers sequential read APIs with explicit parse, output, dictionary, workspace, and cancellation limits. Implementation scope is single-volume RAR read/preview/extraction only; reject encrypted, split-volume, redirection, unsafe-path, and special-file entries.
- Preserve the pre-existing unstaged `runtimes/app-unified/src/features/security/security_ui.rs` change.
- 2026-11-14: Added pinned `rars` 0.12.4 with default features disabled and its Apache-2.0 license notice; wired bounded parse/reader policies, cancellation bridging, safe member checks, and single-volume preview/extraction into the existing archive worker. Added three-locale descriptions and RAR rejection messages. Targeted `rustfmt --check`, `git diff --check`, a static audit of 31 archive message mappings/28 unique keys (none missing), and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Independent review confirmed format routing, single-volume/encryption/path rejection, revalidation, bounded exclusive output, cancellation, and localization mappings; existing Android dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, sample RAR extraction, GUI, or Windows/Linux target/runtime validation ran. Committed and pushed as `17d9eb02f164e704ccd8636f3af01979f562eef1`; `origin/main` matches. Existing `security_ui.rs` edit remains unstaged. Continue the whole-repository parity audit; migration is not complete.


## 2026-11-14 Rust Finder URL receiver
- Registered `osxutility://` in the Rust macOS package and routed AppKit `openURLs` into the existing localized uninstall review. Requests are capped at 32 paths and revalidated as direct-child, non-symlink `.app` bundles under `/Applications` or the current user's Applications directory; removal still requires per-app and per-residual review and confirmation. The macOS delegate forwards winit launch/termination callbacks.
- Confirmed the requested egui/app-material shell, persisted System/Light/Dark preferences, three-language selector, and left-aligned navigation remain present; page localization continues incrementally.
- Passed targeted rustfmt, `bash -n`, generated Info.plist XML/scheme validation, four-key/three-locale audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified`. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, package execution, Finder callback, uninstall operation, or Windows/Linux build/runtime validation ran.
- Independent review confirmed the requested bundle paths are canonicalized and constrained to supported roots, stale panel inventory is cleared before a Finder scan, and standard confirmation gates remain in use. Swift Finder Sync `.appex` creation/packaging and broad legacy-runtime parity audit remain outstanding. Preserve unrelated unstaged `security_ui.rs`.

- Review follow-up: stale paths in multi-app Finder URLs are skipped individually, with a localized count for accepted paths missing from the fresh inventory; after removal, the request filter shrinks to remaining inventory and an empty state invites a full refresh. Re-ran locked offline macOS `cargo check` successfully.

## 2026-11-14 Rust Finder Sync extension
- Migrated the Finder uninstall menu into a Rust `MH_EXECUTE` extension using `objc2-finder-sync` 0.3.2. It observes `/Applications` and the current user's `~/Applications`, filters direct-child `.app` selections, caps actionable requests at 32, localizes the menu for Simplified Chinese/Traditional Chinese/English, and launches the Rust app's `osxutility://uninstall` receiver. Added a non-macOS executable guard so the crate retains a `main` when included in another platform workspace build.
- The macOS packaging script embeds the `.appex`, checks Mach-O executable type and architecture coverage, validates its plist, and signs it with the sandbox entitlement. The old SwiftUI Finder extension remains while the legacy entrypoint is active. Added the upstream MIT license and notice.
- Verification: targeted `rustfmt --check`, shell syntax, `git diff --check`, locked offline `cargo check --jobs 6 -p finder-uninstall-extension`, Release build, plist/entitlement/architecture inspection, and strict nested app signature verification passed. Release preview: `dist/OSXUtility-Unified-Release-2026-11-14-Finder-Rust.app`. Packaging reports 46 dependency license files missing; do not redistribute this preview. Linux Rust target is not installed here; no Windows/Linux target build, Finder runtime loading, UI, or uninstall flow was tested.
- Independent review found and fixed selection truncation before `.app` filtering; the extension now stops only after finding 33 unique supported apps. Committed and pushed as `71055a6333f319ca1804a94839ab94936d6ac4b2`; `origin/main` was verified at the same SHA. Continue auditing and migrating the remaining legacy functionality; the requested theme/language shell is present and page localization remains incremental. Preserve unstaged `.DS_Store` and `security_ui.rs` changes.

## 2026-11-14 Unified download-notification preference
- Added a persistent cross-platform preference in the existing protected UI settings JSON and a compact tri-lingual toggle/tooltip in the egui top bar. Older settings files default this new field to enabled so existing desktop notifications keep working. When disabled, only OS download notifications are skipped; task refresh and in-app event history remain active.
- Locked offline `cargo check --jobs 6 -p app-unified`, Release build, macOS package generation, plist/signature verification, `git diff --check`, and targeted formatting check for `user_preferences.rs` passed. Package-level rustfmt check reports pre-existing formatting differences in `main.rs`, `language.rs`, and `downloads_ui.rs`; no broad formatting rewrite was applied. No tests or notification UI runtime check ran. Packaging still reports 46 dependency license files missing, so the preview bundle is not redistributable.
- Independent review confirmed legacy preference JSON stays backward compatible, all three locale strings are present, and event history is unaffected by the toggle. Committed/pushed as `5202ad3175f6344e6b9b3d2a42f4dc59544160c8`; `origin/main` matched. Preserve unrelated `.DS_Store` and `security_ui.rs` worktree edits. Continue remaining feature parity audit.

## 2026-11-14 Rust Archive Finder file-open
- Added macOS AppKit `openFile:`/`openFiles:` support for Rust-supported archives, a shared ordered/deduplicated 16-item path queue, queue count and localized Open Next control, and automatic next preview after successful extraction. Filename routing reuses the archive parser's extension dispatch. The package declares supported Launch Services document types and compound-extension UTIs while excluding not-yet-supported archive families.
- Locked offline macOS `cargo check --jobs 6 -p app-unified`, Release build for `app-unified` and `finder-uninstall-extension`, package generation, targeted formatting for the edited Finder/archive/UI/language modules, `bash -n`, and `git diff --check` passed. Generated Info.plist declares 19 archive/ISO UTIs and 11 imported UTIs; main, `.appex`, and menu-bar helper nested signature checks passed. Main and Finder extension are x86_64. Packaging reports 46 missing local dependency license files, so the bundle is local preview only.
- Independent review confirmed the AppKit delegate preserves winit forwarding, uses the same archive-format predicate as preview, bounds and deduplicates the shared queue, keeps preview/extraction confirmation unchanged, and returns an explicit `openFiles:` reply. A first compile found an iterator argument type mismatch (`&PathBuf` vs `&Path`); using a closure fixed it. Committed as `a0d681da735a8e11d399ad600207417edc593431` and pushed; `git ls-remote origin refs/heads/main` matches. No tests, actual Finder or Launch Services dispatch, archive preview/extraction UI, or Windows/Linux build/runtime validation ran. Preserve unrelated `.DS_Store`, `security_ui.rs`, and Xcode project deletion changes.

## 2026-11-14 Windows process-management parity audit
- `app-unified` has no process-management page. The legacy Windows Rust `app-ui` already contains the feature, using existing `app-core::process_management` safeguards and `app-platform-windows` process/open-resource providers; the PowerShell module separately relies on a C# handle enumerator and WinForms UI.
- Selected next: route the standard process-name/open-resource search and guarded process-tree termination into a Windows-only navigation entry on the unified egui + Material shell, with all page copy localized. Keep the high-resource remediation flow separate; its C# Material dialog still has an active PowerShell caller. No process-management changes have been made yet.

## 2026-11-14 Windows process-management page
- Added a Windows-only unified navigation route and separate egui + Material panel using existing Rust providers for 750 ms process sampling, open-resource search, cancellation, protection display, and identity-checked process-tree termination. Added complete Simplified Chinese, Traditional Chinese, and English labels/statuses.
- `ProcessManagementPanel::is_busy` now contributes to global security-operation exclusion; the panel receives only external busy state so it does not block its own search/stop flow. Monitoring termination and cleanup tasks are checked in the reverse direction. Both process pages poll results while hidden and clear pending confirmations on page exit.
- Locked offline macOS `cargo check --jobs 6 -p app-unified`, targeted `rustfmt --check`, locale-key/placeholder audit, and `git diff --check` passed. No tests, Windows target compilation, process/resource operation, or GUI validation ran. The local MacPorts Rust sysroot has no Windows target standard library, so cfg(windows) wiring remains untyped on this host.
- Independent review confirmed process selection excludes protected rows, stop requires explicit confirmation, and termination delegates to shared provider logic that rechecks process identity/protection. The new busy gate blocks other security actions while this panel is searching, awaiting confirmation, or terminating. Legacy C# handle enumeration remains because its high-resource PowerShell flow is active.
- Next: resume broad Swift/C#/PowerShell legacy parity and localization audit. Keep unrelated `.DS_Store`, Xcode project deletions, and `security_ui.rs` out of the commit.

## 2026-11-14 Windows high-resource process workflow
- Added a second unified Process Management tab for resource/signature scanning, grouped directory and persistence previews, candidate selection, explicit remediation confirmation, and separately opted-in directory removal using existing core/provider contracts.
- Independent review found cancelled group previews could leave partial persistence inventories selectable. Added a preview-incomplete gate that blocks all remediation until a fresh scan; all discovered persistence references must be removable and selected before directory deletion.
- `cargo check --locked --offline --jobs 6 -p app-unified`, targeted formatting, locale key/placeholder audit, and `git diff --check` pass on macOS. No tests or process operations ran. Windows target std is unavailable; host-checking the Windows provider crate fails in Windows-specific code and a duplicate definition in an unrelated existing module, so Windows target wiring remains unverified.
- Next: commit and push this slice, then resume broad legacy parity audit. Preserve unrelated `.DS_Store`, Xcode deletions, and `security_ui.rs`.

## 2026-11-14 Windows Firewall Audit localization
- Localized the unified Firewall Audit card heading, scan/apply status, counters, filters, rule risk/issues/scope, selection actions, confirmation, result feedback, and Automation history summaries in Simplified Chinese, Traditional Chinese, and English. Rule names/paths/protocol values and provider diagnostics remain raw.
- Updated the existing Windows Security card and app-wide poller to supply the active language.
- Final locked offline macOS `app-unified` check, targeted formatter, 68-key/placeholder audit, and `git diff --check` pass. No tests, Windows build, firewall scan/change, or UI check ran.
- Next: review/stage only this localization slice, commit and push, then continue the legacy parity audit. Preserve existing `security_ui.rs` formatting work and unrelated Xcode/`.DS_Store` changes.

## 2026-11-14 Kudu Cloud CVE page localization
- Localized the unified Windows Security CVE card and panel controls/summary/detail fields in Simplified Chinese, Traditional Chinese, and English. Severity levels, page controls, source timestamps/versions, NVD link, and package-scan handoff retain their existing behavior.
- The cloud-provided vulnerability description, software names, CVE IDs, version/date values, and provider errors remain unmodified data.
- Locked offline macOS `app-unified` check, targeted formatter, 28-key/placeholder audit, and `git diff --check` pass. No tests, Windows build, cloud query, or UI validation ran.
- Next: stage only this localization slice (leaving the existing `security_ui.rs` formatting hunk unstaged), commit and push, then continue the audit.
### 2026-11-14 MacPorts localization delivered; Homebrew next
- Committed `26a2c647` (`Localize MacPorts package UI`) and verified it was pushed to `origin/main`.
- MacPorts page and missing App Store Get-action locale key are localized; locked offline `cargo check` and static key/placeholder audits passed.
- Existing unrelated working-tree edits remain untouched. Homebrew package page still has English-only labels across installed/search and confirmation flows; migrate these as the next localization slice.

### 2026-11-14 Homebrew localization slice
- Localized Homebrew runtime availability/preparation, metadata refresh, installed/outdated inventory, selection, search, Formula/Cask labels, operation progress, and per-item/batch/metadata confirmations in all three supported languages.
- Preserved existing name/inventory validation, operation gating, `--zap`/`--greedy`, update plans, and confirmations. Static audit passed: 179 translation references resolve; all 43 Homebrew entries have three locales and matching placeholders; no duplicate keys. `git diff --check` passed.
- Locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing dead-code and future-incompatibility warnings. Full-file rustfmt check reports formatting differences in existing unrelated package sections; the Homebrew region has no rustfmt diff, and unrelated sections were not reformatted. No tests, GUI, Homebrew command, package operation, or Windows target build was run.

### 2026-11-14 Windows uninstaller localization slice
- Localized the unified Windows uninstaller panel, sort fields, operation status/history, inventory and relative dates, uninstall confirmation, leftover classification/risk labels, quarantine and restore controls in all three languages.
- Passed locked offline `cargo check`, three-locale/placeholder/duplicate-key audit, scoped rustfmt checks, and `git diff --check`. Preserved the exact high-risk confirmation constants and operation/authorization gates. No tests, GUI, uninstaller, quarantine, restore, or Windows target build was run.
- Committed as `19d81c75` (`Localize Windows software uninstaller UI`); verified local and remote `main` hashes match.
- Next: localize the remaining fixed English controls and deletion warning on the Windows context-menu page.


- 2026-11-14: Localized the Rust Windows context-menu page and Automation result summaries in simplified Chinese, traditional Chinese, and English. Kept entry/provider data raw, retained the irreversible deletion warning and confirmation/busy gates. Locked offline macOS `cargo check`, 61-key locale/placeholder audit, targeted `rustfmt --check`, and `git diff --check` passed; no tests, GUI, Windows build, or registry operation ran.

- 2026-11-14: Localized the Windows service-manager page, typed service/recovery states, and Automation operation summaries in simplified Chinese, traditional Chinese, and English. Service/provider data remains raw; service-change/recovery/delete confirmations, incomplete-scan validation, and operation locks are unchanged. Locked offline macOS `cargo check`, 86-key locale/placeholder audit, targeted rustfmt, and `git diff --check` passed; no tests, GUI, Windows build, or service operations ran.

### 2026-11-14 Windows Kudu recovery-center localization
- Localized fixed recovery-center copy, typed state/source/block labels, confirmation dialogs, worker/export messages, and Automation summaries in simplified Chinese, traditional Chinese, and English. Passed audit for 108 referenced entries, three locale values, and matching placeholders.
- Locked offline `cargo check --locked --offline --jobs 6 -p app-unified`, targeted rustfmt, and `git diff --check` passed. Reviewed deletion/restore confirmation, conflict checks, elevation gates, sealed backup handling, and atomic export guards; their behavior is unchanged. No tests, GUI, registry operations, or Windows-target build were run.
- Remaining work: broader localization and old-runtime feature parity audit; Windows-specific `MoveFileExW` and Windows page routing still need target compilation/runtime verification.
  Commit `663da98b` (`Localize Kudu recovery center UI`) was pushed to `origin/main`; remote and local HEAD hashes match.

### 2026-11-14 Windows activation UI localization
- Localized fixed Windows licensing status, channel/state, confirmation, organization-management warning, grace period, attempt result, and Automation messages in simplified Chinese, traditional Chinese, and English. Dynamic edition/channel details, diagnostics, and sanitized process output remain data.
- Locked offline `cargo check --locked --offline --jobs 6 -p app-unified`, targeted rustfmt, `git diff --check`, and a 53-key three-locale/placeholder audit passed. Activation was not attempted; Windows UI/runtime remains unverified without a Windows target and device.
- Preserved installed-license-only attempt eligibility, explicit organization-managed confirmation, cancellation, and product-key privacy behavior.
  Commit `0583e24e` (`Localize Windows activation UI`) was pushed to `origin/main`; remote and local HEAD hashes match.

### 2026-11-14 Windows Kudu driver-manager localization
- Localized driver inventory, typed binding/version states, scan progress, Windows Update, rollback/export confirmations and results, and Automation summaries in simplified Chinese, traditional Chinese, and English. All 178 referenced locale keys have three values with matching placeholders.
- Locked offline `cargo check --locked --offline --jobs 6 -p app-unified`, targeted rustfmt, and `git diff --check` passed. Reviewed the 500-item caps, known-inventory gates, stale-package pre-export/rollback requirement, restore confirmation, busy locks, and export cancellation; those behaviors remain intact. No tests, GUI, Windows Update, driver changes/export/restore, or Windows-target build ran.
- Next localization slice: Windows Kudu Debloater; broad old-runtime parity migration and target validation remain in progress.
  Commit `2609c73a` (`Localize Windows driver manager UI`) was pushed to `origin/main`; remote and local HEAD hashes match.


### 2026-11-14 Windows Kudu Debloater localization
- Replaced fixed English panel copy, category filters, progress labels, typed result statuses, confirmations, completion notices, and Automation event summaries with shared simplified/traditional Chinese and English locale entries. Passed the active language through app-wide polling and page rendering.
- Kept candidate metadata, package IDs, provider diagnostics, history persistence categories, removal request semantics, 112-item selection cap, cancellation behavior, worker/provider calls, and both exact confirmation tokens unchanged. Updated the existing demand and logger documents.
- Static locale audit: 64 new locale entries; no missing/unused Debloater keys or placeholder mismatches. Targeted rustfmt check, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. Existing Android dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, Windows target build, GUI, or package removal were run.
- A first formatter invocation caught a mismatched delimiter in a translated phrase label; corrected it before formatting and compilation. Formatting `main.rs` recursively touched child modules, so restored all modules that were clean at turn start; the pre-existing `security_ui.rs` worktree modification remains unstaged and outside this feature.
- Kudu Debloater localization was committed as `f8d13d6d` and pushed to `origin/main`; verify the remote hash before starting the next slice.


### 2026-11-14 Win11 Debloat profile-shell localization
- Localized the shared profile page heading/summary/sections, load and state notices, profile actions, live read-only system-state controls/typed states, feature-search prompt, unlisted/choice-group labels, and read-only registry preview descriptions. Passed the current language through app-wide polling and Windows page rendering. Updated the existing demand/logger documents.
- Kept catalog/profile data, provider diagnostics, the system-state query gate, draft-only detected-state behavior, preview cap, and profile save/export behavior unchanged. Catalog-supplied feature names/descriptions and Applications/Deployment/import-export/Windows protection subflows remain for follow-up localization.
- Static locale audit: 51 new Win11 core keys, all referenced and used, with three values and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS; existing Android dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, Windows target build, UI, or system operation was run.
- A combined documentation patch used an outdated logger anchor and applied no documentation change; checked the current endings and reapplied the source, demand, and logger updates separately.
- Win11 Debloat profile-shell localization was committed as `f564a8f6` and pushed to `origin/main`; remote hash verified before continuing.


### 2026-11-14 Win11 Debloat configuration-transfer localization
- Localized import/export dialog headings and instructions, typed category names, native file-dialog filter labels, fixed transfer validation prompts, and import/save/export completion notices. Paths, filenames, and generated category summary details remain unchanged.
- Preserved config schema, file-size/type checks, import category merge, profile invalidation, explicit save, output non-overwrite behavior, and cancellation.
- Static locale audit: 16 transfer keys, each referenced/defined with three translations and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed; existing warnings remain. No tests, UI, file dialog/import/export, Windows build, or system operation was run.
- Two patch drafts failed without applying changes: one grouped hunks out of source order and one used a mistyped filename. Rechecked the worktree and reapplied smaller exact-context edits.
- Win11 Debloat configuration-transfer localization was committed as `6304d8b6` and pushed to `origin/main`; remote hash verified before continuing.


### 2026-11-14 Win11 Debloat installed-app inventory localization
- Localized the fixed current-user inventory filter controls, refresh/checking/loading/empty states, scope note, WinGet-unavailable capability warning, and fixed error prefix. Provider error details remain raw.
- Preserved the `Option<String>` warning marker and worker result contract after independent review; no query scope, inventory matching, fallback-to-full-catalog behavior, or selection state changed.
- Static audit: 10 inventory locale keys with matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The `cfg(windows)` inventory UI/provider module is not compiled by this host check; Windows target/runtime remains pending. No tests, GUI, inventory query, or system operation was run.
- Two patch drafts failed without changes because a hunk used an earlier context out of order and another draft mistyped the module path. During review a temporary warning-type mismatch was found in the Windows-only module and corrected before this slice was staged.

### 2026-11-14 Win11 Debloat protected-registry localization
- Localized the Windows-only protected registry panel's backup list/inspection, apply and restore safety guidance, exact-phrase confirmation labels, bounded restore-difference summaries, validation messages, completion notices, and Automation summaries for simplified Chinese, traditional Chinese, and English. Added 103 locale entries with three translations and matching placeholder sets.
- Preserved confirmation token values and checks, CurrentUser backup target and selected-feature matching, pre-write rollback capture, backup deletion confirmation, restore preview revalidation, busy locks, and all provider/worker calls. Registry/file paths, feature identifiers, provider errors, and operation data remain unmodified.
- Targeted rustfmt, `git diff --check`, a 103-key three-locale/placeholder audit, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The Windows-only child module is excluded by this host check and no Windows target is installed; no tests, GUI, backup operation, registry write/restore, or Windows runtime validation ran.
- The first docs patch used stale text and applied no changes; reread the existing demand/logger passages and reapplied against their current wording. Existing `.DS_Store`, Xcode project/workspace deletions, and `security_ui.rs` modifications remain unrelated and unstaged.
- Protected-registry localization was committed as `3036f090` (`Localize Win11 protected registry controls`) and pushed to `origin/main`; local and remote hashes matched at `3036f090c8ed8355618dc7f4796516c8611e4677`.
- Next: continue the remaining Win11 Debloat subpanel localization and repository-wide feature parity audit.

### 2026-11-14 Win11 Debloat optional-feature UI localization
- Localizing Windows Sandbox/WSL optional-feature controls, DISM safety/confirmation copy, per-step status, reboot guidance, operation notices, and Automation summaries in all three supported languages. Moved the placeholder-safe formatter into the shared language catalog for reuse by Windows-only subpanels.
- Preserving the existing DISM provider, feature/profile gate, exact apply/undo confirmation tokens, admin requirement, sequential WSL steps, no-automatic-reboot behavior, and no-rollback-on-partial-completion semantics.
- Static audits pass for 103 protected-registry keys and 34 optional-feature keys (three values, matching placeholders, no unused/missing/duplicate entries). Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` pass without new app warnings; Windows-only modules are not compiled by this host check. No tests, GUI, or DISM operation ran; Windows target/runtime verification remains unavailable on this Mac.
- Independent review preserved the exact optional-feature apply/undo gates and provider call, then the migration demand/logger were updated. Next: commit and push this slice, then proceed to the remaining Win11 Debloat operation panels.
- Optional-feature localization was committed as `b3eb47d5` (`Localize Win11 optional feature controls`) and pushed to `origin/main`; local and remote hashes matched at `b3eb47d5260ae132c605b1b912e99e402ea92b73`.
- Next: localize the Store ACL workflow and its apply/restore results; Widgets, app removal, Edge, and Start Menu operation panels remain in the audit.

### 2026-11-14 Win11 Debloat Store ACL UI localization
- Localizing the validated restore-state view, impact warning, confirmation labels, apply/restore controls, fixed worker failure messages, completion notices, and Automation summaries in simplified Chinese, traditional Chinese, and English.
- Preserve current-user DACL targeting, the profile-feature apply gate, separate exact apply/restore tokens, persisted pre-apply ACL, provider refusal after external ACL edits, validation-before-action, worker/operation locks, and automatic state refresh after actions.
- Static audit passes for 27 Store keys, each defined/referenced once with three locale values and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed with only existing Android dead-code and `block 0.1.6` future-compatibility warnings. The `cfg(windows)` Store panel remains excluded from this host check; no tests, GUI, or ACL mutation ran.
- Independent review confirmed the exact apply/restore checks, provider calls, state refresh and lock conditions remain unchanged; the demand/logger were updated. Next: commit/push this slice, then continue remaining Win11 Debloat operation panels.
- Store ACL localization was committed as `5064b43d` (`Localize Win11 Store ACL controls`) and pushed to `origin/main`; local and remote hashes matched at `5064b43d14a70244b4168d4f2785c7380b9242ec`.
- Next: localize the Widgets package-removal panel and its result summaries; selected-app removal, Edge, and Start Menu panels still contain fixed English copy.

### 2026-11-14 Win11 Debloat Widgets localization
- Localizing current-user AppX scope/backup warnings, profile prerequisite, running/stop labels, destructive confirmation, typed status/count rows, completion notice, and Automation summary in all three supported languages.
- Preserve the fixed Widgets package allowlist/provider call, `DisableWidgets` profile gate, exact `REMOVE-WIN11-DEBLOAT-WIDGETS` phrase, cancellation semantics, already-running AppX warning, confirmation reset, and system-state invalidation.
- Static audit passes for 23 Widgets keys with three locale values and matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed with only existing dependency warnings. The Windows-only UI/provider path is excluded from this host check; no tests, GUI, or package operation ran.
- Independent review preserved the exact phrase, selected-profile gate, provider invocation, cancellation token behavior, and app-state invalidation. The demand/logger were updated. Next: commit/push this slice, then localize selected-app removal and continue the remaining panels.
- Widgets localization was committed as `8a24096f` (`Localize Win11 Widgets removal panel`) and pushed to `origin/main`; local and remote hashes matched at `8a24096fe74ab8ff5bae26a767dff13a06f38eb0`.
- Next: localize the selected-app removal panel, then return to Edge and Start Menu.

### 2026-11-14 Win11 Debloat selected-app removal localization
- Localized scope/safety guidance, confirmation copy, loading and stop states, typed per-app statuses and package counts, fixed validation messages, completion feedback, and count-only Automation summaries in simplified Chinese, traditional Chinese, and English. Preserved application IDs and provider diagnostics as data.
- Independent review confirms the AppX scope selection, current-user WinGet calls, exact `REMOVE-WIN11-DEBLOAT-APP` check, cancellation behavior, worker sequencing, busy lock, and state invalidation are unchanged. Static audit found 28 used locale keys, each with three values and matching placeholders; targeted rustfmt and `git diff --check` passed.
- Locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing Android dead-code and `block 0.1.6` future-compatibility warnings. Only the macOS Rust target is installed, so Windows-only panel/poll code is not target-compiled here. No tests, GUI, or app-removal operation ran.
- The demand and engineering logger were updated. Next: localize the remaining Edge and Start Menu subpanels, then continue the whole-project Rust feature-parity audit.

### 2026-11-14 Win11 Debloat forced Edge localization
- Localized fixed impact/prerequisite copy, confirmation controls, progress and synthetic worker-failure messages, the pending-result label, and Automation history for all three languages. The detailed Windows provider outcome/error text remains intact.
- Independent review confirms the exact Edge phrase, profile-or-verified-failure prerequisite, restore-point/admin provider checks, success detection, and pending-result update conditions remain unchanged. Static audit found 15 used locale keys with three values and matching placeholders; targeted rustfmt and `git diff --check` passed.
- Locked offline macOS `app-unified` check passed with existing warnings. The only installed Rust target is `x86_64-apple-darwin`, so Windows-only UI/poll code is not target-compiled. No tests, GUI, or Edge operation ran.
- Updated the demand and logger. Next: localize the remaining Start Menu subpanel, then resume the whole-project Rust feature-parity audit.

### 2026-11-14 Win11 Debloat Start Menu localization
- Localized fixed safety/partial-completion guidance, scope and action controls, `.bin` picker/filter, exact-confirmation prompts, profile result labels, validation copy, completion/failure summaries, and Automation history in all three languages. Template filenames, profile FeatureIds, and provider diagnostics remain data.
- Independent review confirms scope/action selection, consent-reset behavior, exact confirmation tokens, profile FeatureId gates, `.bin` extension/provider validation, sequential profile calls, operation locks, anonymous outcomes, and no-rollback behavior are unchanged. Static audit found 39 used locale keys with three values and matching placeholders; targeted rustfmt and `git diff --check` passed.
- Locked offline macOS `app-unified` check passed with existing warnings. Windows-only UI/poll code is not compiled on the installed macOS-only target; no tests, GUI, or Start Menu operation ran.
- Updated the migration demand and engineering logger. Next: continue the wider project feature-parity/runtime audit after the last Debloat localization panel.

### 2026-11-14 Windows 11 upgrade compatibility unified UI
- Added the existing app-core/Windows provider to the unified egui + app-material System navigation as a Windows-only page. The page offers explicit read-only preflight, exact-phrase-confirmed apply/restore, saved journal run ID, provider result details, and localized Automation history.
- Preserved the exact `ALLOW-WIN11-COMPAT-BYPASS` and `RESTORE-WIN11-COMPATIBILITY` gates, asynchronous provider calls, registry-journal recovery behavior, external-change protection, operation lock, and manual-only Windows Update handoff. Repeated preflight clears stale results. Thirty-seven page locale keys and the navigation label use simplified Chinese, traditional Chinese, and English.
- Static locale/placeholder audit, targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The first compile caught a missing `cfg(windows)` on the new navigation item; it was added at the correct Windows-specific navigation block and the check then passed. Only `x86_64-apple-darwin` is installed, so the Windows UI remains uncompiled here. No tests, GUI, registry mutation, or Windows Update launch ran.
- Independent review confirms routing, busy-lock participation, exact confirmation checks, and provider contract wiring. Next: continue the whole-repository runtime parity/localization audit after completing the Win11 Debloat localization panels.


### 2026-11-14 Windows Monitoring battery lifecycle metrics
- Added Windows system-battery enumeration through SetupAPI and read-only battery tag/information IOCTLs. The shared Material Monitoring card now displays health from full-charged/design capacity and cycle count only when the system battery reports usable values. Values cache for 30 seconds; unsupported or zero fields remain absent.
- Static API-binding compile against cached `windows 0.48.0`, targeted rustfmt, `git diff --check`, and locked offline macOS app check passed. Windows standard-library target/runtime is unavailable; no hardware read, tests, or GUI ran. Windows wired/compressed memory classification remains open.
- Independent review should verify handle cleanup, battery selection, capacity units and unavailable-field behavior. Next: continue the project-wide parity audit, including the remaining Windows memory categories.


### 2026-11-14 Windows Monitoring nonpaged pool
- Added a Windows-only `KernelNonpaged * PageSize` metric from documented `GetPerformanceInfo`, passed through the unified snapshot, and displayed as a separate three-language Material row. Windows compressed memory remains unavailable; the UI does not call the nonpaged pool wired memory.
- Validation: temporary offline `windows 0.48.0` API-binding harness and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. `git diff --check`, targeted formatting, and locale/snapshot wiring audits passed. Existing Android integration dead-code and `block 0.1.6` future-compatibility warnings remain. No tests or GUI were run; Windows target compilation and device sampling remain unavailable.
- First app check found an uninitialized macOS struct field; the follow-up host check showed the Windows-only snapshot field should itself be cfg-gated. Both were fixed. A process-inspection draft used an invalid workspace path and was rerun correctly without side effects.
- Demand and engineering log now record the platform distinction, verified shared egui + Material UI baseline (system/light/dark themes, left-aligned navigation, three languages), and validation limits. Independent review confirmed the new Windows-only metric is isolated in the snapshot and UI, uses documented page units with checked conversions, retains fallback behavior on API failure, and does not alter macOS/Linux rows; unrelated pre-existing changes remain excluded. Commit/push are pending.


### 2026-11-14 Windows Monitoring nonpaged pool completed
- Independent review passed. Commit `920347b05e5fb1cc28199939d10a18ecfb54d6e8` (`Add Windows nonpaged memory metric`) was pushed to `origin/main`; remote and local hashes match. The change includes only the four Rust files and the demand/logger documents. Existing unrelated `.DS_Store`, Xcode project deletions, and `security_ui.rs` edits remain unstaged and untouched.
- Continue with a concrete whole-project parity gap; currently auditing the legacy app-ui C-drive cleanup panel for safe integration into the unified UI.


### 2026-11-14 Unified C-drive cleanup integration complete
- Ported the legacy panel into the unified crate using existing Windows providers, app-core authorization/contracts, and a Windows Cleanup route. Entry starts a safe DryRun preview; Unattended/Dev stay off. Candidate review, recoverable quarantine, cancellation, disk snapshots, typed Automation summary, and app-wide cleanup lock are connected.
- Localized fixed controls, phase/action labels, confirmation prompts, and structured summary for simplified Chinese, traditional Chinese, and English. The running panel shows a localized spinner/status.
- Independent review fixed cancellation ordering for unattended prompts and removed the cancel affordance when only another page owns the global cleanup lock. Targeted formatter, 79-key locale-reference audit, whitespace check, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed; existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, real cleanup, Windows target build, or device validation was run.
- A broad rustfmt invocation on `main.rs` recursively touched sibling modules; those unrelated edits were restored from `HEAD`, then only this slice's route/poll wiring was reapplied. Pre-existing `security_ui.rs`, `.DS_Store`, and Xcode deletions remain untouched.


### 2026-11-14 Kudu global settings unified port complete
- Added the remaining backup directory/default, registry backup mode, scheduled-cleanup Recycle Bin protection, recent-file cutoff, close-browser behavior, per-file deletion detail retention, and global exclusions to unified Windows System. Reused the existing settings store and app-core config/validation APIs, preserving unknown and encrypted settings through dotted-key updates. Cloud sharing and local ThreatMonitor notifications remain in their existing Security control.
- Bad or missing config is read-only, reads/writes are asynchronous, paths and exclusions use core validation, and edits are locked during cleanup/security/software operations. All 57 referenced fixed labels are localized in simplified Chinese, traditional Chinese, and English. Independent review, targeted rustfmt, locale-key audit, diff check, and locked offline macOS cargo check passed; Windows target and UI/config runtime validation remain outstanding.


### 2026-11-14 Single-volume encrypted RAR reader complete
- Enabled only the existing rars encryption reader capability while keeping writer/parallel/recovery features disabled. Added masked password entry for .rar archives, support for encrypted headers and members, stable password-required/bad-password handling, and extraction gating based on encrypted member metadata.
- Password values use Zeroizing<String>, flow only through preview/extraction task captures, do not enter persistent settings or Automation history, and are cleared on archive path change and successful extraction. Existing safe-path, multi-volume/split rejection and output limits remain.
- Updated archive demand table and cross-platform logger. Static localization audit and locked offline macOS check passed; no tests, encrypted sample, GUI, or Windows/Linux target build/runtime was run. Next: migrate another archive format or a remaining legacy feature and continue the global runtime parity audit.

2026-11-14 ZIPX common-codec reader complete: enabled BZIP2, Deflate64, LZMA, and Zstandard reader features; preview and extraction inspect raw-entry encryption metadata and reject encrypted ZIP entries before decoding. Added simplified/traditional Chinese/English messages, macOS ZIPX UTI, and dependency-license records. Targeted rustfmt check, shell/plist checks, locale audit, diff check, and locked offline macOS cargo check passed; no archive sample, GUI/Finder, or Windows/Linux target validation was performed. Existing shell already supports egui + app-material, system/light/dark themes, left-aligned navigation, and all three requested languages; carry the same baseline to remaining pages. Next: LRZIP, Apple Archive, WIM, then continue whole-project platform parity.

Independent review preserved ZIP entry indices in extraction diagnostics while retaining localized error mapping. An initial filename-specific license-collector grep found no matches because the collector discovers files from active Cargo registry manifests; direct script review confirmed that behavior.

2026-11-14 WIM/ESD reader migration complete for this slice: added the pinned pure-Rust `burnout-wim` 3.4.1 reader, bounded resource preflight, localized all-image preview/extraction, separate output directories per image, macOS Finder type registration, and upstream license attribution. Resource ceilings are 64 images, 32 MiB lookup/chunk tables, 32 MiB metadata per image, 64 MiB cumulative expanded path strings pre-scanned before the upstream parser, 100,000 entries, and 100 GiB expanded data. Conflicting file/directory prefixes are rejected before extraction, and compressed resources are cached for validation by their full resource tuple rather than offset alone. Locked offline macOS cargo check, targeted formatting, shell/plist checks, three-language error-key audit, license comparison, and diff check passed. No tests, actual WIM/ESD samples, GUI/Finder, or Windows/Linux target builds were run. Next concrete archive work: LRZIP and Apple Archive, then encrypted/multi-volume gaps and continue the complete runtime parity audit.


## 2026-11-14 Apple Archive reader migration

- Added `.aar` detection and preview/extraction to unified Archives. macOS dynamically loads Apple's streaming archive API; other platforms show a localized macOS-only notice. The page continues to use the shared egui + app-material shell, persisted system/light/dark theme, left-aligned navigation, and simplified/traditional Chinese and English.
- The stream reader is bounded to 100,000 records, 256 header/blob fields per record, 4,096-byte individual paths, 64 MiB cumulative path strings, and 64 MiB aggregate non-file blob data, and 100 GiB expanded output. It rejects links/special entries, unsafe and duplicate/conflicting paths, handles only regular files/directories, rechecks the preview plan, and checks cancellation while streaming.
- A first `cargo check` found bad sibling module imports and an unused import; the narrower correction passed on retry. Independent review then added the cumulative path-string cap and rejected non-blob `DAT` fields on filesystem entries; the final locked check passed. Local `nm` could not open the Apple Archive install name as a disk file; runtime `ctypes.CDLL` loaded it and all 15 required symbols.
- Validation passed: locked offline macOS `cargo check --jobs 6`, targeted `rustfmt --check`, package script `bash -n`, both embedded plist parses and `.aar` document type presence, 23 three-language AAR key references, and `git diff --check`. No tests, `.aar` sample, GUI/Finder interaction, or Windows/Linux target build was run. Commit `f07cf099` was pushed to `origin/main` and verified as remote HEAD.


### 2026-11-14 Disk Maintenance localization complete
- Localized the unified Cleanup tab description and Windows Kudu TRIM panel controls, drive/status explanations, result prefixes, progress, relative time, and confirmation copy for simplified Chinese, traditional Chinese, and English. Drive labels, bus names, provider logs, and diagnostic details remain data. Preserved eligibility, administration, cooldown, confirmation, and operation-lock behavior.
- Independent review aligned discard-reason wording to app-core's strict greater-than-1-GiB recommendation threshold and removed duplicate introductory copy between the tab summary and panel card. The 67 referenced locale keys each have exactly three unique entries; targeted rustfmt, diff check, and locked offline macOS cargo check passed. Windows provider target and GUI/real TRIM operation were not validated.


### 2026-11-14 Disk Analyzer localization complete
- Localized the unified Cleanup navigation and Windows Kudu analyzer page in all three languages, including drive capacity, folder/file-type summaries, loading/progress/empty states, and worker outcomes. Dynamic drive labels, paths, extensions, and provider diagnostics remain unchanged. The folder treemap cache refreshes when language or resolved light/dark theme changes.
- Independent review replaced cascading placeholder substitution with a single-pass renderer so braces in drive labels/paths remain data, and added language/theme cache invalidation. Thirty-nine locale keys passed uniqueness, three-language, and placeholder parity audits; targeted rustfmt, diff check, and locked offline macOS cargo check passed. No tests, disk scan, Windows target compile, or GUI were run.


### 2026-11-14 Storage History localization complete
- Localized the Windows Kudu Storage History navigation, page copy, controls, states, comparisons, confirmations, and operation feedback in simplified Chinese, traditional Chinese, and English. The Cleanup navigation summary is separate from the detailed page description.
- Automation summaries are localized when recorded and contain only generic action/status/count information; paths, timestamps, and provider diagnostics remain data. Capture, daily scheduling, comparison, deletion, export, and operation locking are unchanged.
- Independent review passed: 93 referenced locale keys have three translations and matching placeholders; targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, real storage scan/deletion, Windows target compile, or GUI validation were run.


### 2026-11-14 File Shredder localization complete
- Localized Cleanup navigation, safety/limit copy, chooser and cancel controls, scan/shred progress and results, path review confirmation, error-detail cap, and Automation labels/summaries in simplified Chinese, traditional Chinese, and English. The exact destructive confirmation phrase is unchanged; paths and provider failure details remain diagnostic data.
- Scan, overwrite, cancellation, provider identity checks, selection clearing, and operation locking are unchanged. Independent review passed: 35 referenced locale keys have three translations and matching placeholders; targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, file scans/overwrites, Windows target compile, or GUI validation were run.


### 2026-11-14 Invalid Shortcuts localization complete
- Localized Cleanup navigation, scan guidance, drive controls, worker states, candidate counts, known fixed candidate/configuration reasons, quarantine feedback, confirmation wording, and Automation summaries in simplified Chinese, traditional Chinese, and English. The exact confirmation phrase is unchanged; drive names, paths, targets, and OS diagnostics remain data.
- Administrator checks, rescanning, target and full-file SHA-256 validation, recoverable quarantine, cancellation, and generation invalidation are unchanged. Independent review passed: 46 referenced locale keys have three translations and matching placeholders; targeted formatting and `git diff --check` passed. Locked offline macOS app check passed but excludes this Windows-only module; no tests, scan, quarantine, Windows target build, or GUI run was performed.


### 2026-11-14 Windows Kudu Registry Cleaner localization complete
- Localized fixed navigation/page copy, categories, risk and type labels, progress, confirmations, results, known errors, and Automation summaries for simplified Chinese, traditional Chinese, and English. Candidate issue text, registry paths, and provider diagnostics remain data.
- Preserved candidate eligibility, scan/fix/cancel flow, Kudu backup verification, confirmation and operation locks, and history behavior. Seventy-two referenced locale keys passed three-value and placeholder audits; targeted formatting, diff check, and locked offline macOS cargo check passed. Windows target compilation and runtime validation remain outstanding.

- Receipt-page audit used a guessed app-core source path that does not exist; no repository state changed. Resolve the actual module with `rg --files`, then continue reviewing the receipt data contract.


### 2026-11-14 Kudu cleanup receipt localization complete
- Localized Cleanup navigation and the receipt page: list states/origins, item summaries, detail counts/outcomes, retry/clear confirmations, loading states, export, and Automation summaries. Receipt IDs, timestamps, category names, paths, reason strings, and provider errors remain data.
- Preserved background loading, exact retry/clear gates, receipt persistence, pagination, retry cache, export, and share behavior. The 74 referenced locale keys have three values and matching placeholders; targeted formatting, diff check, and locked offline macOS cargo check pass. Windows-only page type-check and runtime validation remain outstanding.
- Audit notes: an initial app-core path guess was corrected by locating `kudu_history.rs`; the first rustfmt check found formatting changes at touched lines, then targeted formatting passed. A dynamic format template was changed to direct single-pass interpolation before validation.

- Kudu cleanup receipts localization committed as `4109a8c2` and verified on `origin/main`; unrelated `.DS_Store`, Xcode project deletions, and `security_ui.rs` remain unstaged. Cleanup navigation/overview, core scan-flow, and macOS orphan-review localization have since been completed and pushed; continue remaining fixed Cleanup copy and the feature-to-legacy parity audit.


### 2026-11-14 Cleanup navigation and overview localization complete
- Localized all Cleanup subtab labels and top descriptions for simplified Chinese, traditional Chinese, and English across common, macOS, and Windows routes. Dynamic trash names remain platform data.
- Twenty-seven referenced navigation/overview locale keys passed three-value and placeholder checks. Targeted rustfmt, diff check, and locked offline macOS app check passed. Page-specific controls remain for later localization slices; Windows branches were not target-compiled.


### 2026-11-14 Cleanup core scan flows localization complete
- Localized shared folder path and scan controls, progress states, result summaries, review actions, and confirmations for large files, duplicates, and empty folders in simplified Chinese, traditional Chinese, and English. Dynamic paths, file names, Trash names, and provider messages remain unchanged.
- Independent review found presentation-only edits. Sixty-six referenced catalog keys have three values with matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS cargo check passed. Committed as `b92df552` and verified at the same SHA on `origin/main`. Full Rust parity and Windows/Linux target/runtime verification remain outstanding.


### 2026-11-14 macOS orphan cleanup localization complete
- Localized the macOS orphan review guidance, scan states, candidate totals and warnings, fixed category names, and confirmation details in simplified Chinese, traditional Chinese, and English. App names, bundle IDs, paths, sizes, provider errors, and operation results remain unchanged.
- Independent review found presentation-only edits; candidate selection, signature/Team ID checks, identity revalidation, confirmation, locks, and Trash operations are unchanged. Eighty-nine referenced Cleanup UI catalog keys have three values with matching placeholders. Targeted rustfmt, diff check, and locked offline macOS app check passed. Committed and pushed as `9a767ef17e5c72a7d35f8bd6b9633de2d1ec781d`; the remote head was verified. Windows/Linux target checks and GUI/operation validation remain outstanding.

### 2026-11-14 macOS archive default-handler flow migrated
- Added the macOS-only `NSWorkspace` flow to the Rust Archives Material page for 22 bundle-declared supported archive UTIs. Existing handlers are skipped; unknown UTIs are reported and skipped; a system denial stops later prompts, matching the Swift flow. Added localized progress/result copy and serialized registration against archive/compression operations.
- Added a pinned-version MIT license fallback to the Cargo license collector for `block2 0.6.2`, `objc2-app-kit 0.3.2`, and `objc2-uniform-type-identifiers 0.3.2`. A temporary package collection confirmed all three receive the matching objc2 license; the pre-existing 46-package missing-license baseline did not increase.
- Validation: targeted rustfmt, 22-UTI bundle audit, five-key/three-locale placeholder audit, temporary license collection, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` pass. Independent review confirmed macOS-only gating and Swift registration semantics; no tests, GUI/System Settings, Finder dispatch, or Windows/Linux target build have been run. Committed and verified on `origin/main` as `709a8ed4`.

### 2026-11-14 macOS cache review localization complete
- Threaded the active UI language through the macOS-only cache review panel. Localized fixed controls, progress, summaries, filters, risk grades, cache categories, all 27 rule names, 10 cautions, Mole status framing, and count-only Automation action details. File names/paths, extensions, upstream module labels, raw Mole output, and system diagnostics remain runtime data.
- Targeted audit confirmed 94 dictionary keys have three translations with matching placeholders, all rule names, cautions, categories, and progress strings map to localized keys, targeted rustfmt and `git diff --check` pass, and locked offline macOS `cargo check --jobs 6 -p app-unified` passes with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. No tests, scan, Mole install/run, Trash operation, or UI validation were run. Committed and verified on `origin/main` as `76834f5d`.


### 2026-11-14 Finder Sync management entry migrated
- Added the macOS-only Finder extension management action to the Applications overflow menu using the pinned `objc2-finder-sync` binding and three-language catalog. Updated the existing integration demand/logger and kept the broad migration checklist open.
- Validation: locked offline `cargo check --jobs 6 -p app-unified`, targeted rustfmt, locale key check, and `git diff --check` passed. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain; no tests or Finder GUI/runtime validation were run.
- Error log: the first multi-file patch draft did not match the file’s legacy `objc2` import names; it changed nothing. Re-read the source and applied the change with the exact import context. The first task-plan patch likewise missed its long paragraph; no file changed, and the shorter uniquely anchored update was applied.
- Independent review: the Rust menu action invokes the same Finder Sync management API as the Swift source and is cfg-gated to macOS. It does not touch uninstall state, URL handling, or confirmation logic. Cargo debug linking succeeded. GUI visibility and actual System Settings/Finder activation remain unverified; no broader parity claim is made.
- ZIP AES slice validation note: the first offline Cargo check stopped during dependency resolution because the local registry index lacks `constant_time_eq`, newly required by `zip`'s `aes-crypto` feature. No source compile occurred. Retrying with network-enabled Cargo is needed to resolve the pinned feature graph and update Cargo.lock.
- Independent review then found the pinned `zip` 2.4.2 `by_index_decrypt` security warning: its cryptographic implementation is not correctness-reviewed and the docs say passwords may be compromised. AES HMAC validation occurs only at EOF while current extraction writes directly to final files, so this slice is not committed; asked the user to choose between disabling AES and migrating another feature, evaluating a different Rust ZIP reader, or accepting the current API risk. The host macOS `cargo check` had passed before this review; no tests or archive sample were run.
- User chose to retain AES with the pinned reader despite its warning. The final implementation must show the caveat in the password UI and stage encrypted output until EOF authentication succeeds; the reader's crypto code remains unaudited. Do not claim this is a security-reviewed AES implementation.
- Cross-target verification: local Rust sysroot contains only `x86_64-apple-darwin`; `rustup` is unavailable. Offline Linux target check first lacked cached `annotate-snippets 0.11.5`; the online retry fetched target dependencies and then failed with `E0463` because `x86_64-unknown-linux-gnu` `core`/std is not installed. Windows/Linux compilation remains unverified.
- Final implementation verification found one Rust ownership error: the staged AES output needed a mutable binding before flushing. The first locale-audit script also had shell quoting errors; it was replaced by a heredoc script and confirmed all seven relevant catalog keys have exactly three locale values. The license metadata scan was narrowed to the macOS target after the unfiltered offline scan requested uncached Android crates; all newly activated AES crates have package license files for the release collector.
- Independent review caught and fixed a preview contract mismatch: `zip` 2.4.2 returns `UnsupportedArchive(PASSWORD_REQUIRED)` before constructing an AES reader, so treating only `InvalidPassword` as expected would have rejected encrypted archives before showing their entry list. The preview now accepts both expected password-needed outcomes and maps the variant to localized copy.
- ZIP AES migration complete for this slice: ZIP/JAR/ZIPX previews detect AES entries while rejecting ZipCrypto; extraction shares the zeroizing password state, consumes streams to EOF, stages output inside a private OS-temp subdirectory (Unix 0700/0600), and publishes only authenticated entries without overwriting existing paths. Added three-language security disclosure and format/error copy plus dependency-license records. `rustfmt --check`, locale-key counts, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` pass. No tests, archive sample, GUI, Windows/Linux build or runtime verification were run.
- Final source inspection found that `zip` 2.4.2 returns EOF without checking the trailing AES authentication code when the encrypted payload length is zero. Added a size check using the AES salt/verifier/authenticator overhead and reject those entries with a localized message; updated demand/logger docs. After the correction, targeted formatting, eight-key/three-locale audit, `git diff --check`, and locked offline macOS Cargo check pass.
- Review and command corrections: an initial patch context missed after rustfmt changed formatting and made no edit; the exact current block was reread and patched. The first compile found a missing mutable binding and passed after correction. Two initial metadata/localization one-liners had shell/Python quoting errors; replaced with a macOS-filtered heredoc audit. The unfiltered offline Cargo metadata scan also requested uncached Android crates, so package metadata was correctly narrowed to `x86_64-apple-darwin`.

### 2026-11-14 Cleanup history share panel localization complete
- Localized the share dialog controls, privacy note, external title/caption, action feedback, and PNG save dialog file-type label in simplified Chinese, traditional Chinese, and English. Kept the existing share-card image's English brand/category artwork and external service names.
- Validation: 28 share catalog keys have three translations with matching placeholders; targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` pass. No tests, external share links, PNG save, clipboard use, or GUI validation were run.
- Independent review confirmed the change only threads the selected language into fixed panel copy; card rendering, file/clipboard operations, and URL composition remain unchanged. Committed and verified on `origin/main` as `d63ec80f`.

### 2026-11-14 Windows network cleanup localization complete
- Threaded the active language through the Windows Kudu network-cleanup panel and its Automation event summaries. Localized controls, safety notes, DNS probe results, cache categories/details, known provider warning wrappers, and operation outcomes in simplified Chinese, traditional Chinese, and English; user profile names, network names, interface names, addresses, and raw provider diagnostics remain unchanged.
- Validation: all 55 referenced catalog keys have three translations with matching placeholders; targeted rustfmt and `git diff --check` pass; locked offline macOS `cargo check --jobs 6 -p app-unified` passes with the existing Android dead-code and `block 0.1.6` future-incompatibility warnings. No tests, Windows-target build, network action, or GUI validation were run. Committed and verified on `origin/main` as `f5afdb5a`.

### 2026-11-14 C Cleaner Plus download organizer localization complete
- Threaded the current language through the Windows download-organizer UI and Automation summaries. Localized scan/filter controls, categories, provider-generated candidate guidance, progress/results, safety copy, reports, and operation history in simplified Chinese, traditional Chinese, and English. File paths, names, timestamps, provider diagnostics, and the exact English confirmation phrases remain unchanged.
- Validation: all 107 referenced catalog keys have three translations with matching placeholders; targeted rustfmt and `git diff --check` pass; locked offline macOS `cargo check --jobs 6 -p app-unified` passes with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. No tests, Windows-target build, deletion operation, or GUI validation were run. Committed and verified on `origin/main` as `8825a26c`.

### 2026-11-14 C Cleaner Plus disk-space page localization complete
- Threaded the active language through the Windows disk-space page. Localized scan and result copy, selection/mode controls, confirmation, safety warnings, reports, and common fixed provider states/diagnostics in simplified Chinese, traditional Chinese, and English. Paths, names, and system-native error details remain data; the exact provider confirmation phrases remain unchanged.
- Independent review confirmed scan eligibility, identity checks, selection limits, cancellation, delete sequencing, and report ordering are preserved; report entries now store typed outcomes so they can be rendered in the active language. All 140 referenced locale keys have three values with matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The Windows-only panel/route was not compiled by this macOS check. No tests, disk scan, delete operation, Windows target build, or GUI validation were run. Committed and verified at the same SHA on `origin/main`: `23b48f79`.

### 2026-11-14 C Cleaner Plus soft-link page localization complete
- Threaded the active language through the Windows soft-link workflow and Automation summaries. Localized recommendations, manual path form, link modes, review/safety copy, progress/results, history, and recognized fixed provider messages in simplified Chinese, traditional Chinese, and English. Paths, filenames, native error details, and exact confirmation phrases remain unchanged.
- Independent review confirmed source/target validation, local-only automatic target restriction, permission checks, exact source confirmation, cancellation, background operation, journal/resume behavior, and undo boundaries are preserved. The single-pass template renderer keeps braces and placeholder-like text in runtime paths intact. All 176 locale keys have three values with matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The Windows-only panel/route was not compiled by this macOS check. No tests, filesystem scan, link creation/removal, Windows target build, or GUI validation were run. Committed and verified on `origin/main` as `63bf57ad`.
- Cache-panel localization patch attempt 1 did not apply because its struct-field context differed from the expected order; no source was changed. Re-read the exact field block and split the patch into smaller context-specific edits.
- Cache-panel locale catalog patch attempt 1 did not apply because the chosen anchor lines were not adjacent in `language.rs`; no catalog source was changed. The exact insertion point was inspected and the catalog update is being split into smaller groups.
- Cache-panel Automation-summary patch attempt 1 also missed the current formatted event block and made no source change. I will update the summary string and its parser using exact text replacements after verifying those current lines.
- First formatting pass caught an unclosed delimiter at the boundary where cache-localization helpers were inserted before `prepare_softlink_action`; no formatter or locale audit completed in that command. Inspecting and correcting that exact function boundary before retrying.


### 2026-11-15 C Cleaner Plus cache migration localization complete
- Threaded the active language through the Windows cache-migration page and Cleanup route. Localized controls, all 20 preset names/reasons, categories, recognized provider messages, progress, typed statuses, scan/migration summaries, and Automation actions/details in simplified Chinese, traditional Chinese, and English. Paths and native diagnostic payloads remain data; exact confirmation phrase and operation flow are unchanged.
- Independent review caught and fixed an off-by-one slice in the single-pass template renderer so unknown brace placeholders are preserved without indexing past the end. Summary counts are derived from typed results and match the provider's success/failure/cancelled/not-started calculation.
- Validation: all 144 referenced locale keys have three translations with matching placeholders; targeted rustfmt and `git diff --check` pass; locked offline macOS `cargo check --jobs 6 -p app-unified` passes with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows-only page is excluded from the macOS build; Windows standard-library target is missing and rustup is unavailable. No tests, scan, migration, or GUI validation were run. Committed and verified on `origin/main` as `a80399d0`.


### 2026-11-15 C Cleaner Plus rule estimate localization complete
- Threaded the active language through the Windows rule-estimate page and Cleanup route. Localized read-only/safety-limit copy, controls, progress and total summaries, typed statuses, empty state, and recognized provider details in simplified Chinese, traditional Chinese, and English. Rule names, paths, and native error text remain data; auto-estimate, cancellation, limits, and no-cleanup behavior are unchanged.
- Validation: all 60 referenced locale keys have three translations with matching placeholders; targeted rustfmt and `git diff --check` pass; locked offline macOS `cargo check --jobs 6 -p app-unified` passes with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows-gated panel is not type-checked by this host target. No tests, scans, or GUI validation were run. Committed and verified on `origin/main` as `e89e10c5`.
- Downloads Review provider lookup command initially used nonexistent flattened file paths; no source changed. Locate the actual module paths through `rg --files` and inspect the typed provider contracts before editing.

### 2026-11-15 Windows Downloads Review localization complete
- Threaded the active language through the Windows Downloads Review UI and both Automation history-drain paths. Localized fixed page copy, safety scope, filters, results, confirmations, recognized provider errors, history actions, and count-only history summaries in simplified Chinese, traditional Chinese, and English. File names, directory/recovery paths, and native diagnostic details remain runtime data; `TRASH-SELECTED-DOWNLOADS` is unchanged.
- Independent review confirmed incomplete downloads/directories/reparse points/hard links remain excluded; scan limits, selection invalidation, pagination, cancellation, scan-session/file identity checks, Recycle Bin staging/restoration, and busy gates are unchanged. Restored the original MB display and full failed-recycle recovery explanation in the localized copy.
- Validation: all 107 locale keys have three translations with matching placeholders, all 32 fixed provider messages map to localized copy, targeted rustfmt and `git diff --check` pass, and locked offline macOS `cargo check --jobs 6 -p app-unified` passes with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows provider/target and actual GUI/Recycle Bin operations were not verified; no tests, scans, or recycle operations were run.
- Audit corrections: the first locale audit treated egui ComboBox IDs as missing translation keys and did not account for rustfmt-split message/key pairs; the corrected audit filters the three IDs and parses tuple pairs. A whole-file formatter check also surfaced unrelated formatting differences in legacy sections of `cleanup_ui.rs` and `main.rs`; those sections were left untouched and the edited panel alone was formatted.
- Committed and pushed as `f7adce8c`; `HEAD`, `origin/main`, and `git ls-remote` all report the same SHA. The previously accepted ZIP AES migration commit `75fac3ce` is an ancestor of the remote head.


### 2026-11-15 Windows Kudu uninstall-leftovers localization complete
- Threaded the selected language into the Windows uninstall-leftovers review, confirmation, candidate details, and result copy. Localized fixed provider diagnostics and Restart Manager lock hints, including omitted-process counts; paths, process names, and native error details remain runtime data. Scan-session checks, candidate selection, confirmation, busy gates, identity revalidation, and Recycle Bin flow are unchanged; the page has no Automation history flow.
- Independent review caught that sharing-violation hints appended to recycle errors bypassed the initial fixed-error mapper. Added suffix-aware localization and a distinct three-language string for the omitted-process count. All 127 referenced locale entries have three values with matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` pass with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows-only route/provider is excluded from the macOS check; no tests, scan, recycle operation, or GUI validation were run.
- Committed and pushed as `6ffd978b`; `HEAD`, `origin/main`, and the remote branch hash match.


## 2026-11-15 Scheduled Cleanup localization
- Localized task states, one-time/daily/weekly/monthly/system trigger summaries, multiple triggers, weekday names, start boundaries, repetition intervals, provider validation errors, and Automation event action/target/result strings in simplified Chinese, traditional Chinese, and English. Dynamic task names, paths, OS error details, and provider payloads remain data.
- Preserved task create/migrate/run/delete confirmation tokens, command validation, provider calls, operation flow, task selection, and log-reading behavior. The schedule formatter now splits multiple backend trigger summaries independently before joining them in the selected language.
- Validation: all 149 referenced locale keys exist exactly once with three values and matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows-gated UI/provider is not type-checked by this macOS target. No tests, GUI, scheduler operation, or Windows target build was run.
- Committed and pushed as `dad988dd`; local `HEAD`, `origin/main`, and remote `main` were verified at the same commit.

### 2026-11-15 Windows Kudu disk repair migration
- Added a Windows-only unified Cleanup tab for the existing DISM/SFC/CHKDSK provider. The Material panel retains read-only tool/admin preflight, separate confirmation per tool, background execution, progress, outcome/reboot status and expandable logs; the shared Cleanup operation lock includes it. Fixed UI and recognized provider messages use all three locales.
- User confirmed ZIP AES should remain despite the current zip API risk; recorded that decision while preserving existing disclosure and authenticated output flow.
- Validation: new panel passes targeted rustfmt; static audit found 43 disk-repair locale keys with three values and matching placeholders (45 including Cleanup tab/overview); `git diff --check` and locked offline macOS `cargo check --jobs 6 -p app-unified` pass with existing Android dead-code and `block 0.1.6` future-incompatibility warnings. The Windows standard-library target is absent from `/opt/local`; Windows-only source is not type-checked by this host build. No tests, GUI, or DISM/SFC/CHKDSK commands were run.
- Independent review checked every Cleanup tab match, host busy exclusion, platform provider binding, tool command contracts, confirmation gates and locale mapping. A broad `rustfmt --check` exposed existing formatting differences in `main.rs`, `cleanup_ui.rs`, and unrelated modules; only the new panel was formatted, leaving unrelated source untouched.

### 2026-11-15 Windows Compute Sharing migration
- Added a Windows-only unified Material page using the existing ComputeSharingProvider; preflight remains read-only and starts on entry, while installation requires the unchanged INSTALL-HTCONDOR phrase, checkbox confirmation, valid node role/manager, and a passing preflight; the provider rechecks architecture and administrator rights before installation.
- Kept download, checksum verification, MSI properties, service/firewall changes, logging, and restart outcome in the existing Windows provider. The UI shows worker progress, errors, hash and log paths; it does not add cancellation to the non-cancellable MSI phase. Changing role or manager clears the user confirmation.
- Validation: locked offline macOS cargo check --jobs 6 -p app-unified, targeted rustfmt, locale reference/placeholder audit, and git diff --check pass. Existing Android dead-code and block 0.1.6 future-incompatibility warnings remain. The Windows-gated page/provider is not type-checked by this macOS target; no Windows target, tests, GUI, network download, or MSI operation was run.

- 2026-11-15: Added the Windows User Data Migration Material page to app-unified, reusing the existing provider. Preserved the local-root entry preview gate, read-only manual preview, same-target exact `MOVE-USER-DATA` apply gate, copy/hash/registry/source cleanup contract, background execution, and shared busy lock. Added three-locale labels and provider error framing; target changes clear stale preview and confirmation. Verified locale references/placeholders, targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check`; Windows-only code was not target-compiled, and no tests, GUI, or migration operation ran. Next: audit and migrate Windows Software Move.

- 2026-11-15: Added Windows Software Move to app-unified with read-only software-directory scanning, allowlisted portable migration, manifest restore, background workers, shared busy locks, three-language UI and count-only Automation summaries. Preserved D:-only portable apply, exact `MIGRATE-TO-D`/`RESTORE-MIGRATION` gates, pre-apply re-audit, provider SHA-256/quarantine/manifest behavior, and restore retention of the destination copy. Targeted rustfmt, locale/placeholder audit, `git diff --check`, and locked offline macOS app check passed; shared page modules were included in the host type check, while Windows-only main wiring/providers were not. No tests, GUI, migration, or restore ran.
### 2026-11-15 Windows Kudu software updater unified migration
- Migrated the legacy Windows software-update workflow into a new unified Packages tab backed by the existing Kudu provider. Added saved manager/ignore preferences, default-manager handling, severity/search filters, sorting, ignore/restore, up-to-date display, batch confirmation/progress, partial failure retention, and Kudu plus privacy-minimized Automation history.
- Independent review caught that switching tabs could allow the existing Windows package-manager operation to overlap with the new updater. Added a dedicated legacy package-manager busy predicate and included in-flight history writes in the updater host lock.
- Targeted rustfmt, staged/unstaged diff checks, and `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. macOS host check does not compile Windows-gated route/provider wiring; no tests, Windows target build, actual package update, GUI, or history write was run.
- Committed as `2ae951b12719761e3e5a7e3f37fa22155c812df2` and pushed to `origin/main`; local and remote branch tips matched. Excluded pre-existing `.DS_Store`, Xcode project/workspace deletions, and `security_ui.rs` changes.
- Command correction: Cargo rejected Gradle-only `--max-workers`/`--no-parallel` flags before starting; reran with Cargo's supported `--jobs 6` and it passed.

### 2026-11-15 Windows association restore unified migration
- Added the missing Windows association-reset route to app-unified and reused the existing provider contract for confirmation, registry snapshots, rollback, and Explorer refresh. Localized fixed content and added shared busy locks plus count-free Automation records.
- Validation: 15 locale keys, targeted rustfmt, diff checks, and locked offline macOS `cargo check` passed. Windows route/provider typing and real registry behavior remain unverified; tests and GUI were not run.
- Committed and pushed as `95328a201cdc6e2b1cb1097b10f6009adf5e7903`; remote head matched. Existing `.DS_Store`, Xcode project/workspace deletions, and `security_ui.rs` edits remained unstaged.
- Whole-route audit now identifies the static Kudu About/attribution page as the next missing app-unified route. Its upstream version, pinned commit, URLs, and local MIT copy are available in the legacy module and repository.

### 2026-11-15 Kudu About route migration
- Added the missing Windows Kudu About route to app-unified as a read-only Material page. Preserved Kudu 3.8.0, the pinned upstream commit, all five source/license links, and the existing repository MIT-copy path; localized fixed labels in all three languages.
- Validation: the local Kudu MIT license copy exists; 15 referenced locale keys have matching three-language values/placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Windows-gated navigation wasn't type-checked on this Mac host; no tests or GUI run.

### 2026-11-15 Whole-project route/release audit started
- The active source inventory still includes the original Swift app tree under `OSXUtility/`, C# native material/launcher helpers under `scripts/native/`, and PowerShell runtime/maintenance scripts. The repository also contains separate `runtimes/app-ui` and `runtimes/app-unified` crates. Next inspect only active release/package entry points and route registration to distinguish remaining shipped legacy UI from embedded/provider tooling; keep release selection unchanged until that audit is complete.
- Further route tracing confirmed that old Windows page variants are grouped through seven category/workspace registries, while the unified app has corresponding consolidated pages and tabs. The Swift performance overlay and Sparkle update flows already have Rust implementations; do not count them as missing based on source filenames. The checked-in archive backlog and release-entry mismatch are confirmed next audit targets.
- Screenshot capture includes selection, annotation, pinning, OCR, copy/save paths in the unified module, so the Swift screenshot view is not an apparent route omission. Continue tracing the Rust release orchestrator and old category-to-workflow mapping; no route changes have been made during this audit.
- The legacy-to-unified route audit found Windows file-association restore still exists only in `app-ui`; its Rust provider is already present and has an exact-confirmation contract. Migrate this route into app-unified next, then resume the route audit. Do not switch Windows release selection during this slice.
- Provider review confirms it captures fixed registry snapshots before writes, applies the existing list of 21 association values, removes current-user overrides through the snapshot restore path, rolls back on failure, and broadcasts Explorer association changes. The unified page can call this existing provider without reimplementing registry edits.
- Inspection typo: one audit command referenced `features/system/kudu_settings_ui.rs`; the actual module is `kudu_settings_panel.rs`. No file changed from that failed read.

### 2026-11-15 Windows file-association restore migration
- Added a dedicated Windows-only route and Material page for restoring common Windows file/Explorer associations. The UI passes the provider's exported `RESTORE-EXPLORER-ASSOCIATIONS` token and calls the existing `restore_default_explorer_associations`; registry writes and safety behavior remain in the provider.
- Preserved the checkbox plus exact-token confirmation, current-user reset warning, snapshot-before-write and rollback behavior, asynchronous execution, and fixed success/failure Automation summaries. Added the panel to global Windows software/system and Cleanup busy locks. Localized all fixed UI and known provider result wrappers in three languages while keeping native diagnostics visible.
- Validation: 15 referenced locale keys have three translations and matching placeholders; targeted rustfmt, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. macOS check does not type-check the Windows-gated main route/provider call; no tests, Windows target build, GUI, registry restore, or Explorer notification were run.
- Review corrections: the first busy-lock patch hit only the Cleanup lock; added the panel to the global Windows software-operation predicate too. The first locale script accidentally treated the panel module name as a catalog key; corrected the extraction and audited 15 actual string keys. Initial formatting check reported only rustfmt differences, which were applied to the new module. Two patch drafts missed the current logger/language anchor and changed nothing; reread the exact context and applied the additions.


### 2026-11-15 Windows Kudu schedule migration
- Added the missing Windows Kudu schedule page to unified Automation. It reuses the existing schedule store/runtime and legacy Rust runner; supports create/edit/duplicate/enable/disable/delete/run-now, presets, all nine legacy selectable task types, conditions, cleaner subcategory scope, runtime state and three-language copy.
- Review corrections retained the legacy preset defaults, gated mutations until the initial load succeeds, normalized day values when changing frequency, and added schedule execution to shared Cleanup/Security/software operation locks while excluding the scheduler from its own host-busy signal.
- Validation: 112 locale keys have three values with matching placeholders; targeted rustfmt, `git diff --check` and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. Windows-only wiring is not type-checked because this host lacks the Windows target. No tests, GUI, schedule writes, or maintenance tasks were run.


### 2026-11-15 Unified Activity route
- Added Activity navigation and a Material page showing the newest 40 persisted action records (action, target, summary, timestamp) from the existing unified Automation state. Added simplified/traditional Chinese and English copy; surfaced the existing Automation load error if present. Kept the original Automation history entry.
- Follow-up: app-unified now has a shared TaskEvent center, but only installed-app scanning and WindowsClear operations currently publish task events. Instrument the remaining background operations in later slices; task snapshots are session-only.
- Validation: four page/navigation keys have three translations with matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing warnings. No tests or GUI were run.


### 2026-11-15 WindowsClear unified Cleanup migration
- Added a Windows-only Rust Material subtab and panel to unified Cleanup, reusing the existing scanner, journaled migration/restore, settings, process snapshot and open-resource search providers. Retained editable scan sources and copy settings, 10% first-level candidate scan, incomplete-scan reporting, lock-process preview with protected-process exclusion, exact process termination/migration/restore/history removal confirmations, destination merge warning, pause/resume/stop-after-current, history grouping and batch restore.
- Added 59 panel entries and 2 Cleanup subtab/overview entries in Simplified Chinese/Traditional Chinese/English with matching placeholder sets. The panel is polled from the app update loop so its channels continue draining and global busy locks release when the user navigates away. Candidate/destination edits clear stale confirmations.
- Review found and fixed a borrow conflict in process termination and a moved history ID reused by another row action. A temporary whole-provider host build was not viable because the Windows provider crate uses Windows-only `std::os` paths; after isolating provider initialization, the panel UI state code type-checked on macOS.
- Validation: targeted `rustfmt`, 61-key locale/placeholder audit, `git diff --check`, locked offline macOS `cargo check --jobs 6 -p app-unified`, and temporary host type-check of the provider-independent panel logic passed. Windows provider initialization, Windows-gated Cleanup subtab/locks, Windows API, GUI, tests, actual migration, and restore were not verified.
- Review follow-up made the existing-target warning explicit about same-path overwrites and partial destination updates; changing the selected process set now clears old termination confirmation, phrase, and result. Committed as `28a2443b` and pushed; `origin/main` matched `HEAD`. Full Rust parity remains active. Windows release entry remains legacy pending broader feature coverage. Next: expand task event reporting and continue the whole-project parity audit; keep unrelated `security_ui.rs`, Xcode deletions, and `.DS_Store` changes out of feature commits.


### 2026-11-15 Activity TaskEvent stream first integrations
- Added a session-level receiver, reporter, operation handle and bounded snapshot center on the existing app-core `TaskEvent` contract. Activity now shows active/recent tasks with localized status, progress and elapsed time, while keeping the persisted ActionEvent list separate.
- Instrumented cross-platform installed-app scans and WindowsClear candidate/lock/process/migration/restore work. Other unified background work remains to be instrumented; current task snapshots are not persisted.
- `cargo check --locked --offline --jobs 6 -p app-unified`, 31-key locale/placeholder audit, targeted formatter, whitespace check, and temporary WindowsClear panel host type-check with provider stubs passed. Provider construction and Windows API remain unverified on this macOS host. No tests or GUI were run.

### 2026-11-15 Archives TaskEvent integration
- Added Activity lifecycle reporting for archive preview, compression-input preview, extraction, and ZIP/TAR.GZ compression. Extraction/compression sample the existing progress snapshot and report bounded percentage updates; the original page cancellation tokens still control those operations.
- Preserved WinZip AES and the user's accepted zip 2.4.2 API risk decision. No archive crypto, password, or output-staging code changed.
- Validation: 27 Activity task keys have three translations and matching placeholders; language leaf rustfmt check, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing warnings. The monolithic `main.rs` rustfmt check proposes broad baseline reorder/format changes; none were applied. No tests, archive samples, GUI, or real compression/extraction were run.

### 2026-11-15 Hosts TaskEvent integration
- Instrumented Hosts source preview, update, and integrity inspection in Activity; reused localized preview counts and integrity statuses. Worker disconnects now finish the task with a localized failure, and integrity findings remain successful check outcomes.
- Reused existing Hosts backup, authorization, source/content verification, and write flows. No system Hosts changes were performed.
- Validation: 35 Activity task keys have three translations and matching placeholders; language leaf rustfmt check, `git diff --check`, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed with existing warnings. No tests, GUI, network request, or Hosts update were run.

### 2026-11-15 Activity cancellation controls
- Added a cancellation registry shared by task handles and reporters. Activity can request cancellation only for tasks that supply a live token; current support covers archive extraction/compression and WindowsClear migration/lock scan. Reporter completion/drop removes registrations.
- Reused `app-core::CancellationToken` for Archives and retained existing operation cancellation checkpoints. Added localized cancel and request-pending states.
- Validation: 37 Activity task keys have three translations and matching placeholders; task leaf rustfmt, whitespace check, and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed. No GUI cancellation or tests were run.
- Prior slices are pushed: Archives Activity instrumentation `3672523e`; Hosts Activity instrumentation `63132484`; each remote ref was verified against local `HEAD` at completion.


## 2026-11-15 Multi-volume RAR extraction
- Extended the existing `rars` 0.12.4 reader to assemble `.part1.rar` and legacy `.rar/.r00` volume sets, fold split fragments into logical entries, and stream extraction with existing path/output safety, cancellation, and progress checks. The first volume is required. Sets are capped at 64 parts, 1 TiB of combined input, 200,002 aggregate headers, and 16 MiB aggregate headers; expanded output remains capped at 100 GiB.
- Updated the three-language Archives description and volume error messages. WinZip AES and the user's accepted current `zip` API risk remain unchanged.
- Targeted formatting, all 17 referenced RAR error translations, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, archive samples, GUI, or Windows/Linux target validation were run.

## Session: 2026-11-15 Downloads Activity and LRZIP review

- Connected Downloads engine startup, user-requested refresh, adding links/torrents, and pause/resume/remove actions to the shared Activity stream. Automatic one-second RPC polling creates no Activity entries; shared summaries contain only generic localized outcomes.
- Eight new task titles/stages have simplified Chinese, traditional Chinese, and English entries. Targeted `rustfmt --check`, an eight-key triple-language audit, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, aria2 operations, GUI, or Windows/Linux target validation were run.
- LRZIP remains deferred: no in-process Rust reader was found, and official libarchive maintainers say its LRZIP/GRZIP filters always execute external programs. Documented this constraint in the tracked migration demand/logger. The broad Activity stream and whole-project migration remain incomplete.
- Committed this slice as `7f9464bb` (`Report Downloads operations in Activity`), pushed `main`, and verified `origin/main` resolves to the same commit. Existing `.DS_Store`, Xcode project deletions, and `security_ui.rs` edits remain untouched and uncommitted.

## Session: 2026-11-15 Windows App Space localization

- Localized the unified Windows application-cache page's fixed interface, status/result/receipt text, and all seven native-maintenance impact descriptions in Simplified Chinese, Traditional Chinese, and English. Kept names, paths, provider diagnostics, command output, and exact confirmation phrases intact.
- Audited 76 referenced locale keys, ensuring each has three translations with matching placeholders. Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The Windows-only panel and route are excluded from this host build; no Windows target compilation or GUI was run.
- ZIP AES remains enabled with the user's accepted current `zip` API risk.

## Session: 2026-11-15 Windows App Space Activity

- Connected cache scanning, selected-item recycling, and all seven native maintenance actions to the shared Activity task stream. Scan and maintenance events reuse the existing cancellation tokens; recycle remains non-cancellable because its provider API offers no cancellation handle. Event summaries contain counts and bytes only.
- Audited 84 App Space locale references and matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. Windows-only module/type checking and runtime UI remain unverified on this host.
- Committed the App Space Activity slice as `da4e222b` and pushed to `origin/main`; the remote ref matched local `HEAD`. Existing `.DS_Store`, Xcode project deletions, and `security_ui.rs` changes remain untouched and uncommitted.


## Session: 2026-11-15 Process Management Activity

- Connected process/open-resource search and confirmed process-tree termination to Activity. Search shares its existing cancellation token with Activity cancellation; summaries include counts only, while the existing confirmation and process safety checks remain unchanged. High-resource scan/remediation remains an explicit follow-up.
- Seven new task keys passed the three-language placeholder audit, targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified`. The Windows-gated panel is excluded from host compilation; no tests, Windows build, or process operation was run.


## Session: 2026-11-15 High-resource Process Management Activity

- Added Activity reporting for high-resource scans, directory/persistence previews, and confirmed remediation. Activity cancellation shares the preview token and forwards cancellation to the existing scanner API; remediation remains correctly non-cancellable. Summaries contain counts only.
- Sixteen process-management Activity keys passed the three-language placeholder audit; targeted panel `rustfmt --check`, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` passed. The host check compiles both cross-platform panel modules but excludes Windows route/provider wiring. No tests, Windows target build, or process operation was run.

## Session: 2026-11-15 Unified Rust source ownership

- Moved the engine-preference model into `app-core` so both UI crates use one shared contract. Moved the Kudu schedule runner's canonical source into `app-unified`; the legacy `app-ui` includes that same source for compatibility. No `app-unified` source-path import now points into `app-ui`.
- Preserved WinZip AES under the user's accepted current `zip` API risk; this is not a separate security review.
- Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The Windows-gated schedule runner and legacy Windows UI were not target-compiled; no tests or schedule operations were run.
- A first plan update script used a stale checklist anchor and exited before writing; this update re-anchored to the current checklist and Next Step sections. Continue the full migration and parity audit.

## Session: 2026-11-15 Kudu Malware Protection localization

- Localized the Kudu Malware Protection panel's fixed controls, quarantine/allowlist descriptions, confirmation dialogs, severity/source labels, progress-independent result summaries, and restore/action result framing in Simplified Chinese, Traditional Chinese, and English. Exact destructive confirmation phrases, filenames, paths, and scanner/provider diagnostics remain data and are preserved.
- Audited 103 referenced locale keys and matching placeholders; targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` passed. The shared panel module was compiled on macOS; Windows-only page routing/provider construction was not target-compiled. No tests, scans, quarantine operations, or GUI validation were run.
- The first locale-audit script counted each key name as an extra translation; corrected the audit to parse values after the match arm and it passed. One broad patch context had moved after earlier edits and made no changes; smaller anchored patches completed the same work. Continue whole-project parity and localization work.

## Session: 2026-11-15 Windows System Audit unified integration

- Added the existing Windows read-only System Audit to the unified Overview, with separate scan-only and scan-plus-report actions. The report action reuses the existing Windows JSON/Markdown/CSV writer; cleanup candidates remain preview-only.
- Added resource, Defender, OS, inventory, cleanup-summary, and report-path presentation with bounded detail lists (500 installed applications; 200 migration candidates and cleanup files). Install/source/target paths reuse core user-profile redaction. Localized fixed UI and Activity text for all three supported languages; Activity summaries exclude paths and provider details.
- A 67-key three-language/placeholder audit, targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. This host compiled the shared panel but not Windows-only provider construction. No tests, audit run, report writes, or GUI checks were performed.
- A whole-entrypoint `rustfmt` invocation initially reformatted neighboring module files; those changes were restored immediately. Only the intended audit panel, Overview route, language catalog, and main wiring remain in the feature diff.

## Session: 2026-11-15 pi-rust integration

- Pinned pi-rust 0.24.0 at `668d7d7b570954715f7781bf22e005ad83d51b2e`, added all eleven crates through `app-agent`, retained the upstream MIT/NOTICE texts, and created the full crate/CLI mapping demand.
- Added a localized Material model catalog page using upstream `provider::catalog_all()` with background loading, filtering, and API/context/input/reasoning summaries. No model calls, secret display, or agent tool runs are wired yet.
- Initial Cargo fetch stalled because the shell had no HTTPS proxy environment; using the observed local proxy allowed fetch. Cargo resolution then exposed `ignore 0.4.34` versus upstream `globset 0.4.15`; pinned `ignore 0.4.23`, matching upstream lock, and documented the compatibility cost.
- `cargo check --locked -p app-unified` passed on macOS. Targeted formatting for the new Rust files, locale key audit, `git diff --check`, and upstream license/notice SHA-256 checks passed. No tests, GUI check, model request, or Windows/Linux build were run. Continue remaining pi-rust UI/service integration per `task_plan.md` and the demand matrix.
- Follow-up adds default provider/model selection and API credential add/remove controls. It uses pi-rust settings/auth APIs asynchronously, displays stored status only, masks key input, and zeroizes the UI and loaded credential buffers. The UI states that `auth.json` is unencrypted (0600 on Unix only); provider resolution is not yet connected to an in-app agent session.
### 2026-11-15 Windows Rootkit Audit Activity integration
- Connected the existing Windows rootkit audit worker to the shared Activity task stream. It reports localized start/stage and maps the provider's typed result to success, partial, or failure with a count-only summary; finding names, paths, descriptions, and diagnostics are not copied into Activity.
- Added three-language Activity strings and updated the cross-platform demand document plus a dedicated logger. Preserved the provider's existing read-only behavior and its lack of progress/cancellation support.
- Validation: four locale entries checked for three values and matching placeholders; targeted `rustfmt --check`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed. The first host compile exposed two imports used only by the Windows cfg; those imports are now gated, and the final compile has no new app-unified warnings. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests or scan were run; Windows target/runtime behavior is unverified.
- A patch draft used stale planning-file context and made no changes; re-applied it against the current exact text.

## Session: 2026-11-15 pi-rust retry and compaction
- Added a chat retry action backed by `AgentSession::retry`; the UI retries the last user turn in a separate assistant bubble and allows retry after restored, completed, or failed turns.
- Added explicit session compaction backed by `AgentSession::compact(None)`. The UI discloses possible API charges, shows a busy state, prevents conflicting operations, and reloads persisted transcript/session/usage data on completion. Failures are generic and release busy state.
- Added Simplified Chinese, Traditional Chinese, and English labels/status/error text; updated the demand matrix and integration logger. Export/fork, credential-safe export, tools/approval, extensions, advanced inputs, and remaining CLI/harness areas are still open.
- Targeted `rustfmt --check`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, model request, GUI, or Windows/Linux validation were run.
- Review refinement: upstream retry can append another assistant response for the same last user turn, so the UI shows a separate bubble and completion reloads the persisted tip chain; streamed text remains a fallback if that read fails. A failed retry command leaves the existing transcript intact.

## Session: 2026-11-15 pi-rust history tree navigation correction
- Independent API review found the preceding `AgentSession::fork(label)` integration was unsafe: the pinned helper calls `navigate_tree(None, ...)`, and JSONL `move_lane(None)` sets the active leaf to empty; the helper also ignores its label. The prior fork UI has been replaced by explicit entry-ID history-tree browsing and navigation; independent-session fork remains open.
- The Material chat page loads entries and saved labels, filters/selects a history point, and navigates through `AgentLane::navigate_tree(Some(entry_id), ...)`. Later entries remain available. Retry is enabled only when the active ancestry's latest user entry is also the global latest user entry, matching upstream `AgentSession::retry()` behavior.
- Navigation disables conflicting operations, refreshes transcript and usage on success, and uses generic localized failure copy without claiming storage state after a failed navigation. Simplified Chinese, Traditional Chinese, and English copy is included.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, model request, GUI, or Windows/Linux validation were run.

## Session: 2026-11-15 pi-rust conversation export
- Added Material chat controls for Markdown, HTML, and JSONL export with a platform save dialog; delegates formatting to upstream `AgentSession::export` and performs the write on the session worker.
- The selected extension is enforced, and the UI blocks session mutations while export is running. The interface discloses that export contains transcript and entry metadata and asks users to check sensitive content before sharing; provider credentials and settings are not exported by the upstream exporter.
- Added localized format/filter, progress, destination, success, failure, and privacy copy in Simplified Chinese, Traditional Chinese, and English; updated the demand matrix and integration logger.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, export-dialog interaction, model request, GUI, or Windows/Linux validation were run.

## Session: 2026-11-15 pi-rust independent session fork
- Added a session-selector action backed by upstream `Args::fork` and `cli::session::build`, which creates a new JSONL session from the current main-lane branch and preserves the source session.
- Replaced the worker's current AgentSession, event receiver, and reload context only after the fork is built and its transcript can be read; refreshed the selected session ID, model, usage, and session list. Conflicting operations are disabled while forking.
- Added localized Simplified Chinese, Traditional Chinese, and English copy; updated demand and integration records. The unsafe upstream `AgentSession::fork(label)` remains unused; it navigates to None and empties the JSONL leaf.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, fork interaction, model request, GUI, or Windows/Linux validation were run.

## Session: 2026-11-15 pi-rust thinking levels
- Added a per-session thinking level selector backed by `AgentSession::thinking_level` and `set_thinking_level`, limiting choices to the current model's supported levels.
- Ready/fork/model-change state now uses the actual session model and thinking level. Writes clear their pending state on either success or failure, and other operations remain disabled while a level change is pending.
- Added a localized cost/latency tooltip and Simplified Chinese, Traditional Chinese, and English copy; updated the demand matrix and integration logger.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, live API request, UI, or Windows/Linux validation were run.


# 2026-11-15 pi-rust queue slice

- Reopened the current shared plan and verified that the prior queued-message patch was not present in the working tree.
- Current chat worker drops all commands other than abort/shutdown while an agent turn is active; the UI has no pending-message queue model yet. Upstream source is pinned at `/tmp/OSXUtility-pi-rust-668d7d7b`.
- Existing unrelated user changes are `.DS_Store` files, deleted Xcode project files, and `runtimes/app-unified/src/features/security/security_ui.rs`; keep them out of this slice and any commit.
- One attempted apply_patch used a missing planning-file heading; no source files were changed by it. Record findings/progress by append-only writes.
- The first queue-slice cargo check found the new public queue types were not re-exported by `app-agent`; added the facade exports and the next check passed. Review also added guards so queue acknowledgements cannot cause duplicate sends/session switches and queue failures do not stop the active response.
- Next: wire text steer/follow-up/clear plus queue snapshots, localize all three languages, update demand/logger docs, run formatter + locked offline check (no tests), review, commit, push.
- Queue slice implementation is now connected end to end: public chat queue types/events/commands, active and idle worker handling, initial/consumption/completion snapshots, Material queue panel, draft preservation until acceptance, clear action, and tri-language copy. Demand matrix and integration logger now record the slice and remaining limits.
- Independent review added pending-operation guards to reconnect, model/session controls, and normal send; queue failures do not reset streaming state. Rerunning formatter and locked offline cargo check after these final guards.
- Final validation passed after the UI guards and queue-submitting indicator: rustfmt check, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests or GUI/model requests were run.
- Independent review confirms only the intended chat queue files/docs belong in this commit. Existing `.DS_Store`, deleted Xcode project files, and `security_ui.rs` edits remain unrelated and excluded.
- A read-only planning-note append used an incorrect workspace path and failed before writing; corrected the path and recorded the image-input findings.
- Image input implementation is in progress: composer file attachment, upstream signature-based MIME detection/Base64 transport, model image-capability gating, bounded size/count, queue images, and image-preserving transcript projection. The first compile found an inferred collection type in assistant-image history; added an explicit `Vec<ImageContent>` annotation before retrying.
- Image-input review corrected a duplicate attachment clear on session switch and added a localized hover reason for the disabled image picker when the active model lacks image input.
- Final image-slice validation passed after that correction: rustfmt check, `git diff --check`, and macOS `cargo check --locked --offline --jobs 6 -p app-unified`; only the existing Android recovery and `block 0.1.6` warnings remain. No tests or UI/model run.
- One image model-capability patch context missed rustfmt's wrapped lines; inspected the current source and applied a narrower edit. The image slice is ready for independent review, scoped stage, local commit, and push under the user's standing authorization.

## Session: 2026-11-15 pi-rust approved command tools

- Added upstream Bash on all builds with a 120-second default timeout and upstream PowerShell only on Windows. Both tools are installed in normal and forked chat sessions and require an individual approval showing the command, effective timeout, and workspace working directory. Runtime shell discovery remains upstream behavior; unavailable shells fail at execution.
- Command execution intentionally is not sandboxed to the workspace and may access other files/network. Localized approval copy and system prompt disclose this scope; PowerShell temp-script staging is also disclosed. File operations remain workspace-scoped and per-call approved. Updated stale demand-summary statements that still claimed shell/write tools were disabled.
- `cargo check --locked --offline --jobs 6 -p app-unified`, targeted `rustfmt --check`, and `git diff --check` passed on macOS. No tests, real command, GUI, Windows, or Linux validation was performed. Commit `e5a34fee` is local; GitHub SSH port 443 timed out and an HTTPS push also stalled before returning a result.

## Session: 2026-11-15 pi-rust usage cache details

- Added an expandable localized usage detail beneath the existing message/token/cost summary. It displays cached and uncached token counts and computes cache hit ratio using the upstream denominator; if no input tokens exist, the UI says the ratio is unavailable. No additional session read or provider request is made.
- Updated the pi-rust demand matrix and integration logger. Targeted `rustfmt --check`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS; existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, live request, or Windows/Linux validation.

- Committed the approved command-tool slice as `e5a34fee` and the usage cache-details slice as `ec55c6be`. Both remain local pending a successful push; keep unrelated `.DS_Store`, Xcode metadata deletions, and `security_ui.rs` edits excluded.

## Session: 2026-11-15 pi-rust workspace resource selection

- Added file-picker selection for workspace skill and prompt-template Markdown files. The Material UI lists canonical paths, allows removing entries, and clears selections when the workspace changes or the app closes. Normal and forked sessions pass selected files through upstream `Args.skill` / `Args.prompt_template`.
- The app keeps `project_trusted=false`, `no_context_files=true`, and `no_extensions=true`; project settings, automatic context, external configured resource paths, and extensions remain disabled. `app-agent` validates canonical workspace containment, Markdown extension, regular-file type, at most 32 files, 1 MiB per file, and 8 MiB aggregate before session build. It revalidates at startup; a narrow local concurrent-replacement window remains because upstream opens resources by path.
- Added Simplified Chinese, Traditional Chinese, and English scope, path, removal, and validation messages; updated the demand/logger docs. The macOS locked offline `cargo check`, targeted rustfmt check, and `git diff --check` pass. No tests, GUI/resource selection, model call, Windows, or Linux validation.

- Workspace resource-selection slice passed independent review, committed as `7f7f6ffc`, and pushed to `origin/main`; unrelated `.DS_Store`, deleted Xcode metadata, and existing `security_ui.rs` edits remain unstaged.

## 2026-11-15 explicit context selection slice
- Confirmed the pinned `rpi-harness` context formatter and system-prompt setter APIs. The next implementation extends the current explicit workspace Markdown resource selection to user-selected project context, with bounded content reads and the same aggregate resource budget; implicit context discovery remains disabled.
- Initial broad context patch failed because its comment hunk did not match the current source; no source changes were made. Re-read the exact current sections and will apply smaller hunks.
- Explicit context selection is implemented in normal session startup and session fork, with Material file selection/removal, canonical workspace checks, a shared skill/template/context budget, bounded UTF-8 reads, and `<project_context>` prompt formatting. Updated the full-integration matrix and logger; cargo check passed on macOS. Independent review is still in progress before commit.
- Independent review found and corrected two scope issues before commit: selected context names in model-visible prompts now use workspace-relative paths instead of local absolute paths, and localized copy specifies context files rather than implying user-level resource discovery is disabled. Resource read failures and harness prompt-setter failures map to their appropriate UI errors.
- Final checks passed after review: `cargo check --locked --offline --jobs 6 -p app-unified`, rustfmt check for the four modified Rust files, and `git diff --check`. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, provider call, or Windows/Linux build was run.
- Staged and committed only the two pi-rust documents and four Rust integration files as `ca6526e7 Add explicit project context files to pi-rust chat`; pushed to `origin/main`, and `git ls-remote` confirmed remote `main` at `ca6526e7584a5fe3b82462878af05e6a081cce9e`. Existing `.DS_Store`, Xcode project deletions, and `security_ui.rs` edits remain unstaged and unchanged.
- Next: custom provider/model editing and session resolution, followed by the remaining full-integration matrix entries.
- One localization insertion patch targeted a nonexistent chat-description line and changed nothing; will add new provider keys next to the verified `agent_settings_title` entries.
- A localization patch also included a duplicate description anchor and failed atomically; no source changed. Will apply the three-language description replacement and provider keys with a bounded text replacement after re-reading the exact line.
- The first custom-provider cargo check stopped before compiling because adding the direct `zeroize` app-agent dependency requires updating Cargo.lock; it made no build or source changes. Run the same offline check without `--locked`, inspect the lock diff, then return to locked validation.
- The offline Cargo.lock update completed, then compilation exposed two integration mistakes in action-result rendering (match arm return type and moving the result before checking success). Fix those and rerun locked/offline compilation; no code was committed.


## 2026-11-15 Custom provider/model settings
- Added localized create/edit/remove controls for three pi-rust protocols, first-model metadata and capabilities; existing remaining model entries and advanced provider/model fields are retained.
- Credentials stay in the existing auth.json panel. The inline models.json key remains unmodified and is disclosed; auth.json precedence was confirmed in pinned upstream resolver. Provider removal clears matching default selection and retains a separate auth credential.
- Successful changes reload catalog and display a reconnect notice in an active chat. Result notices persist until a new action begins.
- Validation: targeted rustfmt, `git diff --check`, `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. No tests/UI/provider request or Windows/Linux verification.


## 2026-11-15 Workspace trust and project resources
- Added workspace trust facade; missing trust decisions default to false. Chat UI persists explicit choices through pi-rust trust.json and restarts the session.
- Trusted state now feeds provider project defaults, project session settings, automatic project skills/templates/context and SYSTEM/APPEND_SYSTEM discovery. `trust_override` pins the same decision for reloads.
- Native extensions remain disabled and the app's file/command approval flows remain active. Canonical resource paths prevent a selected context file from being inserted twice when auto-discovered.
- Validation: targeted rustfmt, `git diff --check`, `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. No tests, UI/runtime integration, model request or Windows/Linux verification.

## 2026-11-15 pi-rust durable workflow/queue
- Enabled upstream `Args.native_durable` and its `durable` tool for normal and forked chat sessions, preserving upstream JSONL session storage.
- Routed each durable read/mutation through the existing approval wrapper, showing the exact session ID scope and full arguments; never interprets durable params as filesystem paths.
- Added persistent three-language disclosure that recorded workflow/queue state can be included in model requests, and that the prototype does not schedule/execute/delegate/replay work.
- Targeted rustfmt, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS; no tests, GUI, model request, or Windows/Linux validation. Independent review found no issue in this slice; optional SQLite and a dedicated durable view remain open.

## 2026-11-15 pi-rust embedded docs lookup
- Added upstream compile-time embedded docs tool to normal/fork chats and the common per-call approval wrapper; its fixed approval scope avoids treating the topic/query as a filesystem path.
- The localized approval impact explains that the read-only local docs do not access files/network and that returned content is sent in conversation context.
- Targeted rustfmt, `git diff --check`, and locked offline `cargo check -p app-unified` passed on macOS; no tests, GUI, model request, or Windows/Linux validation. Next continue with extension lifecycle/SDK and remaining CLI/RPC/server/connect/telemetry surfaces.

## 2026-11-15 pi-rust provider connectivity diagnostics
- Added an explicit settings action to call the pinned upstream provider probe with the key currently entered in the masked field. It uses GET model-list endpoints, runs off the UI thread, displays HTTP status/latency/model count, and never sends a prompt or reads auth.json credentials.
- Restricted targets to supported protocols and plain HTTP(S) URLs without userinfo/query/fragment. The configured model URL override takes precedence; provider form edits/saves are disabled during a probe, and results from a provider no longer selected are discarded. Error text is generic, and the worker key copy uses `Zeroizing`.
- First locked check identified the missing direct Tokio dependency; after adding it and refreshing the lockfile offline, `cargo check --locked --offline --jobs 6 -p app-unified` passed. `rustfmt --check` and `git diff --check` passed. No tests, live network call, GUI, Windows, or Linux validation.
- Next: continue with extension lifecycle/SDK capability audit, then remaining CLI/RPC/server/connect and telemetry functions.

## 2026-11-15 pi-rust extension package manager
- Added a Material settings flow for prebuilt package installation, explicit compatible-update checks, and confirmed uninstall; added explicit Cargo source builds for a crates.io package/version.
- Install/update/uninstall uses the pinned upstream installer/registry. A source-build confirmation warns Cargo build scripts execute with the current user's permissions. New or changed active binaries have path/hash approvals cleared; unchanged reinstall keeps approval. The package UI continues to require separate file review and workspace trust before loading.
- Updated the demand matrix and logger. Independent review caught and corrected stale approval reuse for a changed artifact; source builds are run through upstream `install::run_async` in a background worker.
- Validation: targeted rustfmt and locked offline `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS; existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, source build, live download, GUI or other-platform build was run.
- Prebuilt manager slice committed/pushed as `e16ec1cd`; source-build confirmation/API slice committed/pushed as `1adec103`. `git ls-remote` verified remote `main` at `1adec103576d7b6b38f244ccd8408aced48e499d`. Existing `.DS_Store`, deleted Xcode project files and `security_ui.rs` edits remain outside the integration commits.

## 2026-11-15 pi-rust local extension path slice
- Added a native folder picker for upstream `rpi install --path`; the UI shows the canonical directory in its confirmation, permits an optional Cargo package-name override, and disables registry-version selection for local paths.
- Revalidates the selected directory and `Cargo.toml` before invoking the pinned upstream installer. The confirmation discloses that Cargo may create/update `Cargo.lock` and `target`, and that build scripts run unsandboxed. Installation compares active extension identities and removes approvals from new/changed current artifacts.
- Updated the pi-rust demand matrix and integration logger. Targeted rustfmt check, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` passed on macOS; existing Android recovery dead-code and `block 0.1.6` warnings remain. No tests, real Cargo build, GUI, extension load, or Windows/Linux validation.
- Independent review found no blocking issue in the folder flow or package-version boundary. Source path validation is repeated before launch; the local directory may still be changed by another process between validation and Cargo access, and Cargo/build scripts are intentionally unsandboxed.

## 2026-11-15 pi-rust extension ask-user bridge
- Connected the session ActionBridge UiDialogMailbox to the app-agent chat worker with generation-owned attach/detach, 100 ms polling, local-only dequeue, reserved/external takeover preservation, and request/answer/cancel events. Forks replace the mailbox host; abort, prompt completion, shutdown, and worker disconnect retire local unanswered requests.
- Added a three-language Material card for upstream confirm, single/multiple select, freeform and input prompts. It returns the upstream TUI response envelope, discloses that answers go back to an approved unsandboxed plugin, bounds displayed prompt fields/options, and disables submission when an option list exceeds 100.
- Independent review found no blocking issue in mailbox ownership or answer mapping. Targeted rustfmt check, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-unified` passed on macOS; no tests, real plugin/UI, or Windows/Linux build/run.

## 2026-11-15 pi-rust native extension commands
- Exposed active-session registered command names/descriptions to chat Ready and fork events. Added explicit Material command controls with args, unsandboxed-extension notice, and text/markdown output display.
- Invoked the upstream `CommandHandlerFn` C ABI on a dedicated detached thread. Chat worker continues polling ask-user dialogs; the extension session and snapshot remain alive until callback completion. Mapped command-returned selector/input/editor into paged Material controls and upstream continuation/cancel JSON.
- Bounded callback input/output to 1 MiB and selector items to 10,000, displayed in pages of 100. Busy-state gating now prevents model/session controls from sending commands that the active callback worker would ignore.
- Updated demand matrix, logger, and SDK findings. Independent review found no blocking issue; documented non-cancellable native callbacks and remaining plan-panel/TUI component gaps.
- Final verification: targeted `rustfmt --check`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, plugin runtime, GUI, Windows/Linux build or run.

## 2026-11-15 pi-rust global default thinking level
- Added a Material settings control for the seven upstream thinking values and an explicit provider-default choice that clears `defaultThinkingLevel`.
- Reads and saves through the pinned `rpi-cli::settings` API; upstream persistence retains unknown fields. An existing unknown value stays visible until the user changes it.
- The setting affects sessions after reconnect or creation; updated localized copy and the existing settings-changed notice state this boundary.
- The level menu follows `Model::supported_thinking_levels()` when the saved default model is present in the catalog; trusted project settings retain upstream precedence.
- Updated the existing pi-rust demand matrix and integration logger. Independent review, targeted rustfmt, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS; no tests, GUI, or Windows/Linux validation were run. Committed and pushed as `65bf37f2`; remote `main` matches. Preserve unrelated Xcode deletions, `.DS_Store`, and `security_ui.rs` changes.

## 2026-11-15 pi-rust harness retry policy
- Upstream audit confirmed the settings API exposes `retry.enabled`, `maxRetries`, `baseDelayMs`, and `maxAgentDelayMs`; `build_prepared` passes the resolved `RetryPolicy` into each AgentHarness.
- Added a Material form with unsigned integer validation and a 64-retry limit for the upstream exponential-shift boundary. Review found upstream `save_settings` does not serialize `retry`, so persistence now uses the app-agent JSONC updater to change only those four fields and preserve the unused `provider` payload; JSONC comments are normalized away on write.
- Updated the existing pi-rust demand matrix and integration logger. Targeted rustfmt, `git diff --check`, and locked offline app-unified cargo check pass on macOS; no tests/UI/Windows/Linux validation. Independent review found no remaining blocker. Committed and pushed as `385b7469`; remote `main` matches. Unrelated Xcode deletions, `.DS_Store`, and `security_ui.rs` remain untouched.

## 2026-11-15 pi-rust harness compaction policy
- Upstream resolves three auto-compaction fields and passes them into `AgentHarnessOptions.compaction`; `should_compact` runs before a turn. Manual compact already exists in the Material chat page.
- The pinned `save_settings` omits compaction serialization, so the shared app-agent JSONC updater is being extended to persist only the three supported keys while retaining other compaction object values.
- Added a three-language Material policy card with non-negative token parsing. Targeted rustfmt, `git diff --check`, and locked offline app-unified cargo check pass on macOS; no tests/UI/Windows/Linux validation. Independent review found no remaining blocker. Committed and pushed as `d78d67da`; remote `main` matches. Unrelated Xcode deletions, `.DS_Store`, and `security_ui.rs` remain untouched.

## 2026-11-15 pi-rust stream idle timeout
- Added Material settings controls for restoring the upstream 300-second default or saving a custom nonnegative timeout in seconds; zero disables idle detection. The pinned settings serializer supports `streamIdleTimeout`, so this setting uses the upstream save API.
- The setting is applied to newly created/reconnected sessions unless an explicit CLI argument overrides it. Independent review found no blocker in default restoration, custom/zero values, invalid and overflowing input, localized feedback, persistence and effective-session boundary. Targeted rustfmt, `git diff --check` and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, GUI, or Windows/Linux validation. Committed and pushed as `7bed4667`; remote main matches.

## 2026-11-15 pi-rust thinking token budgets
- Audited the missing `thinkingBudgets` setting. Six optional level budgets reach provider request construction; the pinned serializer parses but does not write them. Added a bounded Material form and app-agent JSONC field updater preserving unmodeled budget keys.
- Independent review found no blocker in the six optional fields, blank inheritance, zero/overflow parsing, unknown nested-key preservation, malformed-config rejection, and reconnect boundary. Targeted rustfmt, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed on macOS. No tests, GUI, or Windows/Linux validation. Committed and pushed as `f5cc0f2c`; remote main matches.

## 2026-11-15 pi-rust HTTP idle timeout
- Audited `httpIdleTimeout`: a global millisecond setting passed into provider HTTP client construction, defaulting to 300000 ms, with zero disabling pooled connection expiry. The upstream serializer supports it, so the implementation will use the public settings API.
- Added Material controls for the upstream default, a custom nonnegative signed 64-bit millisecond value, and zero to disable pool expiry. Unrecognized existing values remain visible until explicitly reset or replaced. The control explains its distinction from stream silence and total request timeout.
- Independent review found no blocker in readback, save/clear behavior, invalid historic values, bounds, locales, or provider recreation boundary. Targeted rustfmt, `git diff --check`, and locked offline app-unified cargo check passed on macOS. No tests, GUI, or Windows/Linux validation. Committed and pushed as `41527cdc`; remote main matches.

## 2026-11-15 pi-rust extension provider resolution
- Reworked normal chat startup to prepare approved extensions before model resolution, validate exact loaded paths/fingerprints, resolve through pi-rust `resolve_with_extensions`, and pass the same prepared session to `build_prepared`.
- Extended the same flow to forks, pinning resolver args to the source session's current provider/model. pi-rust's authenticated catalog now makes approved package/legacy extension provider models selectable and routes them through resolved provider runtimes.
- Updated the demand matrix and logger. `cargo check --locked --offline --jobs 6 -p app-unified` passed; no tests, OAuth UI/login, provider request, GUI, Windows or Linux validation.

## 2026-11-15 pi-rust native extension OAuth
- Implemented the Material OAuth account surface for extension providers already loaded by a trusted chat session: connect/begin, repeatable interaction/exchange, refresh, and confirmed revoke. Provider metadata and `connected` are secret-free; tokens remain in app-agent/upstream config code, and raw plugin errors are sanitized.
- Cancellation uses upstream `request_oauth_with_cancel`; refresh uses compare-before-replace and rejects expired credentials. Revoke deletes local state only after upstream success. Legacy callbacks may continue in their retained session thread after cancellation.
- `cargo check --locked --offline --jobs 6 -p app-unified` passed after fixing two compile issues found during integration: the OAuth API facade path and the internal credential type re-export. Targeted rustfmt and `git diff --check` passed. No tests, real provider or GUI were run; Windows/Linux remain unverified.
- Next: audit and map extension resources/renderers/lifecycle and remaining CLI surfaces. Preserve unrelated dirty Xcode/.DS_Store changes and the existing Security UI edit.

## 2026-11-15 pi-rust Material extension renderers
- Audited upstream startup/reload resource discovery and renderer ABI. Skills/prompts already flow into Material resources; lifecycle dispatch is already performed by upstream. Theme paths are terminal-only upstream metadata.
- Added background-bounded Material support for Markdown transforms, custom message rendering and custom entry rendering with capped batches, result bounds, and stale-session batch rejection. Committed and pushed as `c4a50fa3`.
- Independent review covered ABI ownership, plugin error/panic fallback, custom message/entry mapping, and session switch behavior. Check, formatter and diff whitespace validation passed; no tests, plugin or GUI were run.

## 2026-11-15 pi-rust telemetry audit
- Renderer integration was committed and pushed as `c4a50fa3`; remote main matches. `cargo check --locked --offline --jobs 6 -p app-unified`, targeted rustfmt, and `git diff --check` passed; no tests/UI/plugin/other-platform run.
- Telemetry source audit found a local JSON span writer but no production consumer, exporter, event API or preference in the pinned workspace. Next inspect `rpi-cli` RPC/server/connect APIs before choosing a concrete Material feature slice.


## 2026-11-15 pi-rust live reload implementation
- Remote RPC connect controls are already present; corrected the next-slice target to the missing live `/reload` action in the Material resource panel.
- Upstream reload replaces extension providers, commands, resources and harness tools. Implementation will validate approved extension fingerprints before reload, then restore app-side tool approvals and selected workspace context before publishing refreshed UI state.
- Added the app-agent reload command/event and localized Material control; success refreshes resource/model/provider projections, rewraps tools with per-call approvals, and reapplies bounded selected context. Busy states reject the request.
- First cargo check caught moved Ready-event values; cloned context paths and command list for the initial event. Final `cargo check --locked --offline --jobs 6 -p app-unified`, targeted rustfmt, and `git diff --check` pass on macOS. No tests or GUI/other-platform validation.
- Updated the existing demand matrix and integration logger. Independent review and commit/push remain before this slice is complete.

## 2026-11-15 pi-rust extension CDN override
- Added optional CDN base URL input for prebuilt install and update actions, with the chosen GitHub repository/CDN included in the confirmation summary. Blank values inherit pi-rust's `RPI_CDN_BASE_URL` or settings value; copy explains CDN routing is only available for the official pi-rust and rpi-package repositories.
- app-agent mirrors the pinned revision's private CDN base resolver and sends the validated URL to `prebuilt_extensions::install`, retaining detailed upstream errors and archive hash/fallback behavior. Approval revocation after successful package changes is unchanged.
- Updated the pi-rust demand matrix and integration logger. The broad package rustfmt check surfaced existing formatting differences across unrelated app-unified modules; no unrelated files were reformatted. Targeted rustfmt, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block` future-incompatibility warnings remain. No tests, real download, GUI, plugin load, or Windows/Linux build were run.
- Independent review found no remaining blocker. Committed as `64cc57d8` and pushed to `origin/main`; verified local and remote `main` both resolve to `64cc57d8fc2e450ca9f3fc5882a5d95e4005c5c3`. Existing `.DS_Store`, Xcode project deletions, and Security UI edits remain unstaged and untouched.


## 2026-11-15 pi-rust global CDN default setting
- Added a Material settings field for pi-rust `cdnBaseUrl`, with validation aligned to the per-operation installer resolver and localized precedence/error/success copy in zh-CN, zh-TW, and English. Blank clears the saved default; `RPI_CDN_BASE_URL` still wins.
- Exported the app-agent validator for the UI. Updated existing demand and integration logger documents. Independent review confirmed upstream persistence/removal and the confirmation boundary; targeted rustfmt, whitespace checks, and locked offline app-unified cargo check passed. No tests, GUI, or Windows/Linux builds were run.


## 2026-11-15 pi-rust local resource manager
- Connected the upstream local snapshot manager to Material for explicit project/global scopes and list, inspect, install, update, reinstall, remove, and recover operations. The UI invokes the pinned JSON v1 command through a separate helper mode in the app executable; this avoids process-global stdout capture. Mutations show source, destination, identity, and scope before confirmation.
- Preserved upstream lease behavior and file/byte/output limits; explicitly disclose no file-diff dry run, network, build, native load, or hot apply. Native extension approval remains a separate setting.
- Targeted formatting, whitespace checks, and locked offline `cargo check --bin osxutility-unified` pass. No tests, UI, actual mutation, or other-platform build/run. Next audit durable SQLite/session-history boundaries.

## 2026-11-15 pi-rust durable status panel audit
- The existing Material `durable` tool already exposes status and queue reads behind individual approval. The UI does not surface them directly. Next slice will add a Material status/queue view by invoking the registered approval-wrapped tool with fixed read-only arguments; paginated execution history and optional SQLite remain separate items.
- Material now has a current-session status/queue panel in zh-CN, zh-TW, and English. It invokes the pre-wrapped tool with fixed `status` arguments, keeps individual approval, clears cached state on reconnect/durable approval, and bounds display height. Targeted formatting, whitespace checks, and locked offline app-unified binary check pass on macOS; tests, GUI, and other-platform validation were not run.
- Follow-up review added a request generation to drop late results after history-scope changes and ensured approval replies continue to flow while OAuth or extension command work is active.
- Independent review passed. Commit `531fc7be` was pushed to `origin/main`; local and remote main both resolve to `531fc7be1c704b66a5858b294def4d1d2bbb5ac6`. Existing `.DS_Store` changes, Xcode project deletions, and the Security UI edit remain outside the commit. Next: expose paginated durable execution history with separate per-page approval, then revisit SQLite persistence design.
- Added the durable execution-history pager in the working tree; it uses the pinned public 64-record page service and scope-bound cursor, with an independent approval per page and stale-result generation. Targeted app-unified cargo check passes; final independent review, docs/format verification, commit, and push are still pending. SQLite and broader pi-rust parity remain open.


## 2026-11-15 pi-rust extension capability inventory
- Added a session-scoped aggregate summary from the pinned RegistrySnapshot: loaded extension file stems plus counts of tools, commands, flags, shortcuts, event handlers, resource/prompt/result hooks, providers, OAuth providers, and renderers. UI refreshes on connect, fork, and resource reload; no plugin callback is invoked by the summary.
- The registry is merged and does not expose owner attribution for every registration. The panel therefore reports aggregate counts only; plugin load warnings, call history, theme resources, and current-session live unload remain open.
- Targeted formatter, whitespace, event-tag parity (38/38), localization (16 keys), and locked offline macOS app-unified cargo check passed. No tests/UI/other-platform validation. Commit and push remain pending.

## 2026-11-15 pi-rust theme resources
- Added the pinned upstream theme registry to the Material chat path for global, trusted-workspace, and extension themes. Selection affects pi-rust Markdown ANSI output only; it does not replace the app's System/Light/Dark setting. Resources refresh on session start, fork, and `/reload`.
- Bounded the transferred theme snapshot to 32 files and 128 KiB per file; only regular non-symlink files are read, and local paths are not sent to the UI. Invalid themes remain selectable and fall back to Material with localized feedback.
- Targeted rustfmt, whitespace checks, and locked offline macOS app-unified check pass after the final trust-refresh adjustment. No UI or Windows/Linux validation. Existing unrelated working-tree changes remain untouched.

## 2026-11-15 full-project continuation checkpoint
- Current authoritative main is `ac9f7c5b` and `origin/main` was verified at the same revision after the pi-rust theme slice.
- Current worktree still contains only the pre-existing `.DS_Store` changes, Xcode project-file deletions, and `runtimes/app-unified/src/features/security/security_ui.rs` edit; none are part of the latest commit.
- Resume objective remains full-project Rust parity and retirement of legacy implementations. Next inspect tracked source-language inventory and map active legacy entry points before choosing the next functional slice.



## 2026-11-15 pi-rust per-request timeout
- Added the localized Agent Settings control for an optional positive per-request deadline. Empty input preserves the upstream 600-second default; the value is saved in `ui-preferences.json`, since the pinned pi-rust settings API exposes no persistent request timeout.
- Passed the value to both normal and fork Args.timeout. A changed saved value marks the current chat for reconnect, and newly started sessions use the preference. Updated the existing demand matrix and integration log.
- Initial locked offline `cargo check` found the new app-agent function was not re-exported; fixed the facade and reran successfully. Targeted rustfmt, `git diff --check`, and seven-key three-language presence audit passed. No tests, GUI, or Windows/Linux validation.
- Independent review found no blocker. Commit `f283604879fef8309501c106c61f6e09e14be411` was pushed to `origin/main`; `git ls-remote` confirms the remote head matches. The unrelated Xcode project deletions, `.DS_Store` edits, and Security UI change remain unstaged. The checklist is now 198/206 complete with eight items still open.


## 2026-11-15 pi-rust app-level system prompt
- Added an application preference for up to 4096 bytes of additional system instructions in Material Agent Settings, with blank-to-clear behavior and Simplified Chinese, Traditional Chinese, and English copy. The preference is kept outside the pinned pi-rust settings schema.
- Applied the text after upstream prompt/resource composition and selected workspace context for normal startup, successful `/reload`, and fork. Reload checks the exact suffix before appending to avoid duplicate instructions. Changed values request reconnect.
- `rustfmt --edition 2021 --config skip_children=true`, the three-language key audit, `git diff --check`, and locked offline macOS app-unified binary cargo check passed. No tests, GUI, or Windows/Linux validation. Checklist now includes this completed slice; overall Rust parity remains in progress.


## 2026-11-15 pi-rust defaultTools and Bash prefix runtime wiring
- Added a three-language Material selector for upstream `defaultTools`, with OS-specific PowerShell availability, default-all semantics, preservation of unknown imported names, and per-call approvals retained. Ordinary and fork builders now honor the saved upstream list; approved extension tools and OSXUtility's extra `ls`/`grep`/`find` helpers stay on their existing policies.
- Independent review found the custom app Bash tool bypassed upstream `bash_options()`; passed the persisted `shellCommandPrefix` into its `BashToolOptions` without bypassing approval.
- Targeted Rust formatting, a five-key three-language audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds. Checklist now 200/208 complete; 8 items remain open.

## 2026-11-15 legacy build helper migration
- Replaced the macOS Cargo license collection Python helper with the `app-license-collector` Rust workspace CLI, switched the package script to it, and removed the Python file. `rustfmt --check`, `bash -n`, `git diff --check`, and locked offline `cargo check --jobs 6 -p app-license-collector` passed. Checklist is 207/215 complete; eight items remain open. No package execution, tests, or GUI validation were run.

- 2026-11-15: Added Sparkle signed-update start/progress/success/failure reporting to the shared Activity task stream; existing app-page progress and logs remain. Validation pending; no tests, GUI, or update install executed.
- 2026-11-15: Sparkle Activity validation passed: four new task strings have Simplified Chinese, Traditional Chinese, and English variants; targeted method and locale formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or update install were run. Overall checklist is 208/216 with eight unchecked items.
- 2026-11-15: Added count-only shared Activity reporting for Homebrew Cask update discovery, including success/partial/failure statuses and unexpected worker disconnects. Three-language values and placeholders, targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Homebrew command execution. Overall checklist is 209/217 with eight open.
- 2026-11-15: Added count-only shared Activity reporting for concurrent Sparkle update-feed discovery, including success/partial/failure statuses and unexpected worker disconnects. Validation pending; no tests, GUI, or update-feed requests.
- 2026-11-15: Sparkle update-feed Activity validation passed: three locale values and placeholders, targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or update-feed requests were run. Overall checklist is 210/218 with eight open.
- 2026-11-15: Added shared Activity lifecycle for explicitly confirmed Homebrew metadata updates, with generic result summaries that omit command output. Validation pending; no tests, GUI, or Homebrew command execution.
- 2026-11-15: Homebrew metadata Activity validation passed: four locale entries, targeted method/poll formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`. No tests, GUI, or Homebrew command execution. Overall checklist is 211/219 with eight open.
- 2026-11-15: Added one shared Activity lifecycle for confirmed Homebrew single package operations and batch upgrade/uninstall paths, with generic privacy-minimized terminal summaries. Validation pending; no tests, GUI, or package command execution.


## 2026-11-15 pi-rust base system prompt override
- Added a localized Material editor and persisted app preference for `Args.system_prompt`, with blank-to-upstream-default behavior, a 4096-byte cap, and explicit behavior disclosure. Raised the preference JSON bound to 64 KiB for both app-owned prompt fields.
- Normal and fork sessions pass the override to pi-rust; resource reload retains it in captured args. Upstream `APPEND_SYSTEM.md`, selected workspace context, and the separate app-level appended prompt remain active.
- Targeted Rust formatting, eight-key three-language audit, `git diff --check`, and locked offline macOS app-unified binary cargo check passed. No tests, GUI, or Windows/Linux builds. Overall plan now 201/209 complete with eight open.
- 2026-11-15: Added persisted Material controls for pi-rust's four independent resource-discovery opt-outs and passed them through ordinary/fork startup. Targeted rustfmt, three-language key audit, `git diff --check`, and locked offline macOS app-unified cargo check passed. No tests, GUI, or Windows/Linux builds were run; existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.
- 2026-11-15: Legacy source cleanup audit removed only five unreferenced C# launcher/terminal files replaced by the Rust release entry. Four PowerShell-loaded C# helper files, the incomplete Swift paths, Android CleanAd Python workflows, vendored Python, and build tooling remain. Parent Xcode project deletion remains user-owned and unstaged.
- 2026-11-15: Re-audited cleanup candidates: no additional Swift/Python/C# source was safe to delete because the remaining Swift is still in the tracked Xcode target, Android CleanAd is incomplete, the license helper is used by packaging, and all four C# helpers have PowerShell loaders. Added per-chat pi-rust `--no-session` support with in-memory storage, localized temporary-session disclosure, saved-session switching and explicit export; disabled durable workflow persistence/UI for this mode. Targeted rustfmt, three-language key presence, `git diff --check`, and locked offline macOS app-unified binary cargo check passed. No tests, GUI, model requests, or Windows/Linux builds were run. Checklist is 206/214 complete; eight items remain open. Committed and pushed as `99b0adf1c929530d2dc861a5fd0f5ce66d49a3f8`; `git ls-remote` confirmed `origin/main` at the same SHA. The existing `.DS_Store`, Xcode project deletions, and Security UI change remain unstaged.

## 2026-11-15 continuation after legacy-source cleanup
- Revalidated the selected migration plan and worktree. Local `main` is at `e2d04828`; the reachable `origin/main` still reports `71e7a125`, so the cleanup-log correction is not pushed yet.
- Existing user-owned edits remain unstaged: `.DS_Store` changes, three Xcode project/workspace deletions, and the Security UI edit. They are outside this continuation's changes.

## 2026-11-15 pi-rust extension status surface
- Started the next SDK parity slice: pipe the existing `ExtensionStatusMailbox` through app-agent into the Material chat page. The source API already supports keyed status, revision tracking, and clear-by-empty-value; the Material host currently ignores it.
- Scope is display-only and session-scoped. Plugin text will be control-character filtered and bounded; no action payloads, keys, or credentials will be persisted. Editor-text injection and auto-send remain a separate follow-up.
- Implemented app-agent status polling on the existing extension-dialog tick, with revision de-duplication, 1,024-character/control-character bounds, no persistence, and reset on fork. The chat UI now renders the status only when non-empty, clears it on session reset, and has a localized Simplified Chinese/Traditional Chinese/English label.
- Targeted diff review confirms only the app-agent event bridge, chat status rendering, and three-language label changed; `git diff --check` passes. The existing Security UI, `.DS_Store`, and Xcode deletions remain outside these feature edits. Build validation and independent review are pending.
- Updated the pi-rust demand matrix and integration logger to record the SetStatus surface and retain open SDK/callback diagnostics gaps. Validation record will be filled after compile and independent review.
- Formatting validation first reported one rustfmt layout adjustment in the new sanitizer; applied the formatter's exact layout and reran targeted `rustfmt --check` successfully. `git diff --check` passed. `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS; it reported existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings. No tests, GUI, extension callback, or Windows/Linux build was run.
- 2026-11-15: Independent review of the SetStatus slice found idle UI repaint was not guaranteed. Added a host-supplied wake callback without adding egui to app-agent; reran targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, all passed. No tests, GUI, extension runtime, or Windows/Linux validation. Rechecked Swift/Python/C# cleanup candidates: there are no new safe deletions because remaining sources are still target-referenced, dynamically loaded, or have unfinished parity.
- 2026-11-15: Implemented pi-rust `SetEditorText` mailbox handling in app-agent and Material chat. FIFO replace/append drafts, focus request, bounded queue forwarding and merged-draft size, editable auto-send countdown with keyboard/edit cancellation and explicit cancel, and session/fork/view-hide cleanup are connected. Targeted formatting, `git diff --check`, and locked offline macOS app-unified cargo check passed after correcting egui API usage found by compilation. No tests, GUI, real extension callbacks, or Windows/Linux build were run.
- 2026-11-16: Connected pi-rust `UiComponent` status-mailbox snapshots through app-agent into the Material chat footer, actual left/right sidebar rails, and anchored overlays. Added revision de-duplication, repaint wakeup, plain-text control filtering, host limits of 128 panels/1 MiB, three-language omission notice, minimum-width visibility, bounded sizes, and warning/error highlights. Targeted formatting and locked offline macOS cargo check are being rerun after final layout adjustments; no tests, GUI, extension callback, or Windows/Linux validation were run.
- 2026-11-16: Revalidated the Windows process-management PowerShell/C# call graph against the Rust Material UI, core contracts, and Windows providers. Retired four mutually-referenced but product-unreachable PowerShell modules, their four dynamic C# helpers, and legacy-only PowerShell test entry points. Rust process-name, candidate-grouping, identity, cancellation, and provider safety coverage remains in the application crates. Windows target compilation and real system process operations remain unverified.

## 2026-11-16 continuation: Cleaner Plus Rule Store
- Revalidated active goal and selected migration plan; local `main` and `origin/main` both point to `a7ab3f54`.
- Began the missing Rust Rule Store slice. Existing Rust core parsing and Windows cache/download provider are present, but app-unified has no panel or wiring. Current Python UI scope includes remote index/details, download-and-import, and cached pack management.
- Preserved unrelated existing edits in both `.DS_Store` files and `security_ui.rs`.

## 2026-11-16 legacy cleanup re-audit
- Verified HEAD/origin alignment at `a7ab3f54`; working tree still contains only user edits in `.DS_Store`, `OSXUtility/.DS_Store`, and `security_ui.rs`.
- Confirmed 100 tracked product Swift files, no tracked C# files, and three tracked Cleaner Plus Python source/test files. Vendored toolchain Python and untracked Android CleanAd checkout files are not cleanup candidates. Existing Rust parity gaps still block deleting remaining Swift/Python source.
- Proceeding with the missing Rust Cleaner Plus Rule Store UI so the Python UI can be retired after its remaining pages reach parity.
- Source cleanup audit found no additional eligible files. The Windows Rule Store backend exists, but the user-facing page/import integration is still missing, which blocks retirement of `scripts/cCleanerPlus/upstream/main.py` and its tests.
- Implemented the import backend slice: Rule Store packs now expose exact legacy identity parsing and saved-state metadata; Windows provider downloads or falls back to cache, merges rules into the existing custom store, preserves optional enablement/order state, atomically persists custom rules, and reports built-in-state persistence warnings. UI wiring remains.
- Added the Windows-only egui Rule Store page and wiring: async remote index loading/refresh, a two-column pack list/details area with explicit right-pane loading state, cancellable download/import, localized outcomes, validated cache listing/open/delete/clear with confirmations, operation-lock participation, and refreshing the rule-estimate panel after successful import. Host macOS `cargo check` passed before the final small localization/cancellation adjustment; Windows target compilation remains to be assessed.

## 2026-11-17 continuation: Swift icon-preview source cleanup
- Confirmed `AppIconView.swift` and `AppIconSimpleView` had no product-source call sites; the file only defined Xcode Preview icon generators. The retired Xcode target no longer consumes it. The Rust packaging script uses the 11 tracked `AppIcon.appiconset` files directly.
- Removed the obsolete source and corrected the functional-module structure document. Current tracked inventory: 99 Swift, 3 Cleaner Plus Python source/test files, 0 C# source files. Other Swift/Python sources remain because feature parity or cross-module responsibilities are still open.
- `git diff --check`, repository-wide icon-symbol search, icon asset inventory and packaging-path checks passed. No build, tests, or GUI were run. Committed/pushed as `ca049947`; `main` matches `origin/main`.

## 2026-11-17 continuation: migrated Swift view cleanup
- Removed five legacy MacPorts Swift views and their private `SearchState`, plus the migrated Monitoring statistics/large-memory-suggestion views and old process-action service (9 files total). Rust package UI and Monitoring now own those visible workflows.
- Kept shared Swift `Port`/`PortsManager`/authorization helpers and Monitoring snapshot/sampler models because retained legacy Swift Applications, Archives, Automation, Monitoring, and Security sources still call them. Kept the OSXUtility self-updater and Cleaner Plus Python UI/tests because parity remains incomplete.
- Updated the existing legacy-source cleanup logger and functional-module structure demand. Current tracked product inventory: 90 Swift, 3 Cleaner Plus Python, 0 C#; vendored toolchain scripts are excluded.
- `git diff --check` and the post-deletion product-source reference scan passed; no deleted-symbol references remain in OSXUtility/scripts sources. Source counts are 90 Swift, 3 Python, 0 C#. No build, tests, or GUI were run. Committed as `777d170a09a7b425140ab325c706308dd40aec0d` and pushed to `origin/main`; direct `git ls-remote` confirms the same SHA. Only the pre-existing `.DS_Store`, `OSXUtility/.DS_Store`, and `security_ui.rs` edits remain in the worktree.

## 2026-11-16 continuation: remove migrated Swift views
- Removed five orphaned Swift views whose UI workflows now live in Rust Applications, Archives, Automation, and ClamAV Security pages.
- Retained Swift archive services and shared legacy models with remaining parity gaps/callers, the OSXUtility self-updater, menu-bar monitoring, and the three Cleaner Plus Python files.
- Updated the existing cleanup logger and functional-module demand. Recount: 85 product Swift, 3 product Python, 0 product C# sources.
- `git diff --check` and deleted-symbol/reference scans passed; no tracked Xcode project/workspace refers to the files. The filesystem now contains 85 product Swift files. No build, tests, or GUI were run because this change only removes unreachable Swift views and updates migration records. Committed as `25d1ac53` and pushed; `origin/main` resolves to `25d1ac53dc386ae347e3bb23defa44d64d97922b`.

## 2026-11-16 continuation: OSXUtility About page and Swift cleanup
- Added a Material-style About page to the Rust unified app with the repository app icon, version/build metadata, author, product description, GitHub link, copyright, and Simplified Chinese/Traditional Chinese/English strings. On macOS it reads version/build from the current bundle Info.plist; other builds use Cargo/package environment metadata.
- Removed `OSXUtility/Features/Shared/Views/AboutView.swift` after confirming it had no product-source call sites beyond its own preview. Remaining inventory is 77 Swift, 3 Cleaner Plus Python source/test files, 0 tracked C#.
- Errors resolved: an initial broad patch targeted a mismatched localization context; two documentation patch attempts used stale context, then were reapplied to exact paths. `cargo check --locked` first refused the newly declared direct `image` dependency because Cargo.lock needed updating; an offline check updated the lockfile. The next compile found `Option::unwrap_or` was not const-stable, so optional package metadata lookup moved to runtime. A whole-file rustfmt check reported extensive pre-existing formatting diffs in unrelated shared Rust files; only the new About module was formatted and checked to avoid unrelated churn.
- Validation: locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, `rustfmt --check` on the new module, old-symbol reference search, language-key review, and `git diff --check` passed. No tests, GUI, Release package, or Windows/Linux target validation were run.
- Next parity gap: Cleaner Plus `CleanPage` rule management and rule-driven cleanup execution remain in Python; the Rule Store page alone is not enough to retire `main.py` or its tests.

## 2026-11-16 continuation: Cleaner Plus rule manager (in progress)
- Reconfirmed current rule contract: fixed built-ins and customs are persisted separately; platform storage validates rule identities and atomically writes each file. Generic scheduled cleanup acts only on scanned candidates and requires elevation, so direct rule-path deletion would bypass its safety checks.
- Added an app-core rule-management persistence interface, a Windows adapter that reports partial saves, and the first Material manager panel: rule search, enable/disable all, per-rule toggles, custom-rule creation, confirmed custom deletion, ordering of custom rules, and persistence; edits are designed to refresh the estimate panel. This panel is not yet fully integrated or validated, and it does not yet replace rule-driven cleanup execution.
- Integration patch attempt used a `CleanupTab` context from `cleanup_ui.rs` in `main.rs` and failed without changing files; subsequent targeted patches are being applied to the correct modules. No build or tests yet for this slice.
- Validation issue: a host-target `cargo check -p app-platform-windows` is not a valid Windows build and failed on existing platform-specific code compiled for macOS (including `std::os::windows` imports and unrelated duplicate definitions). The `rustup` executable is not on PATH, so Windows target availability could not yet be checked. No changes were made to unrelated failures; use an actual Windows target/host for authoritative adapter validation.
- The first app-unified check caught an overlapping mutable/immutable borrow while rendering custom-rule reorder controls; moved the vector length read before iteration. The subsequent locked offline app-unified check passed.
- 2026-11-16: Removed the Rust-replaced Swift `MenuBarMetricsLabel` view and `MenuBarStatusService`, plus an unreferenced `EmptySelectionView` helper. Kept the richer legacy menu-bar details window/preferences and all three Cleaner Plus Python files because their Rust behavior is not fully aligned. Inventory is 74 product Swift, 3 Cleaner Plus Python, and 0 C# files. Static call-site and whitespace checks only; no build, tests, or GUI.


## 2026-11-16 Continuation: Cleaner Plus execution gap
- Resolved and reused the existing `2026-11-13-rust-migration` plan. HEAD/origin are `98b39047`; existing rule-manager implementation is uncommitted and must be preserved while adding the next slice.
- Static contract search confirmed Windows cleanup audit/execution modules already expose candidate scan and a cleanup executor, but no rule-manager UI execution path was found in this scan.
- `session-catchup.py --metadata` returned no session metadata. No code or planning files from other tasks were modified.
- Next: inspect exact audit/provider/executor data flow and Python CleanPage semantics, then connect only validated, user-selected candidates through the existing Windows executor and explicit confirmation; update the parity matrix and verify the app check.


## 2026-11-16 Rule execution contract inspected
- Confirmed current Rust manager covers configuration only. Windows audit/executor contain reusable candidate safety checks and recycle/permanent disposal, but the public executor method is named for scheduled tasks and always requires elevation.
- Python CleanPage parity also includes scan estimates and modes, optional restore point, execution progress/cancel and outcomes. Rust restore-point creation is not yet present in the unified app.
- Next: read the precise Python semantics and Rust app-wide cleanup operation/history contracts; then extend core + Windows provider contracts and panel state rather than routing to arbitrary filesystem paths.

- Reuse confirmed: a bounded Rust rule-estimation provider and native Windows System Restore API already exist, so the execution slice can build on them without PowerShell or a second directory walker.

- Safety review found execution gaps that must be closed before adding destructive UI: Rust has no Python-equivalent protected root allowlist for arbitrary custom rule candidates, and candidate disposal does not support full directory children. Do not connect the existing scheduled-task executor directly to custom paths until these are addressed.

- Chose a feature-specific bounded scanner/executor contract instead of reusing the broader unbounded audit result: parity requires selected rule targets, directory children, cancellation, and no unrelated cleanup categories.


## 2026-11-16 Bounded rule execution contract started
- Added app-core scan/delete/result types and platform trait; registered modules.
- Added initial Windows bounded candidate scanner and native restore-point delegation. It is not yet connected to cleanup UI or deletion; do not treat this slice as usable until executor revalidation, UI, localization, and target compile are complete.
- 2026-11-16: Removed the migrated Swift menu-bar metrics window and its dedicated stats manager after confirming no other Swift callers; documented Rust replacements and remaining storefront preference gap. Cleaner Plus Python retained pending rule-execution parity; no tracked C# sources. Static review and `git diff --check` only.

## 2026-11-16 continuation: remove additional migrated Swift sources
- Removed nine Swift files: application collection model/store, Finder uninstall request/coordinator, Homebrew package model/list service, launch-item model/service, and an unreferenced Swift search-field component.
- Confirmed Rust collection storage imports the legacy macOS preference key; Rust Finder URL handling routes selected apps to its uninstall-review UI; Rust Homebrew lists installed casks/formulae; and Rust Startup manages macOS user/system launch entries and the app login item.
- Kept `AppTheme.swift` because the retained legacy BeagleX security view still uses it. Kept all three tracked Cleaner Plus Python files because rule execution parity is incomplete; no tracked C# sources remain.
- Updated the existing cleanup logger and migration findings. Targeted reference/mapping review only; no build, tests, or GUI were run.

## 2026-11-16 macOS app-uninstall legacy cleanup
- Removed the four obsolete Swift uninstall backend/model/history files after confirming no source or script call sites outside their retired internal chain.
- Verified Rust Application uninstall UI/provider/history cover discovery, reviewed residuals including App Group ownership, Trash moves, restore/forget history, and reading the legacy history path with Swift Date reference-time conversion.
- Product inventory is 53 Swift files, 3 Cleaner Plus Python files, and 0 C# files. `git diff --check` and deleted-symbol source search passed; no build, tests, GUI, or real uninstall/restore was run. Existing uncommitted Cleaner Plus and Security UI changes are outside this slice.

## 2026-11-16 Cleaner Plus rule execution
- Completed the Rust Cleaner Plus rule manager and safe rule-execution panels. Saved-rule state gates scanning; incomplete/error/budget-exhausted reports cannot execute; confirmation freezes selection/mode/restore-point/risk acknowledgments; Windows cleanup revalidates candidates and supports recycle/permanent modes with cancellation and bounded directory deletion. Worker disconnects record unknown outcomes.
- Updated migration docs. `rustfmt --check`, locale-key review, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. Windows target standard library is absent; no tests/GUI or destructive operations were run. Python remains because other Cleaner Plus flows are unfinished.
- One attempted Cargo invocation with Gradle-only `--no-parallel` was rejected by Cargo CLI; the corrected Cargo command without that flag succeeded.

## 2026-11-16 Continued migration — Repo Store parity

- Resumed the active full-project objective from commit `f7840390`; remote and local `main` matched. The only current uncommitted worktree changes are the pre-existing `.DS_Store` files and `security_ui.rs`, preserved untouched.
- Re-audited the product language inventory: 53 Swift, 3 Cleaner Plus Python, and 0 C# files remain tracked. Counts alone do not prove parity; the next concrete gap is the missing Komi/Repo Store search and GitHub-release package install path in Rust Packages.
- Inspected the prior Swift requirements and installer contract: Komi Store search, platform/architecture-aware GitHub asset selection, bounded HTTPS download, ZIP/TAR/DMG/PKG/MPKG payload detection, no-overwrite `.app` deployment, authorized installation, progress, and temporary-workspace cleanup.
- Updated `task_plan.md` and `findings.md` to make this next slice explicit. Queried GitHub's official REST release documentation; the release endpoint uses the `releases/latest` resource and asset fields documented by GitHub. The Komi endpoint was not accessible through the web reader; its contract remains grounded in the tracked Swift source and project demand document.
- At the audit checkpoint no product source changes had been made; the implementation and validation are recorded below. No tests were run.
- Additional architecture review found the existing `ActivityTaskHandle` supports cancellable user tasks, and existing Rust archive code has bounded ZIP extraction patterns. Repo Store now reports progress to Activity and offers cancellation in Packages up to the administrator-authorization stage; Activity cancellation is disabled because the authorization subprocess cannot be interrupted safely. The existing macOS authorization helper now exposes a generic parent-visible interface.
- One exploratory read used a nonexistent `runtimes/Cargo.toml`; corrected the manifest location to root `Cargo.toml`. No files were changed by that read.

## 2026-11-16 Repo Store Rust migration and legacy cleanup
- Added the macOS Repo Store source to Rust Packages: Komi search, latest GitHub release lookup, architecture/platform asset scoring, a reviewed install plan, HTTPS download, safe archive/DMG payload discovery, authorized PKG or `.app` installation, progress, bounded cancellation, and surfaced cleanup warnings. Format, stage, and install strings are available in Simplified Chinese, Traditional Chinese, and English.
- Hardened downloaded response size checks, package payload enumeration (entry/depth bounds and cancellation), Bundle ID output limits, and command diagnostic reads. During administrator authorization both the Packages cancel control and Activity cancellation affordance are unavailable, matching the subprocess behavior.
- Serialized Repo Store installation against other application/package mutations and refresh scans so another installer cannot race the privileged operation or leave a stale post-install inventory.
- Removed `ApplicationsSourceSearchService.swift` and `ApplicationPackageInstaller.swift` after replacing their source paths; removed their now-unused PortsManager installation state/entrypoint and cross-operation guards. No old-type/method call sites remain.
- Updated the existing Applications demand, legacy-cleanup logger, migration findings and checklist. Current tracked product inventory: 51 Swift, 3 Python and 0 C# sources. Python remains because Cleaner Plus still has unfinished UI/compatibility flows; no C# source remains.
- Locked offline macOS app-unified `cargo check` passed. The first check caught a closure lifetime issue and an asset move-order issue; both were corrected and the check passed again. Bounded-output edits were included in the later successful compile. No tests, GUI, Release packaging, or Windows/Linux builds were run. Existing `.DS_Store` and `security_ui.rs` user changes remain excluded.
- Next parity slice: migrate/persist the App Store storefront-region preference before retiring any Monitoring preferences source that still owns it.

## 2026-11-16 MacPorts Keychain parity and Swift cleanup
- Added macOS Security.framework Keychain read/add/update/delete for the legacy generic-password service `com.yumore.OSXUtility` and current login account. The Rust control verifies the entered password with administrator-authorized `/usr/bin/id -u` before saving; secrets use zeroizing buffers and are sent to osascript over stdin with stderr redaction.
- Routed MacPorts single/queue/batch/self-update/source operations through the shared authorization path, retaining the system authorization prompt when no saved credential can be read. Added a three-language masked-password panel to the Rust MacPorts page.
- Removed `MonitoringPreferencesView.swift`, `MenuBarAgentService.swift`, `LocalMenuBarAgentService.swift`, `BeagleXDesktopOverlayManager.swift`, and `BeagleXDesktopOverlayView.swift` after checking the Rust Settings, Monitoring, Packages, menu-bar helper, login-item, source, scheduler, and desktop-overlay counterparts. Kept shared Swift sampling/model files that still have legacy cross-feature references.
- Product inventory is now 46 Swift, 3 Cleaner Plus Python, and 0 C#. Cleaner Plus's other pages/tests remain unfinished. `cargo build --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`, new-module `rustfmt --check`, deleted-type reference scans, and `git diff --check` passed. No tests, Keychain operations, authorization dialog, GUI, Release package, or Windows/Linux target build were run.

## 2026-11-16 continuation: Cleaner Plus built-in rule protection
- Revalidated current tracked language inventory and preserved the pre-existing `.DS_Store` and `security_ui.rs` edits.
- Committed/pushed the previous completed Security cleanup at `7e527a52`; local `main` and `origin/main` match.
- Python `SettingPage` and `CleanPage.do_del_rule` show an unported protection setting and per-user tombstones for deleted built-in cleanup rules. Rust currently lets users enable/disable/reorder built-ins but has no delete/protection control; its Windows persistence deliberately rejects a missing frozen built-in identity.
- Next: trace Rust initialization, scan, execution, rule-manager save and reset flows, then add one platform-native persisted preference contract. No tests will be run unless explicitly requested; validate with targeted formatting and locked offline macOS `cargo check`.
- A source-search command used an unmatched zsh glob for `runtimes/app-core/src/ccleaner*`; it produced a shell error and no files were changed. Subsequent searches use explicit `rg` roots.

## 2026-11-16 Cleaner Plus system tray migration continuation

- Resumed from `d6aeceb9` on `main`, tracking `origin/main`; the only pre-existing untracked path is `runtimes/toolchains/`, which remains excluded. Reconfirmed tracked product sources are Swift 0, C# 0, Python 3.
- Ported persisted tray-enabled/start-hidden preferences, successful-install-gated window hiding, close interception, minimize-to-tray, start-hidden, restore/quit menu, left-click restore, and a one-time notification. Tray install failures disable the setting and retain a visible window. Added three-language settings/menu text and bounded menu-event dispatch shared with the macOS monitoring tray.
- Added Linux KSNI backend using `tray-icon` 0.25.1; resolved `ksni` 0.3.7 and recorded its Unlicense/upstream in `LICENSES/ThirdPartyNotices.md`. Updated the cross-platform demand and legacy-cleanup logger.
- Independent review of the pinned KSNI/tray-icon sources confirmed missing StatusNotifierWatcher/host returns tray-install failure by default, so the app does not hide without a recoverable tray icon.
- `rustfmt` on `main.rs` recursively reordered/changed many unrelated module declarations and child modules. Reverted those unrelated formatter changes and reapplied the narrow main changes; only directly edited standalone modules were formatted. An initial `cargo check --locked --offline` could not resolve `ksni`; online Cargo resolution updated the lockfile. The first host compile then found missing macOS dependency wiring and the existing helper's event method was removed; restored the macOS dependency and helper method. A later compile caught a missing `mut` on tray construction; fixed.
- A `cargo metadata --offline` license query could not download uncached `android-activity`; `cargo info ksni@0.3.7` successfully supplied the registry's exact version/license/repository. One attempted notice-file path did not exist; the actual dependency notice is `LICENSES/ThirdPartyNotices.md`. Several early patch drafts failed their context/duplicate-path checks without modifying files; source was re-read and edits applied separately.
- Final validation: targeted `rustfmt`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. The sysroot contains only `x86_64-apple-darwin`; Windows/Linux target builds, GUI/tray/notification behavior, and tests were not run. No Python/Swift/C# files were deleted because the Cleaner Plus locator/settings and other UI parity remain incomplete.
- Next: migrate the portable Cleaner Plus config locator and safely import settings from its selected directory, then continue remaining Python page/log parity and active PowerShell runtime migration. This migration goal remains active.

## 2026-11-17 Legacy Cleaner Plus config locator and preference import

- Continued after pushing `06f6d0b1`; inspected Python bootstrap/config path behavior, global preference schema, Rust UI preference persistence, and Windows Cleaner Plus rule-storage paths.
- Added Windows-only legacy config discovery from an executable-adjacent bootstrap locator, legacy `<app>/configs`, installer default `%LOCALAPPDATA%/C Cleaner Plus/configs`, and `%LOCALAPPDATA%`. Supports `%ENV_VAR%` expansion and bounds locator/global-settings reads; refuses symlink/non-regular input files.
- First Rust preference load imports only absent theme, language, update channel, tray enabled, and start-hidden values; preserves existing Rust fields, leaves legacy files in place, and persists converted values best-effort. Legacy rule-state/custom-rule files and the manual folder picker remain next.
- Validation: targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. After the rule-file work, an isolated offline Cargo harness also type-checked the modified storage/resolver modules on macOS. The full Windows platform crate cannot be checked on this macOS host, and the Windows-only preference call site is not target-checked because this sysroot has no Windows standard library. Existing warnings include dead code and `block 0.1.6` future incompatibility. No tests or Windows runtime verification were run.
- Independent review confirmed existing Rust values win and malformed/unsafe legacy files do not block the app's current preferences; the old JSON is never modified. Source deletion remains deferred until custom rules, saved rule state, settings UI, and other Python behavior reach parity.

## 2026-11-17 Legacy Cleaner Plus rule/config data import

- Centralized legacy file discovery in Windows `app-platform-windows`, sharing the locator resolver with UI preference import. Global settings, `cdisk_cleaner_config.json`, and custom rules have per-file size bounds, regular-file checks, and reparse-ancestor validation.
- When Rust rule state is absent, load/apply the old built-in ordering and enabled map; when custom-rule storage is absent, parse the old array through the Rust rule importer and force custom status. When Rust manager preferences are absent, map `protect_builtin_rules` and exact frozen-rule tombstones to Rust identities. Existing Rust files are always authoritative; old files are not deleted or overwritten.
- Targeted formatting and `git diff --check` pass. An isolated offline Cargo harness successfully type-checked the modified Windows rule-storage and legacy-config modules on macOS; the whole Windows platform crate cannot be checked for macOS because it directly uses Windows-only standard-library/APIs. The app-unified macOS Cargo check passed after this integration. No tests or Windows runtime checks were run.
- Independently reviewed the staged set, committed as `ec48f464` (`迁移 Cleaner Plus 旧规则配置读取`), and pushed `main` to `origin/main`. Untracked `runtimes/toolchains/` remains untouched.

## 2026-11-17 Cleaner Plus legacy custom rule state

- Preserved enabled state and relative ordering among custom rules when the Rust custom-rule store is absent and is populated from the legacy custom-rule file. The old combined state file is applied to the imported custom subset; existing Rust custom storage remains authoritative.
- Updated the demand and legacy-cleanup logger. `rustfmt --check`, `git diff --check`, an isolated offline host Cargo check of the storage/resolver modules, and locked offline macOS `cargo check -p app-unified --bin osxutility-unified` passed. The host checks do not validate Windows-specific APIs or cfg branches; no tests/GUI/runtime were run.
- Independent review: this change is bounded to legacy custom-rule import; no source cleanup is justified because config-directory UI, mixed built-in/custom order, other Python workflows, and page logs remain. Next: address remaining legacy config UI/selection and mixed ordering, then continue the Python parity inventory and active PowerShell/Rust gaps.

## 2026-11-17 Source cleanup audit and mixed Cleaner Plus order
- `git fetch origin main` found no remote-only commit; local and remote both resolve to `f8e2c52c`. The tracked product-source inventory is Swift 0, C# 0, Python 3; the Python UI and its two tests still cover outstanding Cleaner Plus UI/config/log workflows and are retained.
- Added a persistent category order for Cleaner Plus built-in/custom rules and wired it through legacy state import, local pack import/export, Rule Store state imports, the shared estimate list, and cleanup execution. Rule Store imports now persist the imported mixed order via the rule manager provider.
- The locked offline macOS `app-unified` check passed. Windows-only call sites are cfg-excluded on this host and still need a Windows target or isolated module check. `git diff --check` passed.
- Formatter note/error: `rustfmt 1.10.0` run with edition 2024 rewrote unrelated files; without an edition it treats workspace code as 2015 and cannot parse `async`/C-string syntax. No bulk formatter output was applied. A targeted `--edition 2021 --config skip_children=true` check passed for the directly edited standalone Rust modules; main/lib formatting diffs were restricted to pre-existing unrelated layout changes and the edited lines were aligned manually.
- One planning-file patch failed because its context heading did not match; reread the progress tail and appended this entry at the actual end.
- Final review found the rule-table filter indices were computed before the filter text field updated in the current frame; moved that computation after the field so row actions match the visible query. Final formatter, `git diff --check`, isolated Windows storage/store module check, and locked offline macOS app-unified check passed. No tests, GUI, Windows/Linux target, or runtime checks were run.
- Independently reviewed the staged paths/diff; committed and pushed the slice as `b366ab52970eeceb6bced552fcdef447a0e671a4` (`迁移 Cleaner Plus 混合规则排序`). A post-push fetch confirmed `HEAD == origin/main`; only the pre-existing untracked `runtimes/toolchains/` directory remains outside the commit.

## 2026-11-17 Cleaner Plus config directory UI and source cleanup review
- Re-audited tracked product source files: Swift 0, C# 0, Cleaner Plus Python 3. No further whole-file deletion is safe; `main.py` and its two upstream tests still cover unported config/page-log workflows.
- Added a Windows top-bar directory picker and reset-to-default action. `%APPDATA%/OSXUtility/ccleaner-config-directory.json` persists the selected path; Rust rule state, custom rules, manager preferences, rule-pack cache, legacy config lookup, and cleanup audit use the same root.
- Before switching, bounded supported Rust state and validated cached rule packs are copied to missing destinations only; existing target files win and old files remain. The pointer changes after copying. Rule manager/estimate/execution/store panels reload; switching is blocked during active rule operations or unsaved manager changes.
- Updated the shared integration demand and legacy-source cleanup log. Targeted formatting and `git diff --check` passed; locked offline macOS `cargo check -p app-unified --bin osxutility-unified` passed. Windows target check attempted after fetching locked dependencies, then stopped because the sysroot lacks Windows `core`; no tests, GUI, or Windows runtime check.
- Independent review found and fixed a shared legacy-cache migration marker that could skip the second source directory; markers are now per source path, and old-cache scans are capped by entry count and total bytes. State copies use temporary files and no-overwrite atomic publication so interrupted copies cannot be mistaken for complete target files.
- Final review: configuration errors remain visible in the menu, existing valid destination files win, old data is retained, and panel reload uses the newly selected root. Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS app-unified Cargo check pass. Windows target remains unavailable due missing `core`; no tests/GUI/runtime checks ran.
- Remote fetch found no commits beyond local `b366ab52` before commit. Committed the reviewed slice as `08fc70a1` (`迁移 Cleaner Plus 配置目录切换`) and pushed `main`; a post-push fetch confirmed `HEAD == origin/main == 08fc70a16e21935e8e673b9fa27e77c6fc7a6c5f`. The pre-existing untracked `runtimes/toolchains/` remains untouched.

## 2026-11-17 Cleaner Plus diagnostic action-history grouping
- Fetched `origin`; no remote-only commits were present and `main` already matched `origin/main` at `08fc70a1`.
- Added per-workflow sections to Activity diagnostic exports for Cleaner Plus rule cleanup, scheduled cleanup, download organizing, soft links, and cache migration. Matching accepts the current Simplified Chinese, Traditional Chinese, and English targets; old rule-cleanup events with the legacy `Windows` target are retained through their localized action name. Entries remain bounded by the existing 200-event Automation history and are path-redacted.
- Updated the integration demand and existing migration logger. `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests or GUI were run; Windows-only code is not target-checked on this host.
- Review boundary: these are structured operation summaries, not the old per-page line-by-line/session logs. Python main.py and its two tests still contain other outstanding Cleaner Plus behavior and remain. Continue auditing page workflows/settings and active PowerShell/Rust integration before considering cleanup.

## 2026-11-17 Continue Cleaner Plus force-uninstall parity
- Fetched and confirmed there were no remote-only commits; current `main`/`origin/main` is `ec60b6c1` before this slice. The pre-existing untracked `runtimes/toolchains/` remains excluded.
- Audited the old Cleaner Plus force-uninstall handler and unified Windows uninstaller. The Windows platform provider already owns exact risk authorization, Critical blocking, uninstaller invocation, and leftover scanning; the unified page can reuse its candidate-review and restorable quarantine flow.
- Next implementation: add localized force-uninstall controls, bounded silent/timeout settings, cancellable provider execution, separate residue-scan error presentation, and hand successful audit candidates to the existing review flow. Update the existing integration demand/logger; do not delete Python sources because further page/config/log workflows remain.
- Implemented the unified force-uninstall review path and reused the existing leftover candidate review/quarantine. Standard and force uninstall now share the old silent preference and bounded 1-240 minute timeout; force history records counts only, while provider scan errors remain separately visible across inventory refresh.
- Locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. It does not compile the Windows target-specific runtime path; tests and GUI were not run. Docs updated; independent review and commit remain.
- Independent review confirmed exact risk-token authorization, Critical rejection in both UI and provider, cancellable background execution, safe-only default residue selection, Blocked-item exclusion, no automatic quarantine, and scan-error persistence across inventory refresh. It caught and fixed duplicate manual-scan rows when a force scan already returned an audit, and included provider-level scan failure in the count-only history summary.
- The first locale audit also matched the egui scroll-area ID `windows_uninstaller_page` as if it were a translation key; the corrected audit excluded that identifier and confirmed all 112 referenced keys are defined in three languages with matching placeholders. Final targeted formatter, whitespace, and locked offline Cargo checks passed; no tests or GUI were run. Commit and push remain.
- Committed as `fe124bce` (`迁移 Windows 强制卸载残留复核流程`) and pushed to `origin/main`; separate local `HEAD`, remote-tracking ref, and `git ls-remote` checks all resolve to `fe124bced4cf19da1cf324e7a6ce7975a6344f78`. An initial combined `git rev-parse HEAD origin/main` invocation rejected the multi-ref request; separate lookups confirmed equality. Only the pre-existing untracked `runtimes/toolchains/` remains.
- Follow-up audit found the old Cleaner Plus Settings auto-start toggle registers a highest-privilege `ONLOGON` Task Scheduler task using the current executable. Unified Startup can manage existing tasks but cannot create this app-specific task. Next: add a localized create action that requires a complete read-only task scan, refuses same-name collisions instead of overwriting, and refreshes the existing inventory after creation.

## 2026-11-17 Cleaner Plus app autostart parity
- Fetched `origin/main`; local and remote were equal before this slice.
- Migrated the legacy Cleaner Plus logon-task registration to the unified Windows Startup page. The user receives an explicit impact confirmation; provider requires a complete warning-free startup scan, probes the exact root task name, never sends `/F`, closes stdin to avoid an overwrite prompt, and verifies task identity plus executable after creation.
- Added Simplified Chinese, Traditional Chinese, and English strings; automation history stores only the localized action and generic current-app target.
- Targeted rustfmt, 9-key locale/placeholder audit, whitespace check, and locked offline macOS app-unified cargo check passed. Windows provider is `cfg(windows)` and remains uncompiled/unverified here; `rustup` is unavailable in this host environment. No tests, GUI, or task registration were run.
- Independent review confirmed explicit user confirmation, complete-scan fail-closed behavior, duplicate refusal without `/F`, and post-create command verification. Commit `5817cf6326b3` (`迁移 Cleaner Plus 应用登录自启`) was pushed; post-push fetch confirmed `HEAD == origin/main`. Preserve the pre-existing untracked `runtimes/toolchains/` directory.

## 2026-11-17 Cleaner Plus restore-defaults parity
- Fetched `origin/main`; no remote-only commits were present before this slice.
- Added a confirmation flow to the unified Rule Manager. It reloads the frozen built-in defaults, clears custom rules and built-in tombstones, restores default protection, and resets the mixed rule order. Existing provider save and retry state remain in use; multi-file persistence is not a single atomic transaction.
- Updated the integration demand and migration logger. Targeted rustfmt and whitespace checks passed; locked offline macOS app-unified cargo check passed. Windows provider code remains cfg-excluded on this host; no tests, Windows/Linux build, or GUI interaction were run.
- Independent review confirmed cancel/load failure leave current data untouched, while save failure keeps the page dirty and executable cleanup disabled until retry. The migration remains partial; Cleaner Plus page-local logs and other Python workflows still prevent removing Python sources.


## 2026-11-17 Cleaner Plus adaptive large-file scan

- Fetched `origin/main`; no remote-only commit was available to merge.
- Added per-mounted-volume SSD/HDD/unknown profile caching, explicit refresh, and 12/2/4 worker selection. Parallel scan retains the existing hidden/symlink/macOS app exclusions and exact 200,000-entry, 30-second, 500-result bounds.
- `rustfmt --check`, locale key/placeholder audit, `git diff --check`, and locked offline macOS `cargo check` passed; Windows/Linux targets, GUI, tests, and real media detection remain unverified.
- Committed and pushed as `09134bd5`; `HEAD == origin/main`. Preserved pre-existing untracked `runtimes/toolchains/`. A documentation follow-up corrected the already-migrated legacy tray preference import status and was pushed as `cbc703f3`.
- Audited the old Python large-file fast path: the standalone Rust Fast MFT helper is already tracked but is only invoked by Python and is not integrated with the unified scanner/package.

## 2026-11-17 Unified Rust NTFS MFT large-file scan
- `origin/main` was current at `4f2d2bbf`; there were no remote-only commits to merge. Migrated the bounded NTFS MFT parser into workspace crate `app-fast-ntfs`, connected it directly to the Windows full-disk large-file provider, and kept the Rust directory walk as fallback. Candidate paths are checked for reparse ancestors, current file type, and unchanged size before entering the cleanup audit; current mtime is captured for later review.
- Replaced the legacy helper's parser with a small JSON-lines wrapper over the shared crate. Updated unified scan issue display and migration docs. Kept `runtimes/toolchains/` untouched.
- `cargo metadata --locked --offline --no-deps`, `cargo check -p app-fast-ntfs -p app-unified --locked --offline --jobs 6`, standalone helper `cargo check --locked --offline --jobs 6`, targeted `rustfmt --check`, and `git diff --check` passed. These checks ran on macOS; the Windows-only parser/provider module and real NTFS scans were not validated. No tests were run.
- Independent review found no safety-boundary regression in scope. Committed and pushed as `fdecb578` (`迁入 Rust NTFS MFT 大文件扫描`); post-push local and remote refs both resolve to `fdecb5788e8ee6c8b42cded207371228026fe251`.
- Next investigation: inspect the old Cleaner Plus session/page log export and compare it with Rust Activity, including path/error privacy, then continue the remaining page/settings parity audit. Do not remove `main.py` or its two tests until that audit closes.

## 2026-11-17 Full-disk scan Activity integration
- The unified Windows full-disk scanner previously had only panel-local progress/cancellation and no shared Activity task. It now creates a cancellable Activity task, shares its token with the page stop button, and records localized stage, elapsed time, and terminal status.
- Activity summaries and log entries contain only candidate and issue counts; no drive roots, paths, or raw provider errors are sent to the shared task stream. The provider does not expose intermediate scan progress, so Activity shows an indeterminate scanning stage until completion.
- Updated the existing integration demand and migration review log. `rustfmt --check`, `git diff --check`, a three-locale key/placeholder audit, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing unused-code warnings. The Windows-only page is cfg-excluded from this host check; no Windows build/runtime, tests, or GUI verification were run.
- Independent review confirmed Activity cancellation reaches the existing scanner token, terminal status distinguishes cancellation/configuration failure/partial issues/success, and task records remain path-free. The target module remains untyped by the host compiler because Windows Rust std is unavailable.
- Committed and pushed as `0536defa` (`接入全盘扫描 Activity 任务报告`); a post-push fetch confirmed local and `origin/main` both resolve to `0536defa75712203a64e31469d3b93a6da84446d`.
- Added Activity reporting for confirmation-gated Recycle Bin/permanent-delete work. Tasks are explicitly non-cancellable because the provider has no cancellation contract; status is derived from per-item results and only counts are emitted.
- Final review caught and fixed a scan-specific terminal stage label shared by disposal; it now uses a generic localized task-ended stage. Updated the demand and migration review documents.
- `cargo check -p app-unified --locked --offline --jobs 6`, targeted `rustfmt --check`, 17 three-language key/placeholder checks, and `git diff --check` passed. This host check excludes the Windows-only module; Windows build/runtime and UI remain unverified.
- Next: continue the Cleaner Plus session/page log parity audit and Settings workflow review. Preserve the three tracked Python files until their full behavior is migrated.

## 2026-11-17 Bounded Rust Activity session log
- The legacy Cleaner Plus session log is a process-local 1200-line ring. Rust Activity previously exported recent task snapshots and operation history but did not retain one event-ordered session stream.
- ActivityTaskCenter now captures task start, progress, reporter log, completion and failure messages in an in-memory session ring, bounded to 1200 lines, 200 KB, and 4096 characters per line. The diagnostic export includes this section and runs each line through existing user-path redaction.
- This captures Activity events only. Legacy page text-widget logs and session messages outside Activity/operation history remain incomplete; keep Python sources and tests until those and other workflow/settings gaps are closed.
- `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings. No tests, GUI, Windows target build, or Windows runtime verification were run.
- Committed and pushed as `223f64a6` (`迁入 Rust Activity 会话日志`); post-push refs matched at `223f64a6bd28e60e97e7fd84109892d9eb2dce1c`.
- Next: map and migrate remaining Cleaner Plus page-local log producers, then continue the outstanding Settings and PowerShell/runtime parity audit.

## 2026-11-17 Activity task output chronology
- Expanded each Activity task's output to include its start, progress messages, explicit logs, and terminal result, bounded by the existing 200-line / 50 KB per-task limits. This makes the Activity disclosure preserve a readable operation timeline for tasks that previously showed only the latest stage and summary.
- Updated existing migration documents to distinguish Activity-backed task output from still-unmigrated legacy page text-widget messages.
- `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings and no new warning from this slice. No tests, GUI, Windows target build, or Windows runtime verification were run.
- Committed and pushed as `7d3ad0ba` (`记录 Activity 任务操作时间线`); post-push refs matched at `7d3ad0bab2eb1b86ecfe2baf2d5d479bcc3bac7a`.
- Next: continue Cleaner Plus page-local log producer mapping and Settings workflow review; preserve the Python sources until the remaining workflows are migrated.

## 2026-11-17 Windows activation PowerShell retirement
- Static call-graph review found `scripts/modules/WindowsActivation.psm1` was loaded only by its dedicated Pester test; neither the product runtime nor Rust release allowlist referenced it. Rust already provides native Software Licensing WMI, fixed system `cscript.exe` + `slmgr.vbs /ato`, license-channel and organization confirmation gates, output redaction, and GUI/CLI routes.
- Removed the legacy module, its test, and the pinned third-party WMI helper; retained both MIT license texts and updated the source manifest as a historical record. Removed its checksum entry and 12 additional checksum entries for files already absent from the checkout.
- JSON/license-hash checks passed; all 1207 checksum paths exist. Locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing Android/Homebrew warnings. No tests or Windows WMI/API/runtime verification were run.
- Committed and pushed as `856c5529` (`退役已迁入 Rust 的 Windows 激活脚本`); post-push refs matched at `856c5529d9576fc246fdc13fb1bcdf88dc0cfd4d`.
- Current tracked legacy source counts: Swift 0, C# 0, Python 3, PowerShell 203 (169 `.ps1`, 34 `.psm1`). Next continue migrating remaining Cleaner Plus page logs/settings and mapped PowerShell/Rust parity gaps.

## 2026-11-17 Cleaner Plus scheduled standard-uninstall setup
- Added asynchronous Windows uninstall-inventory loading and searchable target selection to the unified Material scheduled-cleanup panel. Migrated the legacy preference for silent uninstall and its 1–120 minute per-app timeout into the Rust preset writer.
- Existing selected targets, preferences, timeout, and unknown preset/item fields are retained unless the user replaces those settings. System/critical-risk items cannot be newly selected; already-configured items that now classify as blocked can be deselected. Rust provider validation limits the selected target count, registry root/path, name, duplicate paths, and timeout; actual scheduled execution still rechecks current app identity and risk.
- `rustfmt --edition 2021 --check`, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed. A combined `app-unified` + `app-cli` check failed in untouched Windows source paths on this macOS host, including Windows-only std APIs and a duplicate cfg helper; the standalone unified UI check passed. No tests, Windows target build, GUI, or actual uninstall/scheduler mutation were run.
- Committed and pushed as `21368d02bb587a92f18246d28c19a36fec66b313` (`迁入定时任务标准卸载应用配置`); post-push local/remote refs matched.
- Next continue migrating Cleaner Plus page-local log behavior, then audit remaining Settings and PowerShell/runtime gaps. Product Swift/C# remain 0; Python remains 3 until remaining UI/workflow parity is migrated.

## 2026-11-17 Cleaner Plus auto-save preference
- Migrated the legacy `auto_save` setting into Windows Rust user preferences and import from the old global settings file. Auto-save defaults on; off leaves edits in memory with an explicit save action and discards unsaved changes on exit.
- Unsaved edits now block estimate and cleanup scans until saved. Enabling auto-save flushes a pending draft; switching Cleaner Plus data directories saves to the old directory before migration and aborts on save failure. Explicit rule-store imports continue to save immediately.
- Updated three-language copy and the existing cross-platform migration demand document. Targeted rustfmt checks, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings. No tests, GUI, Windows build, or Cleaner Plus config migration were run. Windows standard-library targets are not installed on this host.

## 2026-11-17 Cleaner Plus uninstaller Activity parity
- Worktree starts clean except for the preserved untracked `runtimes/toolchains/`; `main` matches `origin/main`.
- The legacy Windows uninstaller page emits operation-local logs for inventory, standard/force uninstall, residue review/quarantine, and restore. Rust has the typed operation outcomes and localized page/Automation history, but the panel is not connected to Activity.
- Added Activity lifecycle and localized count-only terminal summaries for inventory, standard/force uninstall, residue scan, quarantine, and restore. The four existing cancellable operations share their page token with Activity; detailed errors, names, and paths remain on the page.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings. Windows panel code is excluded from the macOS cfg build; `rustup` is unavailable and the Windows target library directory is absent. No tests, Windows build, GUI, uninstall, or quarantine were run.
- Review found rustfmt on `main.rs` recursively reformatted unrelated child modules. Those unrelated edits were restored; the final diff contains only this slice and the demand document.
- Independent review passed; commit `7c3c8ad3` (`接入 Windows 卸载 Activity 日志`) is pushed. Post-push fetch confirms `HEAD == origin/main`; only the preserved untracked `runtimes/toolchains/` remains.

## 2026-11-17 Cleaner Plus duplicate-file Activity parity
- Added localized Activity tasks for duplicate scanning and confirmed trash moves. Scan summaries use file/group/skipped/hash-failure counts; Activity errors omit raw candidate paths. A successful move finishes its task before starting a separate automatic rescan task.
- The first localization patch missed because its surrounding translation text differed; resolved by anchoring on the key. `rustfmt --check` of the whole large `main.rs` reports pre-existing formatting differences throughout the file, so preserve that baseline and validate the touched executable code with Cargo plus the focused `cleanup_ui.rs` format check.
- Focused `cleanup_ui.rs`/localization rustfmt checks, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings. No tests, GUI, or duplicate scan/trash operation were run.
- Independent review confirmed path-free Activity output, truthful non-cancellable status, partial scan classification, and a separate Activity entry for the post-move rescan. The broader legacy multi-page log export and remaining page operations are still not fully migrated.
- Commit `3f079193` (`接入重复文件清理 Activity 日志`) is pushed; post-push fetch confirms `HEAD == origin/main`. Preserve the pre-existing untracked `runtimes/toolchains/`.

## 2026-11-17 Registry cleaner Activity audit
- Initial inspection missed the provider's existing `cancel_scan` and `cancel_fix` methods. Corrected the finding: Activity cancellation can be bridged through the panel poll loop, and the existing page controls already invoke the provider methods. Keep provider progress labels and raw errors out of Activity.
- Implemented cancellable Activity tasks for registry scans and reviewed fixes, with count-only summaries and generic localized failure/cancellation messages. Activity cancellation bridges to the provider while work remains active; a disconnected repair worker reports `Unknown` because changes may already have applied.
- Targeted registry-panel and localization rustfmt checks, `git diff --check`, and locked offline macOS `cargo check -p app-unified --jobs 6` passed with existing warnings. Windows cfg panel code is not type-checked by this host build; no tests, Windows build, GUI, scan, or registry modification were run.
- 2026-11-17: Committed and pushed registry-cleaner Activity integration as `2b6bc1b7`; fetched `origin` and confirmed local `main` matches remote. Rust Activity summaries avoid registry labels/IDs, and cancellation uses the provider's existing scan/fix cancellation methods. Windows-only panel remains uncompiled on this macOS host.
- 2026-11-17: Added Activity lifecycle/progress/cancel reporting to Cleaner Plus cache migration. Progress is localized/count-only; terminal summaries contain candidate/issue counts or moved/failed/skipped/unfinished counts, never source/target paths or provider messages. A disconnected migration worker is reported Unknown. Made the platform-neutral panel compile on macOS for stronger host type-checking; its Windows route/provider remain gated. `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check -p app-unified --bin osxutility-unified --jobs 6` passed with pre-existing warnings. No tests, GUI or actual scan/migration were run.
- 2026-11-17: Committed and pushed Cleaner Plus cache migration Activity as `d0791de2`; fetched `origin` and confirmed `main` matches the remote. Preserved untracked `runtimes/toolchains/`.

## 2026-11-17 Cleaner Plus scheduled-cleanup Activity parity
- Added localized Activity lifecycle tasks for task-list refresh, uninstall inventory loading, create/update, legacy conversion, delete, and run-now operations.
- Activity summaries contain counts and generic outcomes only. Partial inventory scans and the case where an operation succeeds but the subsequent list refresh fails are classified separately. These Windows APIs expose no cancellation handle.
- Updated the demand and log documents. Rustfmt and diff checks pass; macOS Cargo validation excludes this Windows-only panel/provider. No tests, Windows build, GUI, or scheduled task operation were run.
- The preceding disk-space Activity slice was pushed as a91bb0b1; post-push fetch confirmed main matched origin/main.
- Re-audited tracked legacy files: 0 Swift, 0 C#, and 3 Python files (the 14,978-line Cleaner Plus main program and two upstream tests). Keep the Python files until remaining Settings/page workflows are compared and migrated.

## 2026-11-17 Cleaner Plus manual legacy configuration migration
- Fetched `origin/main`; it was already at the local `3d6ff869` baseline, so there were no remote commits to merge.
- Added a Windows data-directory entry to inspect and copy the three `%LOCALAPPDATA%` legacy Cleaner Plus configuration files into the selected Rust data directory. File reads are bounded by the existing per-file limits; symlink/reparse paths and non-regular files are refused. Existing destinations are shown before replace; each file is written via a same-directory temporary file. Optional old-file removal starts only after every copy succeeds and rechecks source bytes before removing.
- Added simplified Chinese, traditional Chinese, and English UI/Activity copy. Activity summaries contain counts only. Closing the panel does not cancel a worker; directory changes are blocked while the panel is open or working.
- Kept the legacy Python source/tests. The old startup migration prompt and persistent skip/ack flags remain a distinct parity gap.
- Focused rustfmt, a 25-key three-language/placeholder audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. This host build excludes the Windows provider and panel; no Windows standard library target, tests, GUI, or real file migration were available/run.
- The preceding disk-space Activity slice was pushed as a91bb0b1; post-push fetch confirmed main matched origin/main.
- Re-audited tracked legacy files: 0 Swift, 0 C#, and 3 Python files (the 14,978-line Cleaner Plus main program and two upstream tests). Keep the Python files until remaining Settings/page workflows are compared and migrated.

## 2026-11-17 Cleaner Plus disk-space Activity parity
- Integrated disk-space scan, confirmed disposal, and reveal operations with shared Activity. Scan/disposal reuse page cancellation; Activity progress and summaries omit paths and raw provider errors.
- Classified no-accessible-root scans as failure, skipped/limited scans as partial, worker disconnect during disposal as unknown, and post-disposal refresh as a distinct scan task.
- Added simplified Chinese, traditional Chinese, and English Activity copy and updated the demand/log documents.
- Locked offline macOS Cargo check plus focused formatting and diff checks passed. Windows-only route/provider, Windows build, UI, and real disk operation remain unverified; no tests were run.

## 2026-11-17 Cleaner Plus startup migration prompt parity
- Added an asynchronous startup probe for the three legacy config files. It opens the migration panel only when files exist and the user has not acknowledged; startup probing does not add an Activity task.
- Added a localized “Don’t ask again” action and a Windows-only persisted preference. Closing the panel preserves the old prompt-on-next-launch behavior; successful copy or explicit skip records acknowledgement. When the Rust preference field is missing, import the previous bootstrap skip/ack flags.
- Updated the demand/log documents and passed focused formatting, diff, language-key/placeholder audit, and locked offline macOS Cargo check. This host check omits the Windows cfg implementation; no Windows build, UI, file migration, or tests were run.

## 2026-11-17 Cleaner Plus Activity history export
- Activity view and diagnostics export now show all 100 task snapshots retained by the current-session task center, instead of truncating to 40. Each task's existing 200-line/50 KB cap and the session-log cap remain in force.
- Updated demand and logger docs. Focused rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with existing dead-code and `block 0.1.6` warnings. No tests or GUI were run; this macOS check does not exercise Windows-specific legacy page workflows.

## 2026-11-17 Cleaner Plus Settings parity audit
- Mapped old auto-save/protect, startup, tray, theme/language, disk scan cache, legacy config/reset/data-directory, and diagnostics controls to the Rust Rule Management, Startup, unified preferences, Cleanup, and Activity UI.
- The fixed left navigation intentionally replaces the old horizontal/vertical sidebar option. The old app's update checker still lacks a matching Windows unified-app feed and installer contract; retain that gap rather than opening the old Python product's installer URL. Cloud English-pack refresh behavior also needs a separate product requirement check.
- Updated demand/logger docs. No code or tests were changed for this audit; keep Python `main.py` and both upstream tests.
- Pushed the Activity history slice as `4bfa825d` and the Settings audit record as `a7f4b133`; fetched `origin/main` and confirmed `main` matches. The prior startup-prompt parity slice is `60e2b7f2`. Preserved untracked `runtimes/toolchains/`.

## 2026-11-17 Activity page-category log filter
- Added a transient category selector to the Activity task card using categories from the bounded current-session snapshots. It defaults to all categories and resets if pruning removes the selected category.
- Added two Simplified Chinese, Traditional Chinese, and English labels and documented the scope. Targeted rustfmt, `git diff --check`, and locked offline macOS app-unified cargo check passed with existing dead-code/future-incompat warnings. No tests or GUI were run.
- Follow-up: grouped the same bounded task snapshots by category in diagnostics export to preserve page-category log browsing offline; the export remains limited to 100 current Activity snapshots and applies its existing path redaction. The same formatter, diff, and cargo checks passed.

## 2026-11-17 Cleaner Plus empty-folder Activity parity
- Added Activity start/terminal snapshots for empty-folder scans and confirmed moves to the platform Trash/Recycle Bin. Summaries are localized and contain counts only; partial scans report skipped directories, and a disconnected move worker is classified Unknown.
- Successful moves trigger a separately logged rescan. Existing page results, detailed errors, and Automation action history remain in their existing flows.
- Source cleanup audit remains unchanged: no tracked Swift/C# files exist, and the Python Cleaner Plus main program plus two upstream tests still have unverified legacy behavior.

## 2026-11-17 Windows invalid-shortcut Activity parity
- Connected the existing cancellable scan token to Activity and recorded count-only scan/quarantine results. Explicit preflight/provider errors are Failure; panic and worker disconnect are Unknown; existing page detail and Automation history remain available.
- Added Simplified Chinese, Traditional Chinese, and English titles/summaries. Focused rustfmt, language placeholder audit, `git diff --check`, and locked offline macOS app-unified `cargo check` passed.
- This feature module is Windows-only and the local toolchain lacks Windows standard libraries, so its conditional code is not target-compiled or runtime-verified here. No tests, scan, quarantine, or GUI were run.

## 2026-11-17 Windows file-association Activity parity
- Added shared Activity lifecycle reporting to the unified Windows association restore panel. Success, partial completion after a failed Explorer refresh notification, provider failure, and worker disconnect are classified separately with localized fixed summaries.
- Activity does not include registry paths or provider diagnostics. Existing page details and Automation history remain available.
- Next: continue comparing Cleaner Plus workflow/page logs and outstanding platform runtime behavior against Rust; keep Python sources until the parity audit proves they are no longer needed.
- Focused formatting, locale placeholder audit, `git diff --check`, and locked offline macOS Cargo check are recorded for this slice. Windows cfg, GUI, and real association changes remain unverified.

## 2026-11-17 Windows context-menu Activity parity
- Connected context-menu scans and confirmed apply actions to the shared Activity center. Page and Activity cancellation share each operation's existing token.
- Activity progress and terminal summaries contain only localized stages and counts; dynamic extension labels, registry paths, and provider diagnostics remain out of Activity. Typed scan/apply outcomes and disconnected workers receive distinct terminal states.
- The unified context-menu panel passed focused formatting, a static audit of 67 referenced localized keys, `git diff --check`, and locked offline macOS Cargo check. Windows-only main wiring/provider, GUI, registry actions, and tests were not exercised.

## 2026-11-17 Cleaner Plus duplicate-file system-drive guard
- Ported the legacy duplicate cleanup system-drive restriction to Rust. Candidate actions on the runtime-detected Windows system drive are disabled in the UI and rechecked inside the trash executor; ambiguous system-drive or volume-GUID paths are refused. Other platforms keep their existing behavior.
- Added localized protection/skipped outcomes. Verification is recorded after focused formatting, translation checks, diff review, and locked offline macOS Cargo check; Windows build/runtime and tests were not run.

## 2026-11-17 Cleaner Plus soft-link Activity parity
- Connected recommendation scanning, path analysis, migration, history reads, and undo to shared Activity. Activity and page cancellation share the same token; progress reports use count-only values and known localized stage labels.
- Fixed Activity summaries to omit paths, recommendation names, raw provider diagnostics, and confirmation phrases. Automatic entry analysis/history reads are tracked separately; interrupted migration/undo workers report Unknown and trigger a history refresh.
- Added three-language labels/summaries and updated demand/logger docs. The macOS host Cargo check passed with the platform-neutral panel temporarily included for type checking; Windows main wiring/provider remain outside that check. No tests, GUI, or real link/move/undo ran.

## 2026-11-17 Cleaner Plus download organizer Activity
- The already-merged download organizer panel now registers scan, reveal, recycle, and permanent-delete operations in Activity; cancellation shares the panel token, summaries contain counts/fixed labels, and post-delete scan is separate.
- Its code landed with a Cargo registry cache staging change in commit `1f043e03`; a follow-up `17548425` restored the Windows-only module cfg. Both are on origin/main. Do not rewrite those pushed commits.
- Previous focused rustfmt, 15-key locale/placeholder audit, `git diff --check`, locked offline macOS check and temporary shared-panel type check passed. Windows provider/wiring and runtime remain unverified.

## 2026-11-17 Cleaner Plus restore-point log parity
- Added a typed successful-restore-point result alongside the existing failure diagnostic. The rule-cleanup page shows success, and Activity records success/failure before cleanup progress; failure still permits the confirmed cleanup to continue.
- Added Simplified Chinese, Traditional Chinese, and English copy. Focused rustfmt, locale key/placeholder audit, `git diff --check`, and locked offline macOS Cargo check passed; the Windows provider branch is not compiled on this host, and no tests or GUI were run.

## 2026-11-17 Full-disk large-file scan progress counts
- Added a backward-compatible `LargeFileScanner::scan_with_progress` callback and connected Activity to real scan counts without exposing paths or provider errors.
- The Windows MFT reader reports inspected records at 4096-record intervals; directory fallback reports inspected entries at 256-entry intervals. Progress accumulates across selected roots and continues monotonically when MFT failure falls back to directory traversal.
- Added Simplified Chinese, Traditional Chinese, and English Activity stage/message copy; cancellation continues to use the existing shared token.
- `rustfmt --check`, `git diff --check`, locked offline macOS unified-app check, and `cargo check --jobs 6 -p app-fast-ntfs` passed with existing warnings. An explicit `app-platform-windows` host check fails on existing Windows-only API/cfg paths and an unrelated duplicate fallback definition; the host only has the macOS Rust standard library, so Windows-only scanner code remains unverified. No tests, Windows build/runtime, or GUI verification were run.
- Committed and pushed as `59c34b96` (`补齐全盘大文件扫描计数进度`); post-push local and `origin/main` both resolve to `59c34b96aeb65cb6cc0f206aeebdf07cb1e4e412`.
- Next: continue the Cleaner Plus page-log and remaining Python workflow parity audit; preserve the three tracked Python files until their business behavior and tests are migrated.

## 2026-11-18 Windows stale uninstall registry migration
- Added a Windows-only unified Cleanup panel for stale uninstall entries. It scans the 64-bit, WOW6432Node, and current-user uninstall roots, supports cancellation, and discards partial scan results.
- Selected deletion requires an exact phrase, rescans and compares the full entry immediately before mutation, blocks the batch when rescanning is incomplete, and limits registry paths to a single direct child under those uninstall roots. The UI states that deletion is permanent and no backup is created; Activity stores only counts.
- Focused rustfmt on new/provider files, `git diff --check`, locale key/placeholder audit, and locked offline macOS unified-app `cargo check` passed. Windows target/provider, GUI and registry mutation remain unverified; no tests were run.
- Continue the remaining Cleaner Plus page-log/Settings audit, then the PowerShell/runtime, pi-rust, CLI/RPC, and cross-platform parity audit. Keep all legacy sources until each runtime feature has reached and been reviewed for Rust parity.

## 2026-11-18 Cleanup result path actions
- Ported the Cleaner Plus result-row context menu to unified Cleanup for large files, duplicate candidates/keepers, empty folders, and orphaned macOS leftovers. It copies paths, opens files, or reveals files/folders in the native file manager.
- Uses argument-based process launch with per-platform commands and localized copy-success/failure messages. Reveal falls back to an existing parent folder if the scanned path disappears; Windows Explorer receives `/select,` and the native path as separate arguments, matching the legacy launcher. No path action is added to Activity or Automation history.
- Focused new-module rustfmt, `git diff --check`, locale key/placeholder audit, and locked offline macOS unified-app `cargo check` passed. Windows/Linux process behavior and GUI interaction remain unverified; no tests were run.
- Continue the remaining Cleaner Plus page-log/Settings audit, then the PowerShell/runtime, pi-rust, CLI/RPC, and cross-platform parity audit.

## 2026-11-17 Duplicate scan Activity progress
- Added a progress callback to duplicate scanning for directory entries, candidate prefix hashes, and full-file hashes; the legacy `scan_duplicates` entry point was replaced by the progress-aware internal UI API.
- Progress reports every 256 walked entries or 128 hash attempts, plus phase boundaries. The main UI drains a separate bounded-by-contract progress channel and records localized count-only Activity updates; paths and hash values are omitted.
- Preserved the existing 200,000-entry and 30-second limits, candidate grouping, and result cap. The scan remains non-cancellable; this is still a gap against Python's stop behavior and should be the next part of duplicate scan parity.
- Locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, focused rustfmt, `git diff --check`, and six-key three-language placeholder audit passed with existing warnings. No tests, GUI, or real scan/trash operation ran.

## 2026-11-17 Duplicate scan cancellation
- Added a typed cancelled outcome to the Rust duplicate scanner and connected the shared Activity token to directory walking and chunked SHA-256 reads.
- Cancellation discards partial groups; the UI handles both a cancellation result and a cancellation request racing with a completed result, and reports a worker disconnect as cancelled when the shared token was set.
- Locked offline macOS unified-app `cargo check`, focused cleanup-module `rustfmt --check`, and `git diff --check` passed. No tests, GUI, or real scan ran; Windows target/runtime remain unverified.
- Next: continue auditing remaining Cleaner Plus workflows and page logs, then reconcile the outstanding Settings, platform runtime, and pi-rust gaps before deleting legacy sources.

## 2026-11-18 Cleaner Plus operation-log parity review
- Reconciled the five legacy page log widgets against the Rust feature workflows. Their operation progress/results now appear in bounded Activity task output, while each Rust page keeps its reviewable result details. Activity's diagnostics export includes all 100 retained snapshots and redacted session events.
- The Activity stream intentionally omits file/registry targets and raw provider errors; detailed candidates and errors remain on the feature page. This closes the page-operation log workflow item for the redesigned Material UI, but does not claim identical free-form Python session diagnostics.
- The Settings controls have already been mapped. The old Python updater still targets the Python product, and remote language-pack refresh has not been confirmed as required. Keep the three Python files until remaining product workflows and these boundaries are reconciled.
- No source code changed and no tests or builds were run for this audit. Next: select the next concrete remaining runtime/product gap; keep Swift/C# at zero and Python at three until source-retirement review passes.

## 2026-11-18 Cleaner Plus settings and schedule audit
- Confirmed existing Rust mappings for every legacy Settings control and all five scheduled-cleanup trigger types, including per-task uninstall parameters; the old sidebar orientation option is superseded by the fixed left-aligned navigation requirement.
- Recorded two remaining differences: Python runtime language-pack overrides are not present in the compiled Rust locale dictionaries, and the Python app updater cannot serve as the Rust app updater because it targets the Python product. Windows/Linux unified update feed and installer replacement are not defined in this repository.
- No functional source changed and no tests or builds were run. Keep Python tracked while non-operation session diagnostics, dynamic pack behavior, updater boundaries, and remaining page workflows are reconciled.

## 2026-11-18 Cleaner Plus English runtime language pack
- Migrated the dynamic English translation overlay into the Rust language table. The app loads the highest-version bundled/cache pack off-thread, then checks the upstream manifest and refreshes its cache through bounded HTTPS requests. English labels update via the existing static-string API; Simplified and Traditional Chinese remain on the built-in dictionaries.
- The bundled source is `scripts/cCleanerPlus/upstream/i18n/` version 9, Apache-2.0; retained license files and recorded upstream URL and local behavior in the demand/logger documents. Exact literal scan found 199 intersections across 1,207 upstream keys, so full legacy phrase coverage remains unproven.
- Locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, focused rustfmt, and `git diff --check` passed. No tests, network end-to-end, GUI, or Windows/Linux target validation. Python main and its two tests remain because session diagnostics, updater boundaries, and remaining workflows are open.

## 2026-11-18 Cleaner Plus non-operation session diagnostics
- Extended the Activity center's single ordered event stream to accept session diagnostics outside task operations. Added bounded context/message input and per-context sampled warning/error events; existing export retains path redaction and 1200-line/200 KB caps.
- Migrated startup UI-preference and package-queue read failures, app update errors, and English language-pack source/refresh events. The older Python application's many background-exception call sites and page-specific free-text snapshots are not fully mapped.
- Added sampled save-failure diagnostics for shared UI preferences changed by tray, theme, overlay, and App Store region controls. Agent resource-discovery, system-prompt, request-timeout, and extension-theme save failures now also flow through the sampled session channel while preserving existing UI notices and preference rollback behavior.
- Locked offline macOS unified-app cargo check passed with existing Android/Homebrew dead-code warnings and `block 0.1.6` future-incompatibility notice. No tests, GUI, or exported report was run. Keep all three tracked Python files.

## 2026-11-18 Cleaner Plus Windows working-set trimming
- Ported the Windows `EmptyWorkingSet(GetCurrentProcess())` part of Python's post-cleanup memory trim to the Rust Activity completion path for Cleanup/Applications categories. Work is asynchronous and guarded against overlapping trims; failures use sampled session diagnostics. macOS/Linux are no-ops; Rust has no Python GC equivalent, so no `gc.collect()` clone was added.
- Locked offline macOS app-unified Cargo check and focused rustfmt passed. Windows-only bindings were checked against the locally cached windows 0.48 API/features, but the Windows cfg was not compiled and no Windows runtime memory behavior, tests, or GUI were exercised. Continue the Python parity audit; keep its main source and tests.

## 2026-11-18 Agent preference session diagnostics
- Forwarded Agent settings and chat extension-theme preference write failures from their Material panels to the shared bounded Activity session-diagnostic stream.
- Preserved Agent settings notices and their existing preference rollback; retained the chat theme's existing save-failure indicator without recording prompt or credential content.
- Locked offline macOS app-unified Cargo check, targeted agent-module rustfmt, and `git diff --check` passed. No tests, GUI, export, or Windows/Linux target validation was run. Python migration remains open.

## 2026-11-18 Three-language selection correction
- Removed the seven extra selectable locales from the unified Settings selector; only system, Simplified Chinese, Traditional Chinese, and English remain. System detection maps those seven known legacy locale choices to English, and unknown locales retain the existing platform fallback.
- Existing saved values still deserialize; unsupported saved selections are normalized to English and saved best-effort without failing app startup. The legacy enum variants and translation data remain for compatibility.
- Independent source review confirmed the combo exposes only the requested three locales plus Follow System. Targeted rustfmt, `git diff --check`, and locked offline macOS unified-app Cargo check passed. No tests, GUI, or Windows/Linux compilation/runtime validation were run.
- Committed and pushed the three-language selector correction as `c85da59a`; `main` and `origin/main` match, with a clean worktree.

## 2026-11-18 Cleaner Plus Shift 范围勾选迁移
- Cleaner Plus 上游 UI 回归用例揭示规则表 Shift 范围启用/停用仍未迁到 Rust。统一 Rule Manager 现在在当前筛选可见项中应用锚点状态，锚点按规则身份保持跨排序，过滤/删除导致锚点不可见时 Shift 点击退化为单项操作；规则集导入、重载和恢复默认清空锚点。
- 独立检查 Rust 实现的点击状态时序：范围值取自点击前锚点，不取已被当前点击反转的目标复选框；范围更新仅遍历可见列表。
- 定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI或 Windows/Linux 编译。迁移未完成，Python 三文件及运行时源审计继续保留。

## 2026-11-18 Cleaner Plus 可调整规则表列宽
- 将 Cleaner Plus 规则管理表从固定网格换成 `egui_extras::TableBuilder`，六列都能拖动调整；保留筛选、排序、动作、Shift 范围启用和纵向滚动。默认宽度缩小至约 779 点（含列间距），名称、路径和备注可悬停显示全文。
- 依赖 `egui_extras` 0.33.3；上游 `emilk/egui`，MIT OR Apache-2.0，无 vendored 修改。
- 定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS unified-app Cargo check 通过。未运行测试或 GUI；Windows/Linux 编译、拖列交互与极窄窗口布局未验证。水平滚动未启用。

## 2026-11-18 Cleaner Plus 规则表拖动排序
- 对照上游 `CleanRulesTableView._move_row_by_pos` 与 `CleanRulesTableModel.moveRows`，补齐 Rust 规则表拖放重排：从名称/路径/类型/备注列拖动，按目标行上/下半区插入前后；稳定身份解析拖动源，筛选隐藏项保留相对次序。拖动期间禁止复选框和行操作，避免释放时误触。
- 拖放后更新内置与自定义规则混合顺序，沿用自动/手动持久化；上下箭头交换、范围勾选锚点仍按既有路径处理。
- 定向 rustfmt、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试或 GUI；Windows/Linux 和实际拖放交互未验证。

## 2026-11-18 Cleaner Plus 规则配置诊断迁移
- 启动和切换 Cleaner Plus 配置目录时，内置规则、自定义规则及旧规则类型顺序加载失败现在会进入有界 Activity 会话诊断；现有规则页错误提示和回退行为保持不变。
- 每个诊断上下文分别限频，沿用共享诊断文本长度上限、控制字符过滤和导出脱敏；不写候选路径或规则内容作为独立事件字段。
- 本切片只补齐规则配置读取诊断，未完成 Python 的计划任务、工具箱和其他配置错误日志审计；不因此删除 Python 源码或回归测试。

## 2026-11-18 Arbitrary-path large-file scan parity
- Added Activity cancellation and count progress to the generic Cleanup large-file scanner; cancellation discards partial candidates. Restored the legacy default-on system/virtual-machine skip option and reused the shared `app-core` filter.
- Locked offline macOS unified-app `cargo check`, three-language literal-key scan, and `git diff --check` passed. No tests, GUI, large-tree cancellation run, or Windows/Linux builds were run.
- Committed and pushed as `9596961c`; corrected the demand note about Fast MFT coverage and pushed `416b37c5`. `main` and `origin/main` should be rechecked before further source work.

## 2026-11-18 Cleaner Plus config-directory failure diagnostics
- Added bounded Activity session-error records when saving pending Cleaner Plus rules fails before a data-directory switch or when the Rust directory provider rejects the switch. Existing Settings-page errors remain; busy-state rejection remains a page-only notice.
- Locked offline macOS unified-app `cargo check` and `git diff --check` passed. The new call sites are in a Windows-only branch; no Windows target/build, tests, or GUI were available/run.
- Committed and pushed as `9db81e4e`; the remote push succeeded.


## 2026-11-18 Migration continuation audit
- Pushed the Cleaner Plus config-directory error-diagnostic slice as `9db81e4e`; the remote advanced successfully and no source cleanup was performed.
- Read-only audit enumerated the Python Settings, Clean, Rule Store, Schedule, Toolbox, Uninstall, Big File, and More Clean classes plus the two upstream regression files. Their major page workflows already map to Rust panels/providers, but the remaining contracts (especially residual session diagnostics, update/release scope, and cross-platform validation) still need closure before deleting Python sources.
- PowerShell source search found no Rust GUI/CLI business-process invocation of bundled `.ps1` scripts; the Rust release path excludes the standalone PowerShell runtime and packages only Win11Debloat data/registry resources. Treat upstream source snapshots and maintenance/release wrappers separately from shipped product runtime.
- No tests were run. The latest code check was locked offline macOS `cargo check`; the new config-directory diagnostic call sites are Windows-only and remain uncompiled on this host.

## 2026-11-18 Cleaner Plus disk-profile cache diagnostics
- Forwarded disk-profile cache warnings from both generic large-file scan completion and explicit profile refresh into the existing sampled Activity session diagnostic stream; existing page warnings and scan behavior remain unchanged.
- Static review confirmed stale refresh responses are still ignored and the shared diagnostic API clamps each context to at most six events; this context uses a limit of three. Existing export redaction and message bounds remain in force.
- Locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with pre-existing dead-code/future-compatibility warnings. `git diff --check` passed. No tests, GUI, Windows/Linux build or runtime checks were run.
- Documented the source-to-Rust diagnostic mapping in `documents/demands/2026-11-08-rust-cross-platform-integration.md`. Python sources remain retained pending the broader audit.
- Committed and pushed as `f496bdd9` (`fix(cleanup): export disk scan cache diagnostics`); `HEAD` and `origin/main` both resolve to `f496bdd947b97f1fe1d55a5a46463805e74a7290`, and the worktree is clean.
- Current tracked suffix inventory: 676 Rust, 0 Swift, 3 Python (Cleaner Plus main plus two upstream regression files), 0 C#, 169 `.ps1`, 34 `.psm1`, and 24 `.psd1`. PowerShell counts mix bundled upstream/toolchain data, Rust release wrappers, and legacy/developer scripts; no bulk deletion is justified by extension alone.

## Errors Encountered
| Error | Attempt | Resolution |
|---|---:|---|
| Looked for cancellation token at `runtimes/app-core/src/cancellation.rs`; file is stored elsewhere. | 1 | Find the tracked source path with `rg --files`, then read the correct file. |

## 2026-11-18 Cleaner Plus shutdown worker cancellation
- Unified `on_exit` now signals cancellation to all active cancellable Activity operations before persistence. The four Cleaner Plus Toolbox panels register all 13 scan/migration/disposal/reveal/history worker handles with the shared Activity task handle.
- Shutdown waits up to eight seconds for those Toolbox workers without depending on UI polling; a timeout or panic emits a generic path-free stderr warning. Other app operations receive cancellation but do not block shutdown. Provider checkpoint/journal boundaries remain authoritative.
- Locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with pre-existing dead-code/future-compatibility warnings; `git diff --check` passed. No tests, GUI, Windows/Linux build or shutdown runtime exercise were run.
- Updated `documents/demands/2026-11-08-rust-cross-platform-integration.md`; Python source remains retained for the wider parity audit.
- Committed and pushed the shutdown cancellation/worker-wait slice as `f6e1e3ec` (`fix(activity): stop toolbox workers on shutdown`); `HEAD` and `origin/main` are aligned at `f6e1e3ec1c1f68c2d406ec56aea51484ca4e9adc`. The worktree was clean after push.
| Read attempted `runtimes/app-unified/src/features/platform/startup_ui.rs`, but the page is under `features/automation`. | 1 | Read `runtimes/app-unified/src/features/automation/startup_ui.rs` after locating it with `rg --files`. |
- Static review mapped the legacy lazy-startup contracts to first-show scans for Rust Startup and Scheduled Cleanup, with on-demand uninstall inventory. The old `auto_start` query race is superseded by explicit task registration and the unified item list. No source change or tests were needed for this audit slice.
- Static comparison confirmed Rust diagnostics export includes app version, OS/architecture, update channel, redacted executable, bounded session events, categorized Activity task logs, Cleaner Plus workflow histories and Automation actions. Legacy page-widget extraction is superseded by the shared Activity model.
- A broad PowerShell-reference search returned output beyond the tool limit, so its results were not usable. Narrow follow-up searches to specific directories and bounded matches before drawing conclusions.
| Passed Gradle-only `--no-parallel` to `cargo check`; Cargo rejected the option before starting. | 1 | Rerun Cargo with its supported `--jobs 6` option only. |
- Ported Cleaner Plus scheduled-task enumeration fallback from legacy PowerShell to bounded Rust `schtasks.exe` CSV query, preserving the COM primary path, root-only task filtering, task fields/presets, the exact Rust command gate, and a sampled path-free Activity warning when fallback succeeds. Added demand/logger docs. Independent review covered fallback filtering, command identity, CSV completeness, query bounds and warning flow; no additional issue was found.
- Validation attempt: `cargo check -p app-platform-windows` on macOS is not a Windows check and fails on unrelated unconditional Windows-only modules plus an existing duplicate recovery helper; its diagnostic also found one new BTreeMap signature mismatch, which was corrected. `rustup` is unavailable; `rustc --print sysroot`/filesystem inspection confirms only `x86_64-apple-darwin` std is installed.
- Locked offline `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed with existing warnings. This does not compile the Windows-only fallback. `git diff --check` passed; rustfmt reports only pre-existing differences elsewhere in the same file after the new code's formatting was aligned.
| Directly checked the Windows platform crate on macOS; this does not select its Windows target and produces host-incompatible errors. | 1 | Corrected one new preset map signature; record only as an unsuccessful host probe, use unified macOS check for host regressions, and disclose no Windows target validation. |
| Tried `rustup target list --installed`, but `rustup` is not installed. | 1 | Checked `rustc --print sysroot` and target-lib directories directly; only Apple std is present. |
- Independent review completed for scheduled-task fallback: root-only filtering preserves the provider's existing scope, original CSV command text still reaches the exact Rust CLI identity check, malformed/incomplete data fails closed, and query time/output/error context are bounded. No tests were run. The macOS app Cargo check compiled the UI data flow but not Windows provider cfg.
- Commit `4d0c51a0` (`fix(cleanup): add scheduled task query fallback`) was pushed to `origin/main`; remote and local `main` both resolve to `4d0c51a06c008cdc0757f462e20f9a48283482f4`, worktree clean.
- Added sampled Activity session diagnostics for Cleaner Plus soft-link migration/undo history and checkpoint persistence failures, including post-migration history-save and checkpoint-clear warnings. Diagnostics use existing bounds and export redaction; operation results and safety-cap behavior remain unchanged. `rustfmt --check`, locked offline macOS host `cargo check`, and `git diff --check` passed. The host build excludes the Windows-only panel; no Windows target is installed. No tests were run.
- Independently reviewed the error matching and UI result paths; no false capture for ordinary cancellation or checkpoint-cap rejection was found. Commit `d106d0c5` was pushed; `HEAD` and `origin/main` match and the worktree is clean.
- Restored old Cleaner Plus legacy-config migration failure detail in Rust: bounded per-file deletion/read/mutation reasons are kept in the provider report and shown in the migration dialog, while Activity remains count-only. Validation: UI/language rustfmt and `git diff --check` passed; locked offline macOS app-unified Cargo check passed but excludes the Windows-only files. Platform crate rustfmt reports pre-existing diffs. No tests or Windows validation.
- Independently reviewed migration status reset, file identity comparison, removal error reporting and UI rendering. Commit `db4da861` was pushed; local/remote `main` match and the worktree is clean.
- Restored read-only visibility for legacy Cleaner Plus scheduled cleanup logs in Rust. The combined list preserves source identity in the UI, sorts by modification time and caps at 200; previews revalidate allowed config roots and retain the 2 MiB and ordinary-file/path-safety bounds. Demand/logger docs updated. `rustfmt --check`, `git diff --check` and locked offline macOS app-unified Cargo check passed; Windows target provider and real old log directories remain unverified. No tests were run. Independent review found no omission or regression; commit `0f811f0c` pushed and `main` is aligned with `origin/main`.
- Continued source audit: the old SSD/HDD/unknown scan cache behavior is already represented by Rust media profiles, the same 12/2/4 worker counts and 24-hour/5-minute TTLs, with stronger entry/byte bounds and Activity diagnostics. The old self-updater only performs version selection then opens a browser URL; its configured source belongs to the former Cleaner Plus package. No unified Windows release feed or installer contract exists locally, so do not wire that stale feed to the Rust app; release/update integration remains an open product boundary.

- 2026-11-18: Migrated the Ubuntu 26.04 macOS `.app`-to-hybrid-ISO orchestration into the std-only Rust `app-macos-iso-packager` CLI; `scripts/package_ubuntu.sh` is now a compatibility wrapper. Retained `cp -a` metadata behavior, source/output containment, no-overwrite publication, Applications link, xorriso arguments, and temporary cleanup. Locked offline package `cargo check`, targeted rustfmt, `bash -n`, and `git diff --check` passed on macOS. No Ubuntu/xorriso execution or Linux runtime validation; this does not provide a native Linux package.

- 2026-11-18: Ported the macOS unified app packaging orchestration to `app-macos-packager` and reduced `scripts/package_unified_macos.sh` to a compatibility launcher. Main Info.plist declarations match the prior embedded manifest after restoring placeholders. Locked offline macOS `cargo check`, CLI help, targeted rustfmt, shell syntax, `plutil -lint`, template equivalence and `git diff --check` passed. A temporary `.app` built from existing release binaries passed nested ad-hoc signing and `codesign --verify --strict`, then was removed; license collection found 52 packages without local license files, so it was preview-only. No GUI was launched. The packaged upstream MIT Machunt Bash scanner remains an unported runtime component; overall migration and non-Rust cleanup remain incomplete.

2026-11-18 continuation: restored the active Rust migration plan. Revalidated clean `main` at `9b73d6d8`; current source inventory includes a substantial vendored Kudu Electron/TypeScript source tree in addition to Rust. Recorded the provisional upstream/first-party boundary in findings; next inspect package metadata, bundle allowlists and Rust call sites before deciding migration or cleanup. No code was changed in this discovery phase.

## 2026-11-18 Machunt LaunchAgent/LaunchDaemon checks moved to Rust
- The app skips upstream section 2 only when `--native-launch-persistence` is paired with `--app-integration`; standalone script behavior remains intact. Rust reuses the startup plist parser with Machunt-specific directory, hidden-file, symlink, disabled-file, and Program-first policies.
- Signature classifications match upstream ordering: Apple; Developer ID with a medium finding only when Gatekeeper assessment explicitly rejects; adhoc, unsigned, and invalid with high findings. The independent temporary/shared/hidden path rules can emit a second high finding. Native score penalties are explicit (4/12), avoiding the old UI-severity ambiguity.
- Plist reads cap at 500 entries, 16 MiB, 30 seconds plus at most one 3-second parse, and 1 MiB per plist. Signature assessment caps each command at four seconds and each output stream at 256 KiB, with a 90-second bounded stage. Timeouts and output failures produce generic notes rather than false invalid-signature alerts.
- Updated the existing demand/logger documentation and third-party notice. `rustfmt --check`, `bash -n`, locked offline macOS `cargo check --jobs 6`, and `git diff --check` passed. No tests, live startup/signature scan, GUI, or Windows/Linux build was run.
- Independent review compared source-directory order, system-root coverage, active `.plist` selection, Program precedence, hidden entries, symlinks, severity/score mapping, duplicate path findings, command limits, and standalone gating; no omission requiring a correction remains.
- Committed and pushed as `2383d4af`; local `main` and `origin/main` match and the worktree is clean.

## 2026-11-18 Machunt posture section moved to Rust
- Implemented a native Rust collector for SIP, FileVault, macOS firewall, Gatekeeper, SSH Remote Login, and Remote Management launch services; each fixed system command is bounded and state parsing fails closed.
- App mode now passes `--native-system-posture` alongside `--app-integration`; standalone MIT script mode retains its original section. Findings and score deductions are merged into the existing bounded report.
- Updated the existing demand/logger docs and `LICENSES/ThirdPartyNotices.md` with the upstream version, license, local modification, and validation boundary.
- Validation passed: `rustfmt --check` on the two Rust files, `bash -n OSXUtility/Resources/machunt.sh`, `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`, and `git diff --check`. No tests, Machunt run, live system probes, GUI, or Windows/Linux target builds.
- Independent review found the disabled states map to the same severity/score as upstream; unreadable/unknown states do not become findings; the app still caps displayed findings at 300. Remaining Machunt modules still depend on Bash, so this does not complete migration or authorize cleanup.
- Committed and pushed as `82eb68aa` (`feat(security): migrate Machunt posture checks to Rust`); `main` and `origin/main` match and the tracked worktree is clean.

## 2026-11-18 Machunt registered background-item checks moved to Rust
- The app skips shell section 3 only when `--native-background-items` is paired with `--app-integration`; standalone script behavior remains intact. Rust calls `/usr/bin/sfltool dumpbtm`, extracts nonempty `Name:` fields, maps them to the existing info finding/detail, and deducts one score point per item.
- Command deadline is eight seconds, each stream is capped at 2 MiB, and visible items are bounded by Machunt's 300-finding cap; extra names still affect score and count as hidden findings. Tool absence remains an empty result; timeout/output overflow produces generic truncated diagnostics.
- Apple Events login-item name query remains skipped because app-integration already disabled it. Modern registered background items were the app-visible section-3 behavior.
- Updated demand/logger docs and the upstream notice. `rustfmt --check`, shell syntax, diff check, and locked offline macOS app Cargo check passed; no tests, live `sfltool`, GUI, or Windows/Linux build were run.
- Independent review confirmed the exact `Name:` prefix extraction, low-to-info mapping, score deduction, command output source, skip gate, and user-facing detail. Commit `eb39980a` was pushed; `main` and `origin/main` align, worktree clean.

## 2026-11-18 Machunt cron/LoginHook/emond checks moved to Rust
- The app skips shell section 4 only with `--native-persistence-misc` plus `--app-integration`; standalone mode remains unchanged. Rust reports present `/etc/crontab`, non-hidden entries in cron/at spool directories (medium, -4 each), user/global LoginHook values (critical, -30 each), and non-SampleRules emond directory entries (medium, -4 once).
- Findings are now visible as Persistence records; the old app parser had counted these section records only as other findings. Output is sanitized/bounded and capped by the existing 300 display limit. Cron/at enumeration is bounded to 1,000 items and 20 seconds; `defaults read` is bounded to four seconds/256 KiB per stream; emond enumeration is bounded to 1,000 items.
- Text-only shell report data for user crontab contents, cron-file contents, and `/etc/periodic` file names remains excluded from the app JSON, where it was not previously surfaced. Standalone MIT script still emits it.
- Demand/logger docs and third-party notice updated. Targeted rustfmt, shell syntax, diff check and locked offline macOS app Cargo check passed; no tests, live system reads, GUI, or Windows/Linux build were run.
- Independent review compared target paths, `-e` semantics, root-only global hook, sample-name matching, score penalties and output visibility. Commit `d835072b` pushed; `main` and `origin/main` align, worktree clean.

## 2026-11-18 Machunt sections 5–7 moved to Rust
- Section 5 queries `profiles list -all` and `profiles show`, matching the three upstream markers and adding one warning/-12 without persisting raw profile output. Each command is bounded to 8 seconds and 2 MiB per output stream. Commit `e55b6321` pushed.
- Section 6 reproduces `kextstat` non-Apple filtering/header removal and active third-party `systemextensionsctl` filtering; each row is warning/-4. Commands are bounded to 8 seconds and 2 MiB per stream. Commit `2979a236` pushed.
- Section 7 reads the process list, excludes the same system path prefixes, classifies code signatures and independently checks temp/shared/Trash paths. Each finding is high/-12. Process output is capped at 4 MiB/8 seconds; signatures at 3 seconds/128 KiB per stream, 1,000 target processes and 45 seconds total. Commit `abeda8c4` pushed.
- Each native section is selected only with its paired app-integration flag; standalone Machunt remains unchanged. Demand/logger docs and the third-party notice are updated. Locked offline macOS app Cargo check, targeted rustfmt, shell syntax, and diff checks passed for the slices. No tests, Machunt, live profile/extension/process query, GUI, or Windows/Linux target build was run.
- Independent review checked severity and score mapping, filtering order, path exclusions, signature precedence, privacy, bounds, display cap, and standalone gating. `main` and `origin/main` are aligned after each push. Sections 8–23 and optional 24 remain Bash-backed, so scanner cleanup remains premature.

## 2026-11-18 Machunt sections 8–9 parity
- Section 8 and DNS/proxy informational output in section 9 never became JSON findings, and the app discarded the temporary text report. App integration now skips these invisible probes; standalone MIT script output remains unchanged.
- Section 9's `/etc/hosts` custom mapping detection is Rust-native, preserving managed GitHub block suppression, comment stripping, default localhost/broadcast entries, per-line medium/-4 findings, and `/etc/hosts` path attribution. Reads are capped at 1 MiB and findings at 300.
- Validation: targeted rustfmt, shell syntax, diff check, and locked offline macOS app Cargo check passed. No tests, lsof/scutil, live hosts read review, GUI, or Windows/Linux target build. Independent review compared AWK parsing rules, marker ordering, score, path, and skip gate.
- Commit `6ff653be` (`feat(security): migrate Machunt hosts checks`) pushed; `main` and `origin/main` align. Sections 10–23 and optional 24 remain to audit.

## 2026-11-18 Machunt sections 10–13 parity
- App integration omits sections 10 (browser extension inventory), 12 (recently changed files), and 16 (download inventory) because they produced only transient report text and no JSON records; independent script mode retains all of them. Section 17's persistent baseline remains disabled as before.
- Section 11 SUID/SGID scanning is now Rust-native over the same six roots, respecting regular-file type, setuid/setgid mode bits, `-xdev` device boundaries, and `/System/` output exclusion. Each match subtracts 12 and increments `other_findings`, matching the app parser's prior treatment. Enumeration caps at 100,000 entries/30 seconds and incomplete scans are noted.
- Section 13 uses the Rust regex crate to match the original suspicious startup command expressions in the same seven rc paths, excluding `path_helper`; one match per file subtracts 4 and remains an `other_findings` entry as before. Each file read is capped at 1 MiB. Added regex 1.13.1 direct dependency and mirrored MIT/Apache-2.0 licenses.
- Validation passed: targeted rustfmt, `bash -n`, `git diff --check`, and locked offline macOS app Cargo check. No tests, live SUID/rc scan, Machunt, GUI, or Windows/Linux target builds. Independent review verified the score/count behavior, scan roots and filters, grep pattern mapping, app-only skip gates, and unchanged standalone script path.
- Commit `cc6c7123` (`feat(security): migrate Machunt SUID and shell checks`) pushed; local and remote `main` align. Remaining sections 14–15 and 18–23 plus optional 24 are open.

## 2026-11-18 Machunt sections 14–15 moved to Rust
- Section 14 checks the same eight known IOC paths (critical/-30 each), then recursively finds names containing lowercase `apple` under the same three launch directories, reads `Program` or `ProgramArguments[0]`, and reuses the bounded signature classifier. Any non-Apple signature is high/-12. App JSON keeps these as other findings without added details.
- Enumeration is capped at 1,000 entries, 500 matching candidates, and 45 seconds; PlistBuddy has four-second/128 KiB bounds and shared codesign limits. Incomplete scans are diagnostic rather than presumed clean.
- Section 15 preserves scoring: one medium/-4 if sqlite3 is unavailable, else one medium/-4 for each unreadable user/system TCC DB scope (system scope only for effective root). The SQL outputs were informational and absent from app JSON, so Rust checks availability/readability only and does not read detailed grants.
- App flags skip the matching shell sections only when paired with app-integration. Standalone script remains unchanged. Locked offline Cargo check, rustfmt, bash syntax and diff check passed; no tests, IOC/TCC reads, GUI, or Windows/Linux build. Independent review checked all eight paths, case-sensitive plist basename matching, Program fallback, Apple signature decision, root scope, and penalties.
- Commit `c48feec1` pushed and local/remote `main` align. Sections 18–23 and optional 24 remain.

## 2026-11-18 Machunt sections 18–19 parity
- Section 18 now checks hidden login accounts (critical/-30), permissive root sudoers drop-ins (critical/-30 per matching file), or the existing non-root visibility warning (medium/-4). Informational account listings stay out of the app JSON.
- Section 19 checks root and current-user `authorized_keys`; every readable file with a nonblank, noncomment key line remains medium/-4. It counts lines only and never retains key text. Nonblocking open plus a regular-file check prevents a malicious FIFO from hanging the scan.
- App-only flags preserve standalone script behavior. DSCL commands are capped at 2 seconds/256 KiB per stream, account traversal at 1,000 users/45 seconds, sudoers at 1,000 files/1 MiB each, and key files at 1 MiB. Targeted format, shell syntax, diff checks, and locked offline app Cargo check passed. No tests or live account/filesystem probes ran.
- Independent review compared upstream filters, effective-root behavior, per-file scoring, app JSON visibility, path handling, partial-read limits, and standalone gates. Commit `1bce835d` was pushed; `main` and `origin/main` align. Sections 20–23 and optional section 24 remain.

## 2026-11-18 Machunt section 20 parity
- Rust queries bounded `arp -an` output and reproduces the upstream lowercase MAC matcher; any duplicate produces one medium/-4 finding and one other-finding count. The gateway, SSID, and raw neighbor output were info-only and remain omitted from app integration.
- App-only `--native-network-neighborhood` skips the script section; standalone mode is unchanged. Query limit is 8 seconds and 1 MiB per stream. Targeted rustfmt, `bash -n`, diff check, and locked offline app Cargo check passed. No tests or live ARP query ran.
- Independent review checked regex/case behavior, one-finding scoring, app JSON visibility, output bounds, and the standalone gate. Commit `120f5778` was pushed; `main` and `origin/main` align. Sections 21–23 and optional 24 remain.

## 2026-11-18 Machunt section 21 parity
- Rust checks `ConfigDataInstall` and `CriticalUpdateInstall`; either exact value `0` yields the upstream single high/-12 other finding. XProtect version text is not included because it never entered app JSON.
- Each defaults query is capped at 3 seconds/64 KiB. Unavailable or incomplete queries produce a generic truncated note, and raw preference output is not retained. App-only native flag preserves the standalone section.
- Targeted rustfmt, `bash -n`, diff check, and locked offline app Cargo check passed. No tests or local preference reads. Independent review checked exact-value handling, one-finding behavior, and gating. Commit `42f7a930` was pushed; `main` and `origin/main` align. Sections 22–23 and optional 24 remain.

## 2026-11-18 Machunt section 22 parity
- App integration now checks only `$HOME/.MacOSX/environment.plist` as a regular file; presence preserves one high/-12 other finding, and plist contents are not read. Upstream DYLD launch-item traversal depended on `LAUNCH_DIRS`, initialized only in section 2, which app integration skips; it was not app-visible and was not added.
- A paired native flag skips the old section in app mode while standalone Machunt remains unchanged. Targeted rustfmt, `bash -n`, diff check, and locked offline app Cargo check passed; no tests or live path inspection. Independent review verified `-f` semantics, app-mode scope, scoring, and standalone gating. Commit `c4e542a9` was pushed; `main` and `origin/main` align. Section 23 and optional 24 remain.

## 2026-11-18 Machunt app sections 1–23 parity
- Rust now checks user trust settings and, for effective root, admin trust settings. Any matching `Cert N:` line produces one high/-12 other finding; raw trust output is never stored. Each command is limited to 10 seconds and 2 MiB per stream. The optional section 24 is only run by the standalone script's `--deep`; the app never passes that option.
- App section 23 uses a paired native flag; standalone script output remains unchanged. Targeted rustfmt, `bash -n`, diff check, and locked offline macOS app Cargo check passed. No tests or live security-database query. Independent review checked both scopes, line matching, one-record scoring, bounded commands, and standalone behavior. Commit `602eea85` was pushed; `main` and `origin/main` align.
- All app-visible checks from sections 1–23 now have Rust implementations or preserve previous app JSON omissions. Next, eliminate the bundled Bash execution and packaging path; keep the standalone source until its optional CLI/report behaviors and licensing impact are audited.

## 2026-11-18 Machunt app audit fully Rust-native
- Replaced the Bash launcher/JSON-summary parser with a Rust-initialized report (score 100/A and the same effective-root note) followed by all native section collectors. The `.app` packager no longer copies `machunt.sh`; it still packages license notices.
- Kept the upstream MIT script in the source tree for standalone text/HTML/JSON and optional `--deep` workflows pending separate audit. `tempfile` remains needed elsewhere in the unified app.
- `rustfmt --check` for the touched Rust files, locked offline `cargo check --jobs 6 -p app-unified -p app-macos-packager`, and `git diff --check` passed. No app bundle, tests, system audit probes, or GUI run. Independent review verified every app-visible section 1–23 is either covered by a native collector or intentionally omitted where the old app JSON did not contain it; commit `aaec584a` pushed and remote aligned.

## 2026-11-18 Cleaner Plus rule-save diagnostics
- Routed rule-manager provider persistence failures through the shared Activity session-diagnostic stream with a fixed generic message and per-context sample limit of three. The page keeps the raw provider error and unsaved state for retry; the diagnostic does not add rule paths or provider output.
- Consolidated automatic-save preference and config-directory pre-save diagnostics at the shared persistence boundary so those failures are not recorded twice. The Activity handle is passed into the rule manager from app startup.
- Validation: locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, targeted `rustfmt --check` for the rule-manager panel, and `git diff --check` passed. The panel is shared and host-compiled, but its Windows-only constructor call is cfg-excluded on macOS; `rustup` was not available for a Windows target check. No tests, GUI, or rule writes were run. Independent review traced all `persist` callers and confirmed their UI errors/dirty state remain and no duplicate Activity save diagnostic is left in the surrounding callers.
# 2026-11-18 Kudu first-run onboarding migration
- Added the Rust four-step egui Material onboarding with only simplified Chinese, traditional Chinese, and English, plus optional autostart, tray, and Windows weekly scan choices.
- Onboarding completion/language/tray preferences import from the old Kudu config on Windows; completion and selected settings are written back. Windows schedules are created only when there is no enabled schedule and always use `auto_apply=false`.
- Added native sign-in setup: verified Windows Task Scheduler identity, macOS user LaunchAgent, and an ownership-marked Linux XDG desktop entry. New entries use `--startup`; the app hides into its tray on sign-in. macOS repairs stale managed paths/arguments with rollback, and unrelated or incorrectly labeled plist entries are preserved. Runtime failures enter sampled Activity diagnostics.
- Independent review caught and fixed Windows `Option<bool>` state comparison and macOS stale LaunchAgent handling. Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS app `cargo check` passed. No tests, GUI, Windows/Linux target compile, or login-item runtime operation. Existing Windows task arguments are preserved. No legacy source was removed; broad parity migration remains open. Commit `78dfcda8` and follow-up `d78b7dcf` are pushed; local and remote `main` match.
- Follow-up review made onboarding autostart migrate the old macOS `SMAppService.mainApp` registration transactionally: unregister before LaunchAgent setup and try to restore it if setup fails. The Monitoring control can still re-register it separately by explicit user action.


- 2026-11-18: Added path-free, sampled Activity diagnostics for Cleaner Plus diagnostic-export failures while preserving the detailed UI error; cancellation remains a no-op.

- 2026-11-18: Confirmed the Cleaner Plus global preferences and initial rules load-error paths already feed Rust Activity; no duplicate patch added. Current tracked non-Rust source audit: 3 Python, 227 PowerShell, 552 JS/TS, 7 shell and 1 batch files (includes vendored and tooling trees); no bulk cleanup until each retained feature/runtime boundary is resolved.

- 2026-11-18: Added fail-closed workspace trust read/write diagnostics for pi-rust chat, and carried the UI's resolved trust decision into session startup to avoid duplicate reads. Rustfmt, diff check, and locked offline macOS app-agent/app-unified cargo check passed; no tests or runtime trust-store operations were run.

- 2026-11-18: Added the five upstream Kudu macOS launch-plist heuristics to the bounded Rust Launch Item audit and its composite Security report. Startup parsing now retains ProgramArguments and JS-truthy RunAtLoad/KeepAlive state; findings are read-only, path display remains existing UI behavior, reasons are localized in simplified/traditional Chinese and English, and no commands are executed. First cargo check caught the synthetic OSXUtility login-item constructor missing the new fields; supplied its expected fixed launch arguments/state and reran successfully. Rustfmt and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed; no tests, GUI, or live plist scan were run. This does not close Kudu full-scan coverage.

- 2026-11-18: Independent review confirmed the heuristic predicates match upstream path/argument/RunAtLoad behavior, findings remain read-only advisories, both Security render paths translate the reason/category, and the no-findings text covers the added checks. Committed as `d3cf2f0134568b44e0aca64c88181c519e3920df` and pushed to `origin/main`; local/remote refs match and worktree is clean. Next resume the Cleaner Plus Python and first-party PowerShell parity audit. Full migration and legacy-source cleanup remain incomplete.

- 2026-11-18: Migrated the standalone HTCondor install orchestrator into `runtimes/app-htcondor-installer`; `scripts/install-htcondor.sh` now forwards to the Rust CLI. Host x86_64 macOS targeted formatting, locked offline Cargo check, CLI help/dry-run, shell syntax, and diff checks passed. No install/download, tests, Windows/Linux target build, or live system changes. The separate Windows PowerShell role installer remains for parity review; no non-Rust source cleanup is justified yet.
- 2026-11-18: Completed the HTCondor PowerShell entrypoint parity audit. Added Windows role flags (`--role`, `--central-manager`, `--plan-only`, `--log-path`) to the Rust CLI and reused `WindowsComputeSharing`; the provider now accepts a custom operation-log path while the unified UI keeps its existing default. Locked offline CLI and app-unified host checks pass; app-unified reports existing dead-code warnings. The Windows provider branch is not cross-compiled here; no tests, Windows build, MSI or installation ran.
- 2026-11-18: Committed and pushed HTCondor bootstrap/role migration as `9a8aa809` and `34d07a9e`; `origin/main` and local HEAD both resolve to `34d07a9e7af27cc4b8fac2a2447814ad4828a523`, and the worktree is clean. Global Rust migration remains active; no non-Rust cleanup was performed.

- 2026-11-18: Added pi-rust Material composer Ctrl+K/U/W kill operations, Ctrl+Y yank, bounded in-memory kill-ring state, and localized shortcut guidance. Review tightened exact modifier consumption and prevents deleting text whose kill entry exceeds the memory bound. Locked offline macOS `cargo check`, targeted rustfmt, and diff checks passed. Commit `4b1d1add` pushed to `origin/main`; no tests, GUI, or Windows/Linux validation ran. Remaining TUI editor, CLI/session, Kudu Electron, PowerShell/runtime, and cross-platform parity work remains open; no legacy cleanup performed.
- 2026-11-18: Added fixed-revision pi-rust `Alt+Y` yank-pop to the Material composer. It rotates the bounded ring and replaces the immediately previous yank after checking the saved Unicode character range/content; focus/edit changes invalidate the yank target. The associated printable text event is consumed so Option+Y cannot leak a glyph into the editor. Locked offline macOS Cargo check, targeted rustfmt, and diff checks pass. Commit `72204501` pushed to `origin/main`; no tests, GUI, or Windows/Linux validation ran.
- 2026-11-18: The next word-kill slice's first host Cargo check found a missing `LineMode::NextWord` enum variant; added it before proceeding. No unrelated files were changed.
- 2026-11-18: Extended the Material kill ring with pinned pi-rust `Alt+Backspace` and `Alt+D`/`Alt+Delete` word kills. Word range calculations match upstream boundaries and clamp at the current line; forward/backward kills coalesce in matching directions. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass. No tests/GUI or Windows/Linux build ran; pending commit/push.
- 2026-11-18: Added pinned pi-rust `Ctrl+]` / `Ctrl+Alt+]` character-jump mode to the Material composer. It consumes the target Unicode scalar, preserves any remainder of an IME text event, defers caret search until the next UI frame so current-frame edits settle, and preserves text events ordered before the binding. Locked offline macOS app Cargo check, targeted rustfmt, and diff checks pass with only existing warnings. No tests, GUI, or Windows/Linux validation ran; pending review/commit/push.
- 2026-11-18: Character-jump change independently reviewed and committed/pushed as `16fcba14`; `origin/main` advanced successfully. Next pinned editor controls are Ctrl+A/E line start/end.
- 2026-11-18: Material composer now consumes exact Ctrl+A/E to move to the current multiline line start/end, overriding egui's platform default for those Ctrl chords. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass; no tests, GUI, or Windows/Linux validation. Pending commit/push.
- 2026-11-18: Ctrl+A/E line navigation independently reviewed and committed/pushed as `de060e97`; `origin/main` advanced successfully. Next pinned editor controls are Alt+Left/Right word navigation.
- 2026-11-18: Added exact Alt+Left/Right word navigation to the Material composer using the pinned pi-rust boundaries and current-line limits. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass. No tests, GUI, or Windows/Linux validation ran; pending commit/push.

- 2026-11-18: Added exact Ctrl+D/Ctrl+J migration in the Material composer by remapping those key events to egui native Delete/Enter, preserving selection, newline joining, and egui undo behavior. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass with existing warnings; no tests, GUI, or Windows/Linux validation ran. Pending independent review and commit/push.

- 2026-11-18: Independent review caught egui 0.27 matching Shift+Command+Z through its undo branch before redo; changed synthetic redo to Command+Y.

- 2026-11-18: Ctrl+-/Ctrl+R native undo/redo mapping independently reviewed and committed/pushed as `36ebed29`; `origin/main` advanced. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass; no tests, GUI, or Windows/Linux validation ran. Next pinned editor binding: Ctrl+PageUp/Down.

- 2026-11-18: Added Ctrl+PageUp/Down caret movement by ten logical lines with target-column clamping to the Material composer. Targeted rustfmt, diff check, and locked offline macOS app Cargo check pass; no tests, GUI, or Windows/Linux validation ran. Pending review/commit/push.
- 2026-11-18: Refreshed tracked language inventory: 700 Rust, 552 JS/TS, 227 PowerShell family, 3 Python, 7 shell, and 1 cmd/batch; Swift and C# are zero. All Python is under Cleaner Plus upstream and all JS/TS under Kudu upstream. PowerShell source ownership and runtime reachability remain to be classified before any cleanup.
- 2026-11-18: Recorded the next implementation slice as migrating first-party Cargo action orchestration from `scripts/BuildRust.ps1` to Rust; only a bootstrap wrapper can remain until the final cleanup audit. No source edits yet.
- 2026-11-18: Confirmed sysinfo 0.40.1 supports lightweight process snapshots and parent traversal; confirmed the custom Cargo config targets repository `outputs/cargo-target`. Existing callers only need the `BuildRust.ps1 -Action` contract, so they can remain compatible with a bootstrap-only wrapper. No code edits yet.
- 2026-11-18: First host `cargo check --offline -p build-orchestrator` exposed that sysinfo 0.40.1 `System::new()` is fallible and that Cargo args were moved before failure formatting. Fixing both; no tests were run. An initial combined apply_patch was rejected because it tried to delete and add the same script path; it was split into valid patches and applied.
- 2026-11-18: Added `runtimes/build-orchestrator` and moved the seven BuildRust actions, Cargo/rustc process scanning, parent-chain exclusion, and an exclusive action lock into Rust. Reduced `scripts/BuildRust.ps1` to local toolchain bootstrap and runner invocation. First locked/offline host Cargo check passes; no tests run. Windows GNU runtime behavior is not exercised on this macOS host.
- 2026-11-18: Updated the existing cross-platform demand and logger with this build-orchestrator slice and its host-only verification boundary. The active PowerShell wrapper remains until its callers are moved and the complete cleanup audit is closed.
- 2026-11-18: Targeted formatter check, `cargo check --offline --locked -p build-orchestrator`, `cargo clippy --offline --locked -p build-orchestrator -- -D warnings`, and `git diff --check` pass. No tests run. This host has no `pwsh` or `rustup` executable on PATH, so PowerShell AST and Windows GNU target validation were unavailable; no Windows/Linux runtime claim.
- 2026-11-18: Started the next PowerShell ownership audit. The largest tracked groups are 121 third-party, 45 bundled PowerShell runtime, 19 first-party module, and 19 diagnostics files; no cleanup is justified from the extension inventory alone.
- 2026-11-18: Static call-graph search found legacy module references in the module set itself, a PowerShell regression file, and an archived release implementation; no deletion made. Must still inspect release manifests and dynamic packaging before retiring those scripts.
- 2026-11-18: Identified the Windows Kudu scanner as an explicit remaining parity gap (`KUDU_SCAN_FULL_COVERAGE_MIGRATED=false`) and confirmed release wrappers delegate to the existing Rust `antidefender-release` CLI. Added these as next-audit candidates; no files removed.
- 2026-11-18: Read the detailed Kudu scanner gap ledger. Existing Rust work includes Windows YARA filtering and partial compile diagnostics; full bundle/include and hit equivalence plus publisher/source integrity remain unverified. A previously confirmed manual-only updater cadence is intentional and is not an open migration item.
- 2026-11-18: Compared the high-level upstream Kudu scanner pipeline with the Rust scanner entry. Upstream scan behavior is platform-conditional (native AV on non-Windows; extra persistence on macOS); Rust implementation is platform-specific. Any closure must compare each platform branch and the returned findings/progress contract, not just engine names.
- 2026-11-18: Independent review confirmed that the Rust runner preserves the original seven Cargo command argument sets and sequential Validate behavior; the PowerShell bootstrap now preserves exception propagation (`throw`). Re-ran targeted formatting, locked offline helper check, Clippy with warnings denied, and staged diff check; all pass. Ready for local commit and previously authorized push. PowerShell AST/Windows target execution remain unverified on this host.
- 2026-11-18: Committed build orchestration migration as `4858aca9` and pushed `main` to `origin/main`; remote and local HEAD match. Selected release wrapper orchestration as the next contained build-tool migration slice, followed by Kudu scanner parity work.
- 2026-11-18: Final review found relative `LauncherOutputPath` compatibility had not yet been preserved when moving validation into Rust. The first patch context did not match the rustfmt-wrapped source; no file was changed by that attempt. Re-reading the exact function and applying narrower edits.
- 2026-11-18: During final review of release-wrapper migration, restored relative LauncherOutputPath support in Rust: normalize against the inherited caller directory and reject paths outside outputs before building the release tool. Locked offline helper check, Clippy with warnings denied, formatting, and diff checks pass; no tests run.
- 2026-11-18: Release build and finalization logic now routes through `BuildMain`/`FinalizeRelease` in Rust; PowerShell scripts only adapt their public switches. Relative LauncherOutputPath resolution and pre-build `outputs/` containment are preserved in Rust. Existing PowerShell static assertion updated; no tests run. Targeted helper fmt/check/clippy and diff check pass; PowerShell/Windows paths remain unverified.
- 2026-11-18: Final code review replaced generic array passing through nested `pwsh.exe` with named compatibility parameters mapped by the bootstrap; launcher paths with spaces remain a single bound string and are passed safely to Rust. No tests run. Final targeted formatter/check/clippy and diff checks pass.
- 2026-11-18: Independent review of the staged release-wrapper slice confirms the existing seven build actions are unchanged, BuildMain keeps MainOnly/path constraints, FinalizeRelease keeps validation-mode constraints, relative paths resolve from the caller directory, and release execution remains in the Rust CLI. No tests run. Staged diff check and targeted host Rust checks pass; ready for local commit and previously authorized push.
- 2026-11-18: Release wrapper orchestration is committed and pushed as `5119d579`; local `main` and `origin/main` match and the worktree is clean. Next migration lane: source-to-source Kudu malware scan audit, starting with publisher trust/signature provenance.
- 2026-11-18: Audited pinned Kudu publisher-trust and PE-heuristic sources against Rust core. Their trust/path and import-threshold behavior is already represented; no code change was needed, and this check does not close the broader scanner flag. Moving to the remaining YARA source-integrity contract.
- 2026-11-18: Kudu YARA source comparison found stale persisted version/update metadata when the server publishes identical rule content under new metadata. Updated Rust's updater to retain the compile/validation and staged rollback path, refresh metadata on content-identical bundles, and keep `changed` tied to content digest. Documented upstream HTTP 304 header optimization as still absent and retained the explicit manual-only update policy. Static review only so far; targeted format/check and independent code review remain.

- 2026-11-18: Kudu phase audit found that upstream supports Windows/Linux/macOS, but the Rust Kudu panel and provider are currently Windows-only. Linux ClamAV plus cron/systemd and macOS codesign plus cron/launchctl/plist are absent from the Kudu workflow; existing independent Rust security tools are not integrated into it. Recorded the confirmed cross-platform gap in the demand ledger. Next implement the shared scan contract/platform providers; no code or tests changed in this audit.

- 2026-11-18: Implemented a separate Rust POSIX persistence panel in the shared Security page. Linux checks crontab/systemd user services; macOS checks crontab/launchctl labels. Inputs and outputs are capped, commands use fixed absolute paths with deadlines, and systemd reads reject symlinks. Localized findings cover Simplified Chinese, Traditional Chinese, and English. The demand ledger records this as partial and leaves Kudu full coverage false.
- Validation so far: macOS target `cargo check --offline --locked --jobs 6 --config configs/.cargo/config.toml --target x86_64-apple-darwin -p app-unified --bin osxutility-unified` passed. Final formatting and diff checks are still pending. No tests, Linux target build, runtime scan, GUI, or system modification. Existing dead-code/future-incompatibility warnings remain.
- Tooling correction: rustfmt on `main.rs` recursively reformatted child modules. Reverted all unrelated formatter edits and re-applied only the intended `main.rs` module/state/render hunks. Future formatting will target the new module or set `skip_children=true`.
- Planning update patch used stale tail context and made no change; the progress note was appended after checking the current file tail.
- Final validation completed: targeted `rustfmt --edition 2021 --check` on the new module, `git diff --check`, and locked/offline macOS app `cargo check` all passed. The compiler reports the same pre-existing unused Android recovery and Homebrew code warnings plus the dependency future-incompatibility notice; the POSIX panel adds no warnings. Linux target/UI/runtime behavior remains unverified.
- Independent review compared each crontab condition with the pinned upstream implementation and caught an ordering restriction in the first Rust expression. Changed downloader and interpreter-pipe checks to independent predicates, matching upstream behavior; final formatter, staged diff, and locked offline macOS check passed after the correction.
- Structure review split the POSIX implementation into separate UI and scanner files, keeping the panel state and scan report responsibilities distinct. The first generated tuple alias omitted the reference marker on `&'static str`; rustfmt caught it before compilation, it was corrected, and the split modules then passed formatter checks and macOS cargo check.
- 2026-11-18: Follow-up API review confirmed the shared app-core Kudu provider/result/progress/advisory contract already exists. Corrected the demand ledger and plan: next work is POSIX provider/action implementations and UI routing, not extracting a duplicate contract. `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false.

- 2026-11-18: Rechecked the saved Rust migration plan and source inventory. POSIX persistence checks currently return a UI-local report while the shared Kudu result contract is platform-neutral; the existing Security card is explicitly read-only and cannot safely reuse Windows quarantine/allowlist actions. Next slice: convert POSIX persistence findings into shared `MalwareScanResult` advisories and warnings, route the existing POSIX panel through `KuduMalwareScanProvider`, and leave file actions disabled/absent until a real digest-bound POSIX provider is implemented. Python inventory remains three upstream files; no legacy sources are eligible for cleanup from this adapter alone.
- 2026-11-18: Implemented the POSIX persistence-to-Kudu adapter. The shared result now carries optional warning codes and a non-file `itemsReviewed` count (both omitted when empty/zero, preserving existing Windows serialized payloads); POSIX cron/systemd/launchctl findings map to bounded read-only persistence advisories, and the unified panel consumes the shared scanner trait. Cancellation now reaches bounded external commands and per-entry loops. Locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`, targeted rustfmt checks and `git diff --check` pass. No tests, GUI, actual scan, Linux/Windows build, or file actions ran. One initial patch had a stale test-literal context and applied no changes; after reading the exact fake scanner literal, the narrower patch was applied.
- 2026-11-18: Commit `b078a342` pushed to `origin/main`; `ls-remote` confirms remote and local `HEAD` match and the worktree is clean. Started the next Kudu security slice by confirming shared registrar contract and workspace dependencies for a Unix-only platform crate.
- 2026-11-18: Added `app-platform-posix::PosixMalwareScanRegistrar`: validates canonical non-root scan directories and in-root absolute regular files, rejects symlink chains, opens nonblocking with `O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK|O_NOCTTY`, hashes a bounded file snapshot, rejects stale/missing digests as a whole batch, and maintains a process-local 24-hour/10,000-entry ledger. Added it as a Unix-only app dependency. Locked offline macOS checks for the crate and unified app pass; formatting and whitespace checks are pending final review. No tests or filesystem operations were run. This is registrar infrastructure only; POSIX file scanning and quarantine/restore/allowlist UI remain outstanding.
- Registrar review refinements: configured roots capped at 128 and filesystem root `/` rejected; file open uses nonblocking/no-controlling-terminal flags to prevent FIFO/TTY behavior. Revocation inputs are count-bounded and validated before ledger mutation. A capacity tie review found timestamp-only pruning could evict same-millisecond new findings; insertion now makes room by evicting prior entries outside the incoming batch first. Final locked offline macOS Cargo check and targeted rustfmt pass.
- Final file-open review added a no-follow metadata precheck and descriptor device/inode comparison before hashing, so path replacement between check and open is rejected before a finding is registered. Final locked offline macOS check passes. The provider remains a prepared platform capability only; do not advertise scan/quarantine parity until the scanner and action trait are wired.
- 2026-11-18: Commit `9e13ed20` pushed after the first SSH attempt disconnected. `git ls-remote` confirms `origin/main` is `9e13ed20634e714a67fa07d0e37e9a0020f16806`; worktree is clean. Next: integrate `PosixMalwareActionProvider` into a real POSIX file scan, then implement secure quarantine/restore/allowlist before enabling the shared action panel.
- 2026-11-18: POSIX Kudu scanner now combines read-only ClamAV scanning of existing, non-symlink Downloads/Desktop/Documents directories with the existing persistence audit. ClamAV supports cancellation; detections receive digest-bound process-local registration only after root and safe-open hash checks. Partial status covers unavailable ClamAV/roots, timeout, truncated output, stale signatures, and unregistrable detections. POSIX UI shows the combined result in three languages and remains read-only because `MalwareActionProvider` lifecycle methods are not implemented yet.
- Validation: targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` passed. No tests, actual ClamAV scan, GUI, Linux/Windows build, or file action was run. Independent review checked scan-root containment and candidate-to-finding mapping; old-language sources remain ineligible for cleanup.
- Next: implement the POSIX quarantine/restore/allowlist lifecycle with atomic metadata persistence, preserve per-process scan authorization, then integrate the shared action panel only after security review. Keep Kudu full coverage false until platform-specific coverage gaps are audited.

- 2026-11-18: Completed the POSIX Kudu action lifecycle and routed it through the shared Material Security panel. Quarantine writes a private, atomic manifest entry before the no-replace move; restore verifies digest/root/target and rolls back on metadata failure; allowlist is hash-based and scanner suppression revokes stale process-local authorization. Added bounded nonblocking flock coordination across app instances and localized partial-scan warnings. The old read-only POSIX panel wrapper was removed after the shared panel replaced it.
- Validation: targeted Rust 2021 rustfmt checks, `git diff --check`, and locked/offline macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` pass. No tests, Linux target build, ClamAV scan, file actions, or UI run. Three compile issues were fixed: retain the digest after manifest construction, avoid let-chains unsupported by the crate edition, and remove a stale panel field after restoring `main.rs` from formatter noise. Rustfmt initially recursively touched child modules; all unrelated files were restored and only intended code is retained. Existing Android/Homebrew dead-code warnings and `block 0.1.6` future-incompatibility notice remain.
- Independent storage review found that an absolute `XDG_DATA_HOME` outside HOME or a group/world-writable parent could undermine the private leaf directory. Linux now accepts only XDG paths under canonical HOME; existing parent directories must be current-user owned, non-symlinks, and not group/other writable. Targeted rustfmt, diff check, and the locked offline macOS Cargo check passed again.
- 2026-11-18: Removed the migrated Defender engine-check PowerShell launcher and archived implementation; `antidefender-cli defender engine-check` remains the direct Rust command. Static caller/reference and manifest checks passed. A macOS-target `app-cli` check could not validate its Windows-only dependency graph (`app-platform-windows`); Windows target is unavailable here. No tests or Defender commands ran. Reclassified `runtimes/android-cleanad` as an external upstream gitlink, not first-party source. Next audit: remaining first-party Defender PowerShell compatibility frontends and module references.
- 2026-11-18: Removed the software-update PowerShell compatibility launchers and archive implementations. Rust `UpdateSoftware` retains WinGet/Chocolatey/StoreOnly, confirmation, paths/logs, and 0/2/1 outcomes. Static reference/hash/doc checks are the validation scope; no update or tests ran. Next: review `InvokeDefenderMaintenance.ps1` call-through parity.
- 2026-11-18: Committed the software-update adapter cleanup as `eb276ec4` and pushed to `origin/main`; remote `main`, local `HEAD`, and clean worktree were verified. Updated current migration notes to identify the 2026-11-06 wrapper record as historical. Next audit: direct call sites, release inclusion, and Rust mode/argument parity for `scripts/InvokeDefenderMaintenance.ps1`.
- Audit note: an initial zsh `rg` command used an unmatched `scripts/README*` glob and failed before searching; rerun with explicit existing directories/`rg --files` paths, no repository files were affected.
- 2026-11-18: Migrated Cleaner Plus location-launch diagnostics for cache migration, download organizing, and disk-space pages. Only the provider's explicit file-manager startup failures emit a sampled, path-free session event; stale candidate/path and unsupported-platform errors remain page-only. Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, Windows/Linux target compile, file-manager operation, or diagnostics export ran. Next: continue the residual Python background-error/user-workflow audit; keep compatibility/legacy sources until the full migration gate is met.
- Commit `5f3c11184eb5b0a9a4c6550211cea578966df4e4` was pushed to `origin/main`; `ls-remote` matched and the worktree was clean. Broader next slice: inspect the missing YARA-X stage in POSIX Kudu scanning and reuse existing Rust runtime/rule contracts where safe; keep `KUDU_SCAN_FULL_COVERAGE_MIGRATED=false` until all upstream stages are accounted for.
- 2026-11-18: Added a POSIX Rust implementation for the standalone ReversingLabs YARA-X scan page and macOS packaging for a validated active ruleset. Cargo initially used the uninstalled Windows default target; explicit locked/offline macOS check for `app-unified` and `app-macos-packager` passed. Targeted rustfmt and `git diff --check` passed; no tests, scans, UI, actual package assembly, or Linux/Windows targets ran. This does not migrate the separate Kudu cloud YARA bundle, POSIX rule updater, or Linux packaging; keep Kudu full coverage false and defer legacy cleanup.

- 2026-11-18 POSIX Kudu 云端 YARA-X：新增与 ReversingLabs 独立库分开的手动 bundle 更新和扫描；固定 HTTPS、不跟随重定向、50 MiB bundle/1 MiB 单规则/10,000 规则上限，复用共享排序 SHA-256 校验；按 macOS/Linux 规则文件名平台筛选并以当前 YARA-X 编译。缓存写入私有暂存目录，flock 保护并保留先前有效缓存；下载、校验、编译和激活有可取消进度。扫描仅限既有 Downloads/Desktop/Documents roots，并设文件/目录/大小/总量/时间/命中数上限；命中用 POSIX 摘要授权、allowlist 和共享隔离动作。Material 安全页现在在 POSIX 显示手动更新按钮，进度/错误及扫描警告有三语文案。锁定离线 macOS `cargo check`、定向 rustfmt、`git diff --check` 通过；未运行测试、真实更新/扫描、GUI、文件操作、Linux/Windows target 构建或 app 打包。Kudu 完整覆盖仍为 false，暂不清理非 Rust 源码。
- 2026-11-18 POSIX Kudu `Suspicious.DoubleExtension`：迁入独立于云端 YARA-X 规则缓存的 Rust 启发式，读文件时使用拒绝符号链接的安全打开，并以扫描字节的 SHA-256 绑定后续文件动作；YARA 签名命中优先避免同一路径重复报告。无规则缓存时仍返回双扩展发现，同时报告签名引擎不可用和 partial。定向 Rustfmt、`git diff --check`、锁定离线 macOS app check 通过；未运行测试、实际扫描、文件操作、GUI、Linux/Windows target 或打包。POSIX Kudu 扫描范围与其他上游阶段尚未全迁；所有遗留源仍保留。
- Commit `fcc00a01` was pushed to `origin/main`; `ls-remote` matched and the worktree was clean.
- 2026-11-18 macOS Kudu code-signature integrity: added a bounded, cancellable Rust call to `/usr/bin/codesign --verify --deep --strict`, preserved upstream unsigned-vs-tampered classification, and only authorized findings whose safe file digest was unchanged across verification. Linux keeps the ClamAV stage; macOS code signing runs independently. Locked/offline macOS `cargo check`, targeted Rust 2021 formatting, and `git diff --check` passed; no tests, real codesign scan, tampered fixture, actions, UI, or Linux/Windows build. Full Kudu scan coverage remains false.
- Commit `5ccf7a78` was pushed to `origin/main`; remote `main` matched and the worktree was clean. Next audit: compare POSIX `malwareScanDirs()` to Rust defaults and add the missing locations without exceeding existing scan and action bounds.
- 2026-11-18 POSIX Kudu scan-root parity: added the upstream Darwin/Linux malwareScanDirs roots with per-root maxDepth/maxFiles, root and file deduplication, global directory/file/byte/time limits, and native PathBuf root paths; paths unsupported by the UTF-8 threat/action contract are skipped and mark the scan incomplete. Explicitly added macOS `/private/tmp`, since `/tmp` can be a symlink and symlink roots are rejected. YARA-X, double-extension, and macOS codesign use the expanded roots; ClamAV remains limited to the three common user folders. Locked offline macOS cargo check, targeted rustfmt, and diff check pass. No tests, live scans, file actions, GUI, Linux/Windows target builds, or packaging ran. Full Kudu coverage remains false; legacy source cleanup is still unsafe.
- 2026-11-18 POSIX Kudu Hosts integrity: added no-follow `/etc/hosts` reading with upstream protected-domain/safe-target matching and 1 MiB, 8 KiB line, 20,000-line, and 256-advisory bounds. Read/encoding/format/limit issues mark System Integrity partial; findings are non-file advisories, and UI title/location/warnings are localized. Locked offline macOS app check, targeted rustfmt, and diff check pass; no tests, real Hosts scan, GUI, Linux/Windows build, or package run. Full Kudu coverage remains false; next gap: POSIX script-content analysis.

- 2026-11-18: Four parallel migration slices are implemented: POSIX standalone ReversingLabs YARA-X maintenance with three-version pruning, localized failures, and Unix UI wiring; shared app-core Kudu script-content analyzer with POSIX integration and localized partial warnings; Cleaner Plus data-directory read-failure Activity logging; case-insensitive CombinedScanUpdatePolicy parsing for PowerShell-compatible tokens. Documentation records ReversingLabs develop/SHA resolution, MIT license retention, and local rule-handling behavior.
- Planning documents were relocated to documents/planning/<task-id> per the updated AGENTS instructions; the active plan pointer now selects 2026-11-13-rust-migration. Targeted Rust 2021 formatting, git diff --check, and locked offline macOS-target cargo check passed after correcting the nested module path and YARA-X API call. No test suite, real YARA update/scan, Windows/Linux target build, or UI run has been performed.
- 2026-11-18: The first consolidated cargo check exposed a nested module path and three YARA-X API/temporary-directory compile errors; corrected them and reran the locked offline macOS-target app-unified check successfully. Existing Android/Homebrew dead-code warnings and the block 0.1.6 future-incompatibility notice remain. Windows-only Cleaner Plus UI and app-cli behavior were not compiled on this host.
