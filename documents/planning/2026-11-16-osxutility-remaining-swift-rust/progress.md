# Progress Log

## Resumed Audit: Homebrew Streaming Parity (2026-11-16)

### Current Status
- **Phase:** 8 - Delivery
- **Overall:** Homebrew streaming parity is closed; all 31 audited Swift product sources remain retired after cutover and reference checks.

### Actions Taken
- Confirmed the old Swift runner used `/usr/bin/script` with a 50×200 pseudo-terminal, `TERM=xterm-256color`, CR/LF line streaming, ANSI/control cleanup, rounded percentage extraction gated by `#`, duplicate suppression reset on “downloading”, and a rolling 50,000-character capture.
- Added a macOS PTY command path and a direct-process fallback for non-macOS hosts. Install/upgrade/uninstall and metadata update operations now send cleaned output through a bounded channel.
- Preserved Cask install `--force`, Swift's token/Formula operation labels, last-line failure message, and per-line durable Homebrew output logging through a bounded background writer.
- Extended Activity task snapshots and UI to retain and display a bounded command-output transcript. Explicitly close the output sender before publishing the terminal result so the UI drains all output before completing the task.
- Corrected `ThirdPartyNotices.md`: retain Applite attribution for PTY progress and the Homebrew fallback, identify the retired uncalled catalog search accurately, and mark the XStats Swift sampler as retired with no XStats-derived Rust source.
- Added Italian, Spanish, French, German, Portuguese, Japanese, and Korean translations for the new Activity command-output heading, while preserving existing legacy-table fallback.
- Reviewed process-output draining, bounded channel/log retention, task event ordering, failure-line selection, Cask flags and labels, and the Homebrew operation-log path. `git diff --check` passed; rustfmt passed for the four changed Activity modules and `operation_log.rs`.
- Reconfirmed `OSXUtility/` contains zero `.swift` sources and the scoped hidden build-manifest search finds no `.swift`, `swiftc`, or `xcodebuild` references. The cutover matrix still contains 31 Swift entries.
- Cargo dependency fetching succeeded after bypassing the blocked workspace mirror. `cargo check --locked --target aarch64-apple-darwin` then stopped before the product crate: the Apple target standard library is not installed, and host build scripts cannot link because `link.exe` resolves to GNU Coreutils (`link FILE1 FILE2`) instead of the MSVC linker. Compilation remains unverified; no tests were added or run.
- Final scoped review found no additional migration-scope defects. Existing assets/entitlement edits and the two pre-existing untracked Rust application files were preserved; no files were staged or committed.

### Verification
| Check | Result |
|------|--------|
| Planning validator | Passed: 8 phases are valid |
| `git diff --check` on tracked migration edits | Passed |
| `rustfmt --check` on changed Activity modules and `operation_log.rs` | Passed |
| Swift source/build reference inventory under `OSXUtility/` | 0 `.swift` files; no `.swift`, `swiftc`, or `xcodebuild` build references |
| Swift-to-Rust cutover matrix | Passed: 31 source entries |
| `cargo check --locked --target aarch64-apple-darwin` | Attempted; blocked by missing Apple target std and Windows host linker (`link.exe` is GNU Coreutils) |
| macOS runtime validation | Not run in this Windows environment |
| Tests | Not run; none were requested |

### Remaining Work
- No implementation work remains in the approved Swift migration scope. Compilation needs a complete Windows host linker toolchain and the Apple Rust target; macOS runtime validation requires a macOS host.

## Session: 2026-11-16

### Current Status
- **Phase:** 8 - Delivery
- **Started:** 2026-11-16
- **Overall:** All 31 audited Swift product sources are retired after Rust cutover and reference checks; implementation and static review are complete.

### Actions Taken
- Read the brainstorming and planning-with-files instructions; classified this as architectural migration work.
- Confirmed the approved scope: all remaining first-party Swift under `OSXUtility/`; Cleaner Plus Python and third-party/toolchain source are deferred.
- Appended the approved migration design to `documents/demands/2026-11-08-rust-cross-platform-integration.md`.
- Inventoried 31 Swift files. Live inspection corrected an earlier finding: ten legacy `.lproj/Localizable.strings` resources exist (`en`, `it`, `es`, `fr`, `de`, `pt`, `ja`, `ko`, `zh-Hans`, `zh-Hant`); Rust currently exposes three languages.
- Scoped Git status found preserved user changes in assets/entitlements, mode-only Swift edits to `Port.swift` and `PortsManager.swift`, and the two pre-existing untracked Rust application files `macos_app_inventory.rs` and `macos_uninstaller.rs`. None have been changed or removed.
- Aligned monitoring/automation memory accounting to Mach-derived free bytes when present, process history to the memory-sorted sample, macOS swap pressure to exact swap-out rate with a non-macOS fallback, menu-bar memory to active+wired+compressed bytes, and network aggregation to exclude the legacy virtual-interface prefixes.
- Added bounded, atomic Rust MacPorts queue persistence with one-time legacy `persistedInstallQueue` import, validation, and the existing 100-port execution limit.
- Added a macOS-only bounded Rust `operations.log` writer and wired menu-bar setting changes, queue edits, MacPorts operations, and source updates.
- Re-enabled the existing Rust installed-app UI on macOS; its previous early return made the Rust scan/update interface unreachable. Added bounded concurrent App Store lookup by bundle ID, version matching, Store links, and a confirmation-backed `mas` update action when an Apple track ID is available.
- Added the legacy System/English/Italian/Spanish/French/German/Portuguese/Japanese/Korean/Simplified Chinese/Traditional Chinese language choices, imports the prior `applicationLanguage` setting, and embeds the ten `.strings` tables for exact English-template lookups with English fallback.
- Matched legacy System language behavior by defaulting preferences to `System` and reading macOS `CFLocaleCopyPreferredLanguages` before environment fallbacks. Added explicit Italian/Spanish/French/German/Portuguese/Japanese/Korean text for the new Rust App Store panel labels that do not exist in the legacy string tables.
- Extended durable operation logging to Homebrew and App Store actions, Sparkle installation stages/results, installed-app update-check summaries, memory alerts/purges, MacPorts operations/source/queue changes, and menu-bar settings.
- Completed source mapping: MacPorts category search and Homebrew cask FTS search have no reachable Swift UI or external caller; the Swift workspace service only opened the HTTPS update page, which Rust already exposes through its URL action.
- Confirmed there is no tracked Xcode project or Swift package manifest referencing these sources. Localization tables remain required by Rust `include_str!` and will stay as resources.
- Independent static review covered the changed monitoring/automation behavior, MacPorts queue persistence and actions, App Store/Sparkle/Homebrew application flows, language selection and preference migration, operation logging, and all source retirements. `git diff --check` found no whitespace errors; unrelated asset/entitlement edits and pre-existing Rust application files were preserved.
- Planning file validation passed with eight phases. No tests were added or run. A temporary Rust 1.100.0 toolchain was installed after verifying the official installer checksum. `rustfmt --check` passes for all three new modules; the workspace-wide formatter check reports existing formatting drift across unrelated files, so formatting was reviewed only for migration changes.
- Removed the 31 mapped Swift files after the Rust cutover. A fresh recursive inventory of `OSXUtility/` reports zero `.swift` files, and a hidden scan of source/build manifest extensions found no `.swift`, `swiftc`, or `xcodebuild` references there. The ten localization tables remain for Rust's compile-time lookups.
- Added a 31-entry Swift-to-Rust cutover matrix to `findings.md`, mapping each retired source to its Rust owner or documenting why its internal search helper had no reachable product call site. Rechecked the matrix count and Rust UI call sites for the App Store update panel and monitoring flows.
- Final static checks passed: `git diff --check` on Rust source changes, trailing-whitespace scan on the new modules, and a scoped Git review confirming no staged changes. `cargo check --locked --target aarch64-apple-darwin` downloaded dependencies and reached host build-script linking, then stopped because `link.exe` resolves to GNU Coreutils; the Rust LLD fallback cannot find Windows SDK import libraries. Compilation is therefore unverified. No tests were added or run.

### Remaining Work
- No further implementation work remains. The new modules pass rustfmt checks; whole-crate formatting has pre-existing diffs, and compilation cannot proceed without a Windows SDK linker/import libraries. macOS runtime validation remains outstanding for a macOS host.

### Verification
| Check | Result |
|------|--------|
| Planning validator | Passed: 8 phases are valid |
| `git diff --check` on tracked Rust edits | Passed |
| Trailing whitespace in new Rust modules | Passed |
| Swift-to-Rust cutover matrix | Passed: 31 source entries |
| Swift source/build reference inventory under `OSXUtility/` | 0 Swift files; no manifest references found |
| `rustfmt --check` on three new modules | Passed |
| Workspace `cargo fmt --check` | Existing formatting drift in unrelated files; migration edits reviewed without formatting the whole workspace |
| `cargo check --locked --target aarch64-apple-darwin` | Blocked at Windows host build-script linking: Coreutils `link.exe` shadows MSVC linker; LLD lacks Windows SDK import libraries |
| macOS runtime validation | Not run in this Windows environment |
| Tests | Not run; none were requested |

### Errors / Constraints
| Issue | Resolution |
|-------|------------|
| Network-backed global Git status/diff scans are slow | Scoped status eventually completed; keep subsequent Git scans limited to exact paths |
| Workspace Cargo check cannot link host build scripts on Windows | Confirmed `link.exe` is GNU Coreutils and Rust LLD lacks Windows SDK `.lib` imports; recorded compile validation as blocked by host toolchain setup |
| No local macOS or complete Windows build environment is available | Visual Studio linker and Windows SDK import libraries are absent, and WSL is not installed; `cargo check` for macOS still needs a supported build host/toolchain |
