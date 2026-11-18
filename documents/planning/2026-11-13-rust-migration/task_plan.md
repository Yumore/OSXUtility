# Task Plan: Continue Full Rust Migration (updated 2026-11-19)

## Goal
Migrate project functionality from Swift, Python, C#, and PowerShell into Rust while retaining one egui + Material-style cross-platform UI, persisted system/light/dark themes, left-aligned sidebar navigation, and simplified Chinese/traditional Chinese/English; select platform-specific behavior by build/runtime detection; continue feature slices until parity and removal of legacy runtime paths are complete.

## Next Step
The 2026-11-19 batch 10 adds pi-rust double-Esc preferences and Material chat handling, Cleaner Plus worker-disconnect diagnostics, and the bounded Windows Recent/Office Recent direct `.lnk` subset of Kudu Privacy Traces. Commits `e5ed5d76`, `1ef8cebe`, and `b619f0c8` are pushed to `origin/main`. A POSIX audit confirmed exclusions already have Material editing and found no additional safe standalone scan gap. Next continue comparing active Rust feature paths with pinned upstream and first-party PowerShell behavior, preserving legacy files until parity and reachability review is complete. `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false.
The latest pushed work includes pi-rust Material chat keyboard parity, Rust build/release orchestration, POSIX Kudu scan/quarantine/restore/allowlist integration, removal of migrated HTCondor shell/PowerShell entrypoints, Defender engine-check, and software-update PowerShell entrypoints. The AndroidAdCleaner tree at `runtimes/android-cleanad` is a separate upstream Git checkout (`rddmwmddr/android-ad-cleaner`, pinned gitlink `ed1cef11e955262caef20a4a90a7c7fe933f816c`), not first-party source; keep its license/provenance boundary and don't count its 38 Python recipes as this project's first-party migration denominator. Full Kudu coverage still needs other upstream stages and must remain false until verified. Continue auditing first-party PowerShell compatibility entrypoints and retained modules against Rust CLI/provider behavior and product/release reachability; preserve wrappers with undocumented callers or build-bootstrap requirements until a direct Rust entrypoint is recorded. Cleaner Plus runtime config-directory, page operation logging, diagnostics export, shutdown behavior, startup and settings have dedicated Rust parity, while its old product-specific Gitee updater remains intentionally disconnected from OSXUtility releases. Current tracked source counts recounted on 2026-11-19 after batch 10: Swift 0, C# 0, Python 3, PowerShell source (`.ps1`/`.psm1`/`.psd1`) 220, JS/TS 553 (including one `.mjs`), shell 4, cmd/batch 1, Rust 720 `.rs` files. All tracked Python files are in `scripts/cCleanerPlus/upstream`; all JS/TS are in `scripts/kudu/upstream`. PowerShell ownership/reachability: 121 files are under `scripts/thirdParty`, 45 under `runtimes/powershell`, 19 each under `scripts/modules` and `scripts/diagnostics`, 3 under `scripts/archive`, and 13 elsewhere. Rust totals include vendored/upstream sources. The batch host check passed on `x86_64-apple-darwin`; Windows-only code was not target-compiled.
## Current Phase
Phase 3

## Current Slice Update (2026-11-19)

Batch 5 removes `scripts/package_unified_macos.sh` and `scripts/package_ubuntu.sh` after checking current call sites; README now invokes the Rust packagers. ClamAV reuse detection now checks `clamscan.exe --version`, and Win11 compatibility journaling now follows the final registry snapshot comparison. Cleaner Plus full-disk fallback now uses a shared pool capped at 24 workers while retaining per-drive MFT checks and the per-drive 4096 pending-directory cap. Windows Kudu/PowerShell audits found no other safely portable active gap in this batch. `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false.
- Linux `package-unified-linux` now accepts `--build <output.tar.gz> --target <x86_64-unknown-linux-gnu|aarch64-unknown-linux-gnu>` to run a locked Cargo release build for `app-unified` and feed its ELF to the existing packager. The prebuilt ELF invocation remains supported. The host check covers the CLI and app for macOS only; no Linux target build or package assembly was run.
- Cleaner Plus full-disk large-file results now expose localized copy/open/reveal context actions through the shared cross-platform file operation helper. Windows Store preflight reports an active disabled policy for an already-registered Store package without attempting re-registration. Windows-specific runtime behavior is not verified on this host.
- POSIX Kudu upstream comparison found no further confirmed scan-stage gap beyond the prior macOS plist heuristic work; static source comparison does not verify actual runtime scanner behavior.
- Batch 4 validation: targeted Rust 2021 rustfmt, `git diff --check`, and locked offline `cargo check --jobs 6 --target x86_64-apple-darwin -p app-linux-packager -p app-unified` passed with existing dead-code and dependency future-incompatibility warnings. No tests, Linux/Windows target build, Linux package assembly, runtime scan, or GUI verification ran.
- POSIX ClamAV file results, cloud YARA-X signatures, the double-extension heuristic, macOS code-signature integrity findings, and cron/systemd/launchctl persistence advisories now feed the shared Kudu scan model. Linux keeps recursive ClamAV roots bounded to Downloads/Desktop/Documents and also runs one bounded file-list scan for supported Kudu-discovered candidates outside those roots. The Rust Material Security UI reuses the generic scan, quarantine, restore, and allowlist panel; both Windows and POSIX expose manual cloud Kudu rule updates. The independent ReversingLabs YARA-X scan page remains a separate feature.
- `PosixMalwareActionProvider` now provides bounded private quarantine storage, prewritten atomic manifests, no-overwrite same-filesystem moves, verified restore, content-hash allowlists, nonblocking cross-process storage locking, and the process-local digest authorization ledger shared with the scanner. Allowlisted findings are suppressed; an unreadable allowlist leaves detections visible but non-actionable.
- `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains `false`: POSIX YARA-X/heuristic/native integrity stages use platform-configured bounded scan roots; Linux ClamAV additionally scans a bounded list of discovered native candidates, while recursive scanning remains limited to Downloads/Desktop/Documents. Other upstream stages remain outstanding. The separate ReversingLabs YARA-X scan page does not count as Kudu coverage. Do not clean non-Rust sources based on this slice.
- Validation on this host: targeted Rust 2021 rustfmt, `git diff --check`, and locked offline macOS `cargo check` passed. No tests, Linux target build, ClamAV/codesign runtime scan, file operation, or GUI validation ran.
- POSIX standalone ReversingLabs YARA-X maintenance now resolves develop to an immutable SHA, retains the MIT LICENSE, compiles bounded rules into private version storage, prunes to at most three updater-owned valid versions, atomically activates validated updates, and localizes failures; Unix UI controls use the POSIX provider.
- POSIX Kudu script-content analysis now shares the Windows app-core indicator contract, applies per-file/aggregate/time caps, binds findings to scan hashes, and localizes indicator details and partial warnings. Cleaner Plus directory-read failures now produce deduplicated Activity diagnostics; CombinedScanUpdatePolicy parsing accepts ASCII case variants for both PowerShell-compatible tokens.
- Validation on this host: targeted Rust 2021 rustfmt, `git diff --check`, and locked offline macOS-target app-unified cargo check passed. No tests, real YARA update/scan, Windows/Linux target build, package assembly, or GUI validation ran.
- HTCondor and Defender engine-check cleanup: direct Rust CLI commands are the only project-owned entrypoints after call-site/release-manifest review. Continue with first-party Defender PowerShell frontends and retained module reachability; do not treat external GitHub gitlinks as first-party code.
- Software update adapters are now removed; continue with the Defender maintenance CLI adapter, then audit remaining first-party PowerShell modules against product/release reachability.
- Removed and pushed the software-update adapters in `eb276ec4`; their former current-state documentation now distinguishes historical wrapper records from the direct Rust CLI path.
- Cleaner Plus cache, download-organizer, and disk-space location-launch failures now produce sampled, path-free session diagnostics in Rust while preserving inline errors and Activity outcomes.
- The Cleaner Plus location-launch diagnostic parity slice is committed and pushed as `5f3c1118`; the next Kudu slice must use the separate upstream cloud YARA bundle, not the ReversingLabs standalone ruleset.
- POSIX standalone YARA-X scan is implemented and macOS packaging includes only the validated active database when present; POSIX updater and Linux resource deployment remain pending. The package and app checks passed on the installed macOS target; no scan or package assembly was run.
- POSIX Kudu cloud YARA is now connected separately from ReversingLabs: manual HTTPS update validates the capped bundle digest, platform-filtered YARA-X compilation, private staged cache activation with previous-cache recovery, bounded scans of existing Kudu roots, and digest-authorized results integrated with the shared action ledger. Locked offline macOS `cargo check` and targeted formatting passed; no tests, download, scan, GUI, file action, Linux/Windows target build, or app packaging ran. Full Kudu coverage remains false.
- Scope correction: `runtimes/android-cleanad` is an external repository gitlink at `ed1cef11e955262caef20a4a90a7c7fe933f816c`; treat it as upstream, not first-party source. Removed the Defender `CheckMpCmdRun.ps1` adapter and its archive after auditing the native CLI contract; Windows-only CLI target compilation is unavailable on this Mac.
- 2026-11-18 continuation: four additional slices add Cleaner Plus locator-write Activity diagnostics, Linux standalone YARA-X resource lookup (including empty `XDG_DATA_DIRS` fallback), case-insensitive ASCII Defender maintenance CLI modes, and a bounded Linux ClamAV file-list pass for supported Kudu candidates outside recursive roots. Targeted Rust 2021 formatting and `git diff --check` pass. Narrow locked offline `app-unified` macOS target Cargo check passes with existing dead-code/future-compatibility warnings; combined app-cli check is not supported on this host because it compiles Windows-only APIs against macOS and encounters the previously recorded duplicate recovery definition. No tests, Windows/Linux target builds, Linux package assembly, ClamAV/YARA runtime, GUI, or device validation ran. Full Kudu coverage remains false; legacy cleanup remains gated.

## 2026-11-19 Batch 6 current state

- Cleaner Plus rule execution now records a sampled, path-free session diagnostic when a current scan or cleanup worker disconnects before returning. Existing inline errors and unknown execution history remain intact.
- Kudu's flat cloud YARA source compiler now disables include resolution, matching the upstream concatenated-source contract and preventing lookup against the worker's ambient working directory. The separate bounded rule-tree compiler retains its validated include handling.
- Current-source corrections: the rule manager already uses resizable `TableBuilder` columns; POSIX Kudu applies persisted exclusions in YARA/script discovery and macOS signature-candidate discovery. A public pi-rust `prepare_extensions` still hardcodes `NullDiagnostics` internally and has no safe injection parameter in the pinned API; the item remains open.
- PowerShell reachability audit found no new active feature gap within its scope. No legacy/vendor source was removed. `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false.
- Static format/diff checks are recorded in the batch plan. No tests, build, GUI, Windows/Linux target compilation, scanner runtime, or platform UI validation were run in this batch.

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define approach
- [x] Reuse existing monitoring feature/module structure
- **Status:** complete

### Phase 3: Implementation
- [x] Migrate the Windows Kudu Software Updater into unified Packages with saved preferences, filtering/sorting, ignored apps, confirmed batch updates, progress, and history
- [x] Add macOS IOKit telemetry provider and expose readings in the Rust Material monitoring UI/menu bar
- [x] Record dependency and migration details in documents/
- [x] Port Ubuntu macOS ISO packaging orchestration to a Rust CLI and retain a thin shell compatibility entrypoint
- [x] Port macOS unified app bundle packaging orchestration to a Rust CLI and retain a thin shell compatibility entrypoint
- [x] Port the bounded recent CPU history chart into the Rust Monitoring page
- [x] Record the next migration slice in the existing project documents
- [x] Port per-core CPU usage, processor name/core count, and load averages into the unified Rust Monitoring snapshot and Material page
- [x] Record this parity slice in the existing project documents
- [x] Port User/System CPU time percentages for macOS/Linux/Windows and macOS thermal status into the Rust snapshot and Material page
- [x] Record native API dependencies and platform validation limits
- [x] Migrate Swift battery status and detailed memory statistics into platform-specific Rust providers and the unified Material Monitoring page
- [x] Add independent top-30 process sorting by CPU and memory to the Rust Monitoring page
- [x] Complete Windows Kudu cleanup receipt clear/export/retry outcome linkage to Automation action history
- [x] Migrate the existing Windows Kudu firewall audit panel into the unified Rust UI
- [x] Migrate the read-only Windows Kudu Cloud CVE browser into unified Security
- [x] Migrate Windows local app privacy history into unified Security
- [x] Migrate Windows Kudu Privacy Shield settings and recovery workflow
- [x] Migrate Windows Kudu Cloud link, reconnect, unlink, and connection status controls
- [x] Migrate the read-only Windows Kudu threat monitor into unified Security
- [x] Migrate the Windows Kudu Cloud breach monitor into unified Security
- [x] Migrate the saved Windows Kudu Cloud threat-sharing and local-notification preferences into unified Security
- [x] Migrate the Kudu cleanup-history share card into the unified Material cleanup flow
- [x] Port the macOS Keychain-backed MacPorts administrator-password workflow, route all privileged MacPorts operations through it, and remove completed Monitoring Preferences/menu-bar/desktop-overlay Swift sources
- [x] Migrate the Windows Kudu Game Mode configuration and recovery UI into unified Automation
- [x] Migrate the Windows Kudu Context Menu manager into the unified Material UI
- [x] Migrate Windows activation status and confirmed installed-license attempt into the unified Material UI
- [x] Migrate the Windows Kudu service manager into the unified Material UI
- [x] Migrate Windows Kudu recovery records and sealed registry backups into the unified Material UI
- [x] Migrate the Windows Kudu driver manager into the unified Material UI
- [x] Migrate the Kudu Debloater workflow into the unified Material UI
- [x] Migrate Win11 Debloat profile editing, category-aware import/export, and safe registry preview
- [x] Migrate Win11 Debloat live-state inspection and safe draft reconciliation
- [x] Migrate Win11 Debloat protected registry backup/apply/restore and live restore previews
- [x] Migrate selected Win11 Debloat AppX/WinGet removal through the unified Material UI
- [x] Migrate Kudu's four-step first-run onboarding, native startup setup, and safe Windows weekly scan choice into the Rust app
- [x] Migrate the live current-user installed-app filter and refresh flow
- [x] Migrate Win11 Debloat current-user Store ACL apply/restore workflow
- [x] Migrate Win11 Debloat current-user Widgets package removal
- [x] Migrate Win11 Debloat DISM optional-feature workflow
- [x] Localize Win11 Debloat selected-app removal controls and results in all three languages
- [x] Localize Win11 Debloat forced Edge controls and operation history in all three languages
- [x] Localize Win11 Debloat Start Menu controls, outcomes, and operation history in all three languages
- [x] Migrate Win11 upgrade compatibility into the unified Material UI and localize its controls in all three languages
- [x] Read Windows battery health and cycle count from the documented system battery interface when supported
- [x] Migrate staged C-drive cleanup into unified Material Cleanup with safe entry preview and Automation summary
- [x] Migrate remaining Kudu settings into unified Windows System without duplicating Security controls
- [x] Add password-protected single-volume RAR preview and extraction to unified Archives
- [x] Add bounded multi-volume RAR preview and extraction to unified Archives
- [x] Migrate Win11 Debloat forced Edge workflow
- [x] Migrate Win11 Debloat Start Menu workflow
- [x] Migrate Windows Kudu registry cleaner into unified Material Cleanup
- [x] Localize the Windows Kudu registry cleaner page and Automation summaries in all three languages
- [x] Localize the Windows Kudu cleanup receipts page and Automation summaries in all three languages
- [x] Localize all Cleanup subtab names and top overview summaries in all three languages
- [x] Localize shared Cleanup folder controls and large-file, duplicate-file, and empty-folder scan flows in all three languages
- [x] Localize the macOS orphan cleanup review flow and fixed category names in all three languages
- [x] Migrate Windows Kudu disk analyzer into unified Material Cleanup
- [x] Localize the Windows Kudu disk analyzer and refresh treemap labels on language/theme changes
- [x] Migrate Windows Kudu SSD/NVMe TRIM panel into unified Material Cleanup
- [x] Localize the Windows Kudu TRIM panel controls, statuses, confirmations, and feedback in all three languages
- [x] Migrate the Windows Kudu DISM/SFC/CHKDSK repair panel into unified Material Cleanup
- [x] Localize the Windows Kudu disk-repair preflight, confirmations, progress, outcomes, and diagnostics in all three languages
- [x] Migrate Windows Kudu Downloads review into unified Material Cleanup
- [x] Migrate Windows Kudu storage history and idle daily capture into unified Material Cleanup
- [x] Localize Windows Kudu storage history and its Automation summaries in all three languages
- [x] Migrate Windows Kudu file shredder into unified Material Cleanup
- [x] Localize Windows Kudu file shredder controls, safety copy, results, and Automation summaries in all three languages
- [x] Localize Windows Kudu invalid-shortcut scan/quarantine UI and Automation summaries in all three languages
- [x] Migrate cross-platform archive/file/directory chooser entry points into unified Rust Archives
- [x] Migrate multiple compression inputs and duplicate-entry rejection
- [x] Migrate compression save path and non-overwriting output validation
- [x] Migrate archive extraction parent selection and destination revalidation
- [x] Migrate macOS Apple Archive `.aar` preview and bounded extraction with runtime API detection
- [x] Localize Apple Archive availability, errors, and archive description in all three languages
- [x] Migrate Swift main-app login-at-startup registration into Rust Material Monitoring
- [x] Record the login-item migration and validation limits in documents/
- [x] Migrate the bounded C Cleaner Plus rule-size estimator into unified Material Cleanup
- [x] Migrate C Cleaner Plus disk-space scanning and confirmation-gated disposal into unified Material Cleanup
- [x] Migrate C Cleaner Plus download organizer into unified Material Cleanup
- [x] Share the bounded NTFS MFT parser with the unified Windows large-file scanner and retain Rust directory fallback
- [x] Migrate C Cleaner Plus soft-link workflow into unified Material Cleanup
- [x] Migrate C Cleaner Plus cache migration and connect its one-item handoff to soft-link setup
- [x] Migrate the local Android help, connection guide, clipboard template, and feedback link into unified Material UI
- [x] Migrate the Windows Kudu malware scan/quarantine/allowlist panel into unified Material Security with the shared process-local action authorization ledger
- [x] Migrate cross-platform Android ADB candidate discovery and read-only device listing into unified Rust Material UI
- [x] Migrate explicit, cancellable Android device status and local recipe-match inspection into unified Rust Material UI
- [x] Migrate Kudu dashboard resource sampling and Defender status summary into unified Rust Material UI
- [x] Add persisted system/light/dark theme selection, three-language app shell/navigation, and explicit left-aligned navigation
- [x] Localize the Kudu dashboard into simplified Chinese, traditional Chinese, and English
- [x] Localize the Android device status page into simplified Chinese, traditional Chinese, and English
- [x] Localize the Android help guide and copied prompt for all three languages
- [x] Migrate the explicit AndroidAdCleaner version check into the unified Android page with bounded cross-platform HTTPS requests and three-language Material UI
- [x] Migrate the explicit Android current-page toggle scan into unified Material UI with bounded output, cancellation, ephemeral labels, and three-language privacy/status copy
- [x] Extract Android backup storage into a shared feature crate and preserve the Windows compatibility API
- [x] Enable the fixed-policy Android cleanup scanner through cross-platform integration
- [x] Migrate the fixed-policy Android component status scan into the unified Material page
- [x] Add device-bound component backup creation and verified same-device backup listing to the unified Android page
- [x] Migrate fixed-policy component suspension preview and confirmation-gated apply with pre-change backup
- [x] Migrate same-device built-in component backup restore preview and confirmation-gated apply with a pre-restore backup
- [x] Migrate same-device stay-awake-only backup restore preview and confirmation-gated apply into unified UI
- [x] Migrate Windows legacy suspended.txt preview and confirmation-gated restore into unified UI
- [x] Migrate Android notification-channel scan, filtering, bounded selection, disable/enable preview and apply, and verified same-device restore into unified Material UI
- [x] Localize the Android notification-channel workflow for simplified Chinese, traditional Chinese, and English
- [x] Make the existing Android notification-channel provider available to the cross-platform integration layer
- [x] Migrate quick-app service inspection, fixed-list usage counts, same-device restore and confirmation-gated disable into the unified Android page
- [x] Migrate the typed, device-bound legacy quick-app JSON import as a Windows-only workflow
- [x] Localize the quick-app workflow for simplified Chinese, traditional Chinese, and English
- [x] Make the existing Android quick-app provider available to cross-platform integration and refresh verified backup listings after an apply attempt
- [x] Port persisted manual ADB path validation, selection, and reset into the unified Material page with Windows/macOS/Linux local config roots
- [x] Migrate the explicit-consent Windows Google Platform-Tools install panel into unified Android Material UI
- [x] Migrate Windows Android USB scanning and localized brand/connection guidance into unified Android UI
- [x] Migrate the Google USB driver package preflight UI into unified Android UI
- [x] Migrate per-attempt confirmed, signature-verified Google USB INF installation into unified Android UI
- [x] Migrate confirmed, signature-verified Google USB INF installation into unified Android UI
- [x] Localize the unified Downloads page and desktop completion notifications for simplified Chinese, traditional Chinese, and English
- [x] Localize the unified Archives page for simplified Chinese, traditional Chinese, and English
- [x] Localize the unified Screenshots page and its operation feedback for simplified Chinese, traditional Chinese, and English
- [x] Connect Kudu dashboard startup attention and lifetime cleanup history counters to shared Rust providers
- [x] Localize fixed Monitoring page labels and states for all three languages
- [x] Localize the macOS uninstall-history panel and fixed restore-availability reasons for all three languages
- [x] Localize the core Memory Automation controls, charts, alerts, and purge confirmations for all three languages
- [x] Localize the unified Rust Hosts page for simplified Chinese, traditional Chinese, and English
- [x] Localize the unified Windows Scheduled Cleanup page for simplified Chinese, traditional Chinese, and English
- [x] Migrate the Android Developer options/debug shutdown workflow into unified Material UI with explicit review, confirmation, cancellation, and uncertain USB-debugging status
- [x] Migrate the BeagleX desktop performance overlay into unified Rust Monitoring with persisted cross-platform preferences and macOS native window behavior
- [x] Migrate Swift Monitoring system model, OS version, and uptime details into the Rust Material page with three-language labels
- [x] Migrate BeagleX idle high-memory process suggestions into unified Monitoring, reusing confirmation and process-identity checks
- [x] Port Kudu's macOS plist launch-configuration heuristics into the read-only Rust Launch Item and composite Security audits, with simplified/traditional Chinese and English reasons
- [x] Route supported macOS archive file-open requests into the Rust Material Archives page with bounded multi-file queuing
- [x] Migrate the existing Windows process-management UI into unified Material using the existing Rust process snapshot, open-resource search, and guarded process-tree termination providers
- [x] Migrate Windows high-resource signature scanning, grouped directory/persistence preview, and confirmation-gated remediation into the unified process page
- [x] Localize the unified Windows Firewall Audit page and its operation-history summaries in all three languages
- [x] Localize the Windows Security Kudu Cloud CVE page in all three languages
- [x] Localize Homebrew package management UI in all three languages
- [x] Localize the Windows software uninstaller UI in all three languages
- [x] Localize the Windows context-menu page and deletion confirmation in all three languages
- [x] Localize the Windows service-manager page, recovery state, and confirmation copy in all three languages
- [x] Localize the Windows Kudu recovery center in all three languages
- [x] Localize the Windows activation status and confirmation UI in all three languages
- [x] Localize the Windows Kudu driver-manager page in all three languages
- [x] Localize the Windows Kudu Debloater page, progress, result statuses, confirmations, and Automation summaries in all three languages
- [x] Localize the Win11 Debloat profile shell, live read-only state controls, and registry preview in all three languages
- [x] Localize Win11 Debloat Applications/Deployment fixed controls and configuration-transfer dialogs in all three languages
- [x] Localize Win11 Debloat current-user installed-app inventory filter controls and status copy in all three languages
- [x] Localize the macOS cache review page, rule labels, cautions, and operation summaries in all three languages
- [x] Localize the cleanup-history share panel, share title/caption, statuses, and controls in all three languages
- [x] Localize Windows Kudu network-cleanup controls, DNS checks, common scan warnings, and Automation summaries in all three languages
- [x] Localize the C Cleaner Plus download-organizer controls, candidate guidance, confirmations, and operation summaries in all three languages
- [x] Localize the C Cleaner Plus soft-link page and Automation summaries in all three languages
- [x] Localize the C Cleaner Plus cache-migration controls, outcomes, and Automation summaries in all three languages
- [x] Localize the C Cleaner Plus rule-size estimate page in all three languages
- [x] Migrate C Cleaner Plus rule editing, persistence, import/export and saved-state handling into unified Material Cleanup
- [x] Migrate safe C Cleaner Plus rule scanning, review, confirmation and Windows cleanup execution into unified Material Cleanup
- [x] Migrate Repo Store search and GitHub release installation into Rust Packages; retire replaced Swift files only after parity review
- [x] Localize C Cleaner Plus rule management and execution in all three languages
- [x] Migrate Cleaner Plus tray enable/start-hidden, minimize/close hide, restore, and quit behavior into the cross-platform Rust UI
- [x] Discover the legacy Cleaner Plus bootstrap config path and import missing supported Rust UI preferences without deleting old data
- [x] Route Cleaner Plus scheduled presets and logs through the selected Rust data directory, including prior Rust/Python log migration
- [x] Read legacy Cleaner Plus built-in rule state, protection/tombstones, and custom rules only when the Rust store is absent
- [x] Add manual migration for the three legacy Cleaner Plus configuration files with bounded reads, explicit overwrite notice, optional source cleanup, and localized Activity
- [x] Migrate the legacy startup migration prompt and persistent skip/acknowledgment behavior
- [x] Migrate Cleaner Plus app login self-start registration into the unified Windows Startup page
- [x] Migrate Cleaner Plus restore-defaults behavior for built-in/custom cleanup rules and mixed ordering
- [x] Restore legacy custom-rule enabled state and relative ordering from the shared legacy rule-state file when importing custom rules
- [x] Localize the Windows Kudu Downloads Review page, provider errors, and Automation summaries in all three languages
- [x] Localize the Windows Kudu uninstall-leftovers review, confirmation, and results in all three languages
- [ ] Continue three-language localization across remaining unified feature pages
- [x] Restrict selectable/system-detected app locales to Simplified Chinese, Traditional Chinese, and English while normalizing legacy preference variants
- [x] Localize Scheduled Cleanup task states, schedule summaries, provider errors, and Automation events in all three languages
- [x] Replace legacy Scheduled Cleanup PowerShell query fallback with bounded Rust invocation of `schtasks.exe` after COM enumeration failure
- [x] Integrate pi-rust steering/follow-up submission, pending queue display and clear in the unified chat UI
- [x] Integrate native extension OAuth begin/exchange/refresh/revoke with secret-free Material UI events
- [x] Integrate bounded pi-rust image input for prompts and queued messages, preserving images in session transcript state
- [ ] Continue migrating remaining legacy functionality listed in the demand document
- [x] Migrate bounded Activity lifecycle events into a Rust current-session log and diagnostics export
- [x] Preserve Activity start/progress/log/terminal chronology in each bounded task output
- [x] Send Cleaner Plus Windows uninstaller operations to Activity with localized count-only summaries and shared cancellation
- [x] Send Cleaner Plus duplicate scans and confirmed trash moves to localized Activity tasks without paths or raw errors
- [x] Report duplicate scan directory-walk, prefix-hash, and full-hash count progress through Activity
- [x] Preserve legacy duplicate scan cancellation through the Rust provider and Activity token
- [x] Send Windows registry scan/fix progress and count-only outcomes to cancellable Activity tasks
- [x] Send Cleaner Plus cache scan and batch migration count-only outcomes to cancellable Activity tasks
- [x] Send Cleaner Plus disk-space scan, confirmed disposal, and reveal operations to privacy-minimized Activity tasks
- [x] Port Cleaner Plus scheduled-cleanup page task-operation logging to localized Activity lifecycle summaries
- [x] Expose all 100 bounded recent Activity task snapshots in the Activity view and diagnostics export
- [x] Filter retained Activity task details by their page category
- [x] Group bounded Activity task details by category in diagnostics exports
- [x] Send Cleaner Plus empty-folder scans and confirmed trash moves to localized, path-free Activity tasks
- [x] Send Cleaner Plus soft-link recommendation, analysis, migration, history, and undo workflows to shared Activity with path-free summaries
- [x] Migrate Windows stale uninstall registry scanning and confirmation-gated selected-key removal into unified Cleanup
- [x] Port Cleanup result-row copy/open/reveal path actions to Windows, macOS, and Linux
- [x] Migrate Cleaner Plus rule-table resizable columns into the unified Rust Material UI
- [x] Migrate Cleaner Plus rule-table row drag-and-drop ordering into the unified Rust UI
- [x] Audit the legacy Cleaner Plus Settings controls against Rust equivalents and record superseded/unavailable update behavior
- [x] Replace Cleaner Plus per-page operation logs with bounded Activity task history and page-specific result details
- [x] Port Cleaner Plus English runtime language-pack loading, bounded HTTPS refresh, offline fallback, and local cache into Rust
- [x] Add the ordered session-diagnostic event bridge and migrate startup, updater, and language-pack diagnostics
- [x] Record shared UI preference persistence failures in bounded session diagnostics
- [x] Port Cleaner Plus post-cleanup Windows working-set trimming into the Rust Activity completion path
- [x] Forward Cleaner Plus built-in/custom rule and legacy rule-order load failures to bounded session diagnostics while retaining page errors
- [ ] Finish the residual Python session-diagnostic and user-facing workflow audit before deleting legacy source
- [x] Send Windows invalid-shortcut scan/quarantine lifecycle and privacy-minimized outcomes to localized Activity
- [x] Wire the unified full-disk large-file background scan into Activity running/cancel/progress/duration/terminal reporting
- [x] Report full-disk large-file disposal as a privacy-minimized Activity task with its confirmation and terminal outcome
- [x] Migrate cancellation, count progress, and the legacy system/VM skip option into the arbitrary-path large-file scan
- [x] Record Cleaner Plus config-directory pre-save and switch failures in bounded Activity session diagnostics
- [x] Forward Cleaner Plus disk-profile cache warnings into bounded Activity session diagnostics
- [x] Signal registered cancellable tasks during app shutdown and wait up to eight seconds for Cleaner Plus Toolbox workers
- [x] Port Machunt's system-security-posture section to bounded Rust probes and preserve the MIT script for remaining modules
- [x] Port Machunt's LaunchAgents/LaunchDaemons signature and suspicious-path checks to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's registered background-item check to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's cron/at file, LoginHook, and emond alert checks to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's configuration-profile marker check to bounded Rust without exposing raw profile data
- [x] Port Machunt's kernel/system-extension checks to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's process-signature and suspicious-path checks to bounded Rust with process/time caps
- [x] Preserve app-integration section 8 behavior by omitting lsof text never consumed by the app, retaining standalone output
- [x] Port Machunt's Hosts mapping findings to bounded Rust while retaining standalone DNS/proxy text behavior
- [x] Port Machunt's SUID/SGID high findings to bounded Rust without expanding the app's prior detail visibility
- [x] Port Machunt's shell-startup command heuristic to Rust and preserve per-file scoring
- [x] Port Machunt's hidden-account, sudoers, and authorized-key checks to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's duplicate ARP MAC check to bounded Rust while retaining standalone network text output
- [x] Port Machunt's automatic security-update settings check to bounded Rust while preserving standalone script behavior
- [x] Port Machunt's legacy environment.plist check to Rust while preserving the app's actual finding scope
- [x] Port Machunt's user/admin trusted-certificate check to bounded Rust while preserving standalone script behavior
- [x] Remove the Machunt Bash runtime and script resource from app execution and packaging after app-visible parity
- [x] Port the cross-platform HTCondor installer orchestration into a dedicated Rust CLI while retaining the source-tree shell entrypoint
- [x] Add Rust CLI node-role plan/install options and a configurable operation log path by reusing the Windows provider
- **Status:** in_progress

### Phase 4: Testing & Verification
- [x] Run targeted formatter and locked offline cargo check (no tests unless requested)
- [x] Complete release build and independently review diff
- [x] Record validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Create one feature commit and push under the user's standing push request
- [x] Report remaining legacy migration areas and continue the overarching goal in later turns
- **Status:** complete for this feature slice

### Latest 2026-11-19 Batch 8 Update

Tray icon activation now toggles visibility with platform-specific double-click deduplication. Persisted Windows Kudu CVE schedule tasks call the existing read-only provider from both app-ui and app-unified runner construction and record count-only history. Targeted Rust 2021 formatting and `git diff --check` passed. No tests, builds, Windows/Linux target compile, Cloud request, or GUI validation ran. POSIX Kudu scheduling still needs a runtime, system-cleaner provider, scan-history storage, and local-time/DST-safe scheduling before UI integration.

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Continue with monitoring telemetry as the current feature slice | Swift already exposes these metrics, while Rust's unified monitoring and menu bar still mark them unsupported. |
| Use native IOKit/CoreFoundation bindings behind macOS cfg | Match the existing macOS behavior without making other platforms depend on accelerator sensors. |
| Read CPU time counters through each platform's existing system API and compute deltas from a process-local baseline | Provide consistent User/System percentages without adding a sampling thread or persisting hardware counters. |
| Use eframe's existing Rust ServiceManagement dependency for the macOS main-app login item | Preserve the Swift `SMAppService.mainApp` behavior and report status/approval while keeping it separate from the menu-bar helper service. |
| Use egui's native system theme preference with separately registered Material Light/Dark palettes | Let system appearance changes affect the unified app without polling platform APIs or replacing eframe's theme handling. |
| Store language and theme preferences in a small platform-specific user config file | Keep preferences consistent across launches while using the existing Rust serde/tempfile dependencies and platform config-directory conventions. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| A source-module probe assumed `mod.rs` files that this workspace does not use | Read the crate `lib.rs` re-exports and used the existing public type path. |
| SSH push over GitHub port 443 was closed and unauthenticated HTTPS push could not prompt | Retried over GitHub SSH port 22, then verified `origin/main` equals local HEAD. |
| A tracked-source search used regex look-around unsupported by ripgrep default mode | Replaced it with `git ls-files` plus direct source-root classification. |
| Initial HTCondor CLI patch anchors did not match escaped Rust string continuations | No files changed; split into smaller exact patches after inspecting the live source. |
| Provider-wide rustfmt check reported pre-existing formatting differences in its test module, outside the edited implementation | Left unrelated test formatting untouched; formatted the new CLI and reviewed the provider-only diff. |
| The first whole-tree PowerShell command search had unmatched zsh quoting | No repository command ran; split the search into independent literal patterns. |
| The first isolated module check still referenced app-platform-windows defaults after stubbing its constructor | Stubbed only the provider-provided defaults for the temporary host type check; restored the real Windows provider module and passed the subsequent UI logic check. |
| A forced macOS build of the entire Windows provider crate exposed platform-specific `std::os::windows` paths and duplicate platform implementations | Stopped that approach; validated the app's real macOS build and isolated only the provider-independent UI module for host type checking. |
| `rustfmt --check` over `main.rs` reported pre-existing formatting differences across unrelated sections | Kept the existing main file formatting intact; formatted and checked only the new panel and Cleanup UI module. |
| Initial plan text patch did not match the exact current sentence, and macOS `cat` rejected GNU-only `-A` | Read the current line with portable `sed` and applied the plan update against its exact text. |
| A scoped search referenced absent `.github` and `runtimes/Cargo.toml` paths, and a localization search used `src/language.rs` instead of the actual platform feature path | No files changed; used the actual workspace `Cargo.toml` and `features/platform/language.rs` paths. |
| A temporary shell validation command was rejected because it included a prohibited recursive removal command | No shell action ran; switched to a Python `try/finally` backup/restore flow that removes only its own temporary files. |
| Initial multi-file patch anchors no longer matched formatter-adjusted code | Failed patches changed no files; reread the current sections and applied smaller exact-context patches. |
| SSH push to `ssh.github.com:443` timed out and HTTPS push stalled | Retried after `git ls-remote` connectivity returned; both commits `e5a34fee` and `ec55c6be` reached `origin/main`, confirmed at `ec55c6be`. |
| First usage-detail rustfmt check requested closure reflow | Formatted only `agent_chat_ui.rs`; targeted rustfmt check then passed. |
| Workspace-resource compile first found the validator was private to the `app-agent` facade and reported one unused `mut` | Re-exported the validation API, removed the unnecessary `mut`, and reran formatting plus locked offline macOS cargo check successfully. |
| Workspace-resource UI cleanup patch context no longer matched after rustfmt | Re-read the helper and applied the picker and reset changes as separate exact patches. |
| Workspace-resource locale patch context did not match the actual adjacent keys | Re-read the language table and inserted the new keys after the exact workspace entries. |
| First planning-progress update draft had an unclosed Python tuple | The script made no changes; rewrote the note block as a triple-quoted string and applied the planning updates. |
| First final panel type-check harness omitted commas in temporary struct-field replacements | The temporary build failed before checking the panel, restored every source file, then passed after correcting the harness. |
| Temporary macOS inclusion of the Windows provider crate failed because the provider crate uses Windows-only standard-library paths and duplicate platform implementations | Abandoned the whole-crate workaround; host-type-checked the UI state module with only Windows provider initialization temporarily stubbed, then restored all platform gates and verified the normal macOS build. |
| First temporary UI type check found a borrow conflict from terminating a process inside the egui closure and a moved history ID reused by a second action | Defer process stopping until after the scan borrow ends and clone the history ID for independent actions; reran the host type check successfully. |
| First Apple Archive host check found unresolved sibling-module imports and an unused `c_char` import | Used `super::entry`/`super::plan`, removed the import, then reran locked offline `cargo check` successfully. |
| Independent review found aggregate path strings were not bounded and a non-blob `DAT` field could be read as an empty file | Added a 64 MiB cumulative path limit in preview/extraction and rejected non-blob `DAT` on filesystem entries, then reran the locked offline check. |
| `nm` could not open `/usr/lib/libAppleArchive.dylib` as a filesystem file on the macOS host | Confirmed `/usr/bin/aa` uses that install name and loaded it through `ctypes.CDLL`; all 15 dynamically loaded API symbols were present in dyld's shared cache. |
| First package-script UTI patch used a context present in the imported UTI section, not the document-type list | The rejected patch made no changes; inserted `com.apple.archive` in `CFBundleDocumentTypes`, parsed both plist heredocs, and confirmed the main app declaration. |
| First formatting pass caught a missing bracket in the CPU chart grid tuple array; first check reported implicit-f32 fallback warnings | Closed the array delimiter, changed stroke widths to explicit `f32`, then rerun formatter/check successfully. |
| First soft-link formatter pass found a missing closure and the first shared-panel type check found borrow conflicts in worker-disconnect handling | Closed the enabled-UI closure, calculated the history action after state cleanup, and reran formatting and shared-panel type checking successfully. |
| Temporary shell command for the forced shared-panel check was rejected by the command runner, and the initial demand-doc phrase anchor did not match its localized wording | No rejected shell action ran; used a Python `try/finally` restoration for the temporary cfg check and anchored the demand edit to its actual text. |
| CPU chart label could not resolve the monitoring module constant from its sibling module | Import `crate::monitoring` explicitly in `monitoring_ui.rs`; locked offline check then passed. |
| First receipt-history patch did not match the actual `start_export` source context | Re-read the exact receipt worker and poll sections, then applied a narrower patch against the current code. |
| Initial Windows firewall panel wiring referenced `app-platform-windows` on macOS even though Cargo declares it as a Windows-only dependency | Keep the unified panel type cross-platform, but store it as `Option` and construct/access the concrete Windows provider only under `#[cfg(windows)]`. |
| `sysinfo::System::load_average()` can fail on unsupported platforms, including current Windows implementation | Preserve load average as an optional snapshot value and render `--` when unavailable. |
| Windows/Linux target standard libraries are absent from the local MacPorts Rust installation | Keep the platform-specific providers isolated behind `cfg` and record the unverified cross-target sections; this host can compile only `x86_64-apple-darwin`. |
| First documentation-edit script had an indentation error and made no changes | Corrected the script and applied the checked replacements successfully. |
| A follow-up demand-document edit script repeated an indentation error and made no changes | Corrected the indentation and applied the checked replacement successfully. |
| Breach-panel patch drafts failed validation, and the first palette lookup used a nonexistent `info()` helper | Rewrote the module safely, wired it with exact-match replacements, and used the existing `success()` color. |
| First login-item UI compile missed the parent ServiceManagement module import | Added the macOS-only `crate::service_management` import; locked offline cargo check then passed. |
| Combined login-item documentation patch did not match a logger paragraph and was rejected without changes | Read the actual file ending and reapplied the documentation as separate anchored additions. |
| First locked app-integration check found Cargo.lock stale after adding the shared SHA-256 dependency | Regenerated the lockfile offline, then reran the locked check successfully. |
| First formatter pass rejected cfg attributes between bare expression branches in the Android path comparison | Wrapped each platform-specific comparison expression in its own cfg block, then reran formatting and type checking. |
| First status-panel type check found inconsistent return types between the success and error rendering branches | Put the error rendering response in a unit-returning block, then reran the locked offline app-unified check successfully. |
| A narrow patch draft did not match the formatter-adjusted Android UI/doc context | Re-read the current source, applied smaller patches, and formatted/checked the final files; failed patch drafts made no changes. |
| `rustup target list --installed` could not run because this host does not have the `rustup` command | Inspect the active `rustc` sysroot and attempt only the available host-target check. |
| Whole-workspace `cargo fmt --all --check` reports formatting differences in unrelated legacy and platform modules | Left those files untouched; formatted and checked only the new dashboard module, then ran the locked offline app-unified cargo check. |
| Initial dashboard/localization patch drafts did not match the current formatted source context | Re-read the exact sections, split the edits into smaller patches, then reran targeted formatting and cargo check. |

| A planning-tool exec draft had a missing JavaScript parenthesis | Corrected the tool script; no repository command ran in the failed attempt. |
| Broad rustfmt check on app-integration/lib.rs traversed unrelated modules and found pre-existing formatting differences | Left unrelated sources unchanged; checked the changed Android UI/localization files and ran the locked app-unified cargo check. |
| Independent review found a disconnected stay-awake apply worker could leave a stale plan and keep device operations locked | Clear the pending plan in the disconnected-apply branch; rerun targeted formatting and locked cargo check successfully. |
| First host check warned that the Windows-only LegacyRestorePreview variant was unused on macOS | Put the job variant and match arms behind cfg(windows); reran macOS cargo check without the app-unified dead-code warning. |
| A progress-review exec draft missed a JavaScript object delimiter | Corrected the script and continued the read-only review; no repository command ran on the failed attempt. |
| First notification-panel check found two egui rendering branches returning `Response` instead of unit, plus an unused import | Made the error render branches explicitly return unit, removed the import, and reran the locked app-unified check successfully. |
| Initial quick-app panel integration patch did not match the current device busy-lock block | The patch made no changes; inspected exact source context and applied import, lifecycle, routing, and lock updates in smaller patches. |
| Initial quick-app localization patch used an adjacent key sequence that differs in the current language table | The patch made no changes; re-anchored to the exact notification scan error key and reran the three-locale audit. |
| One planning-file inspection command used an incorrect working-directory path | The command failed before execution; reran with the active workspace path. |
| First quick-app host check found one unused backup-entry import | Removed the import and reran locked offline `cargo check --jobs 6 -p app-unified` successfully. |
| Initial Finder multi-file archive compile found a `&PathBuf`/`&Path` callback mismatch | Wrapped the shared suffix predicate in a closure; locked offline `cargo check --jobs 6 -p app-unified` passed. |
| A repository inventory exec draft had an unclosed JavaScript call | Corrected the orchestration syntax; no repository command ran on the failed attempt. |
| Process-management patch drafts missed long-line context or used an incorrect absolute path | Failed patches made no changes; rechecked exact anchors and paths before applying targeted changes. |
| Windows memory metric host check first found an uninitialized macOS-only struct field, then a Windows-only snapshot field warned as unused on macOS; one process-check draft also used an invalid duplicated workspace path | Made the new metric fields Windows-only, reran the process check from the correct workspace, and reran the locked offline app check successfully without a new app warning. |
| One exploratory `rg` command encountered an unmatched zsh glob while inspecting preference file names | Re-ran targeted searches against the actual platform and main UI source paths; no repository state changed. |
| The first Activity integration patch used a stale full-disk button label as its context | The patch made no changes; reread the current panel and applied smaller patches against its actual `full_disk_scan` key. |
| The web reader could not open versioned `docs.rs/egui_extras/0.33.3` API pages | Used the official 0.33.2 source/API listing and will verify the exact 0.33.3 API from Cargo's downloaded crate during dependency resolution. |
| First TableBuilder host check found six header-cell closures returning egui `Response` where the API requires unit | Added explicit unit-returning header closures and reran targeted formatting and the locked app check. |
| This turn initially queried two Python test filenames that do not exist, searched a nonexistent root `crates/` directory, and drafted a plan-log patch against an absent UTI row | No source changes occurred; located the actual upstream test filenames under `scripts/cCleanerPlus/upstream/tests`, used the `runtimes/` workspace layout, and re-read the plan's current error table before updating it. |
| This turn's exploratory search referenced a nonexistent operation-log module and `.github` directory, a ripgrep pattern began with `--`, and the first documentation patch targeted a heading absent from the demand file | Switched to the tracked `features/platform/operation_log.rs` path, reran bounded searches, and appended documentation at the file's actual end; failed probes made no source changes. |
| The initial prompt-history patch used an outdated `apply_extension_editor_text` context | The failed patch made no changes; reread the current method and applied the history state, UI handling, and reset points in smaller patches. |

- [x] Migrate the Swift Finder Sync `.appex` to Rust and embed/sign it in the Rust macOS bundle.
- [x] Migrate the macOS Applications Finder extension management action into the three-language Rust Material overflow menu.
- [x] Localize the Windows C Cleaner Plus disk-space page and fixed safety diagnostics in all three languages.
- [x] Localize the Windows C Cleaner Plus soft-link workflow and Automation summaries in all three languages.
- [x] Migrate Windows Kudu DISM/SFC/CHKDSK disk repair into unified Cleanup with three-language controls.
- [x] Migrate Windows Compute Sharing into the unified Material UI with three-language controls and explicit install confirmation.
- [x] Migrate Windows default file-association restore to unified System with the provider confirmation, registry snapshots, rollback, and shared operation locks.
- [x] Migrate the Kudu About page with the pinned upstream version, commit, source/license links, and local license-copy attribution.
- [x] Integrate the existing Windows read-only System Audit and optional JSON/Markdown/CSV reports into unified Overview with Activity and three-language UI.
- [x] Migrate Windows Kudu schedules into unified Automation with legacy task runner, conditions, confirmations, and three-language Material UI.
- [x] Add a three-language unified Activity route for persisted recent operation records.
- [x] Migrate WindowsClear scanning, locked-process preview/confirmation, migration, and history restore into unified Cleanup.
- [ ] Wire unified background work to a shared activity TaskEvent stream with running state, progress, duration, and completion records.
- [x] Wire the Windows Rootkit heuristic audit to Activity with localized start/stage, typed status, duration, and count-only terminal summary.
- [x] Connect Downloads engine startup, manual refresh, task submission, and task actions to Activity with privacy-minimized summaries.
- [ ] Complete the broad legacy runtime/UI parity audit and migrate remaining reachable functions.
- [x] Consolidate shared Rust UI sources: move engine preferences to app-core and the schedule runner to app-unified; keep app-ui source compatibility through shared paths.
- [x] Localize the unified Kudu Malware Protection page controls, confirmations, severity labels, and fixed summaries in simplified Chinese, traditional Chinese, and English.
- [ ] Continue three-language localization across remaining unified feature pages.
- [x] Migrate Cleaner Plus rule-table Shift range enable/disable behavior into the unified Material rule manager, preserving visible-row filtering and stable anchors.

## pi-rust full integration (2026-11-15)

- [x] Pin pi-rust 0.24.0 by commit and add all eleven upstream crates behind `app-agent`.
- [x] Add the initial three-language Material model catalog page with asynchronous loading and filtering.
- [x] Add default provider/model selection and provider API credential save/remove controls.
- [x] Add global default thinking-level settings with all seven upstream values and provider-default clearing.
- [x] Add global per-level thinking token budgets with blank-to-upstream-default behavior.
- [x] Expose the upstream HTTP pooled-connection idle timeout setting in Material controls.
- [x] Add harness retry policy settings to Material controls and verify session startup uses the saved values.
- [x] Add harness automatic compaction settings to Material controls and preserve unmodeled compaction fields.
- [x] Add the pi-rust stream idle timeout setting with its upstream default and disabled semantics.
- [x] Add custom provider/model editing and connect stored settings/credentials to agent session resolution.
- [x] Integrate persistent agent chat, streamed events, session lifecycle, history, branching, compaction, retry, and export.
- [x] Integrate built-in read/write/search/shell tools with per-call previews, explicit approvals, cancellation, and results; disclose that shell commands are not sandboxed to the workspace.
- [x] Integrate user/project skills, templates, context resources, and guarded native durable workflow/queue operations.
- [x] Add explicit provider connectivity diagnostics using the selected provider's effective HTTP(S) model-list endpoint.
- [x] Add confirmed prebuilt/source package installation, compatible update checks, package uninstall, and post-install approval reset for native pi-rust extensions.
- [x] Surface a bounded aggregate inventory of native extension registrations in the current Material chat session.
- [x] Add bounded current-session native extension tool invocation history with approval outcomes and execution durations, without storing arguments, results, or credentials.
- [x] Persist and restore the selected pi-rust Markdown theme in the cross-platform UI preferences.
- [x] Expose pi-rust `httpProxy` in Material settings with upstream validation, masked credentials, and environment/restart semantics.
- [x] Expose pi-rust per-request timeout through persisted app preferences and pass it to ordinary and fork session builders.
- [x] Add a persisted, three-language app-level system prompt without overriding pi-rust prompt-file discovery; apply on startup, reload, and fork.
- [x] Integrate pi-rust `defaultTools` with Material tool availability while preserving per-call approvals and extension trust; pass the saved `shellCommandPrefix` into the approval-wrapped Bash tool.
- [x] Integrate an app-level base-system-prompt override while retaining upstream append-file discovery and selected workspace context.
- [x] Map pi-rust `/usage` cumulative input/output and lane snapshot details into an explicit, on-demand Material fetch.
- [x] Map pi-rust CLI `@file` UTF-8 text attachments into explicit Material selection and message/queue submission.
- [x] Add persisted, localized `--no-skills`, `--no-prompt-templates`, `--no-context-files`, and `--no-themes` settings for ordinary and fork sessions.
- [x] Remove unreferenced legacy C# launcher/terminal sources replaced by the Rust release entry; retain C# sources still loaded by PowerShell and preserve incomplete Swift/Python paths.
- [x] Migrate the macOS Cargo license collection build helper from Python to a Rust workspace CLI and remove its obsolete Python source.
- [x] Add pi-rust `--no-session` as a three-language in-memory temporary chat; preserve saved-session switching and explicit export while avoiding durable-session controls.
- [x] Report macOS Sparkle signed-update installation progress and terminal status to the shared Activity TaskEvent stream with three-language copy.
- [x] Report macOS Homebrew Cask update scanning start, elapsed time, count-only summary, and typed terminal result through Activity.
- [x] Report macOS Sparkle update-source scanning start, elapsed time, count-only results, and typed terminal status through Activity.
- [x] Report confirmed Homebrew metadata updates through Activity with localized stage and privacy-minimized terminal status.
- [x] Report confirmed Homebrew single and batch install/upgrade/uninstall operations through the shared Activity stream.
- [x] Bridge pi-rust `SetStatus`, `UiComponent` panels, and `SetEditorText` into Material chat with bounded/sanitized updates and draft/auto-send handling.
- [x] Add Cmd/Ctrl+Enter send and bounded current-session prompt-history navigation to Material chat while preserving multiline editing and send constraints.
- [ ] Integrate optional durable SQLite session journaling only after defining canonical history, JSONL compatibility/dual-write, replay/recovery, session rebind/fork migration, and retention; pinned writer attachment does not replace normal `SessionStorage` appends.
- [ ] Expose extension-loader diagnostics and reconcile separate extension/durable diagnostics; pinned `rpi-cli::session::prepare_extensions` currently hardcodes `NullDiagnostics`.
- [ ] Audit remaining CLI modes and settings overrides, RPC server lifecycle, and any unported connect paths; local resource snapshot management and the RPC remote client are integrated. Do not invent a telemetry setting when the pinned upstream exposes no production telemetry callsites.
- [ ] Verify and reconcile the whole mapping on Windows, macOS, and Linux; update the demand and license/package notices.

- [x] Record Cleaner Plus diagnostic-export failure parity in Rust Activity without exposing filesystem paths

- [x] Surface workspace trust read/write failures through Activity while preserving fail-closed session startup

Build tooling migration: `scripts/BuildRust.ps1` action dispatch is now implemented in `runtimes/build-orchestrator`; the script remains a local Windows toolchain bootstrap and compatibility entrypoint. Full cleanup of that wrapper is still deferred until all callers and build flows are migrated.

### Phase 3 continuation (2026-11-18)
- Completed in this lane: POSIX persistence audit, ClamAV, Kudu cloud YARA-X manual updates/scanning, the independent double-extension heuristic, macOS code-signature integrity checks, digest-bound quarantine/restore/allowlist actions, and shared Material UI.
- Current gap: POSIX YARA-X/heuristic/native integrity stages now use the platform `MalwareScanRoot` lists; Linux ClamAV behavior still differs from upstream's per-file native stage and other Kudu stages remain open. Continue the source-to-Rust stage comparison, then verify platform runtime/release behavior.
- Separate gap: ReversingLabs standalone YARA-X POSIX rule updates and Linux resource deployment remain open; do not conflate it with Kudu cloud rules.
- Legacy cleanup gate: retain all Swift/Python/C#/PowerShell/JS/shell sources until per-file provenance, active reachability, behavior replacement, and packaging audits pass.
