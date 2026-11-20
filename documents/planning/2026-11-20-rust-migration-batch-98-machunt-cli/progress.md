# Progress Log

## Session: 2026-11-20

### Current Status
- **Phase:** 3 - Implementation (parent review follow-up)
- **Started:** 2026-11-20

### Actions Taken
- Created the Batch 98 plan under `documents/planning/` before implementation.
- Verified standalone flags/default file names, existing Material exporters, native scanner option, main dispatch, current JSON schema version, and bundled MIT notice.
- Added explicit `--machunt-report` dispatch while retaining the ordinary GUI fallback, timestamped collision-safe output, and optional Desktop mirroring.
- Parent clarified that CLI `--json` must retain Bash v2's field shape. Added a CLI-only adapter; the Material exporter remains unchanged.
- Documented severity/module/message mappings and Rust score semantics. Incomplete/truncated reports omit JSON explicitly while preserving available text/HTML output.
- Ran targeted rustfmt on the new CLI and Machunt module, and `git diff --check` passed. Kept `main.rs` to its small dispatch hunk because whole-file rustfmt would rewrite pre-existing formatting throughout that large file; the dispatch line matches rustfmt's suggested form.
- Ran `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` on the macOS host; it passed with pre-existing dead-code and future-incompatibility warnings, no errors.
- Independently reviewed opt-in launch routing, fd-anchored exclusive file creation, legacy JSON field/mapping behavior, incomplete-scan refusal, and unchanged Material exporter. No tests, commit, or push performed.
- Parent repeated the locked/offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified`; it passed with existing dead-code and `block v0.1.6` future-incompatibility warnings.
- Review found incomplete upstream option parity: `--version`/`--help` omit `machunt v2.0.0`, `--redact` is absent, and `--app-integration` plus 18 `--native-*` options are rejected. The Rust baseline collector currently calls AppleScript and creates an initial baseline, which must be considered when mapping app-integration semantics.
- The whole-file rustfmt run on `main.rs` had recursively changed 20 unrelated app-unified files. The worker restored those formatting-only changes; current Batch 98 code remains limited to `main.rs`, `machunt_audit.rs`, and the new CLI module.
- Batch 98 is not complete or ready to deliver until the option parity gaps are resolved. A plan patch with stale context failed without changing files; the selected Batch 98 plan was reread and corrected.

### Test Results
| Test | Expected | Actual | Status |
|------|----------|--------|--------|
| Targeted rustfmt | CLI and Machunt module formatted; avoid unrelated main.rs rewrite | Applied; main dispatch matches rustfmt output | passed |
| `git diff --check` | No whitespace errors | No output | passed |
| Locked offline app-unified Cargo check | Compile changed binary on macOS target | Passed with warnings only | passed |

### Errors
| Error | Resolution |
|-------|------------|
| Batch 98 initially omitted upstream CLI options and version identity. | Recorded the exact gaps and kept implementation/verification phases open pending the required scope confirmation. |
| Whole-file rustfmt on `main.rs` recursively rewrote unrelated app-unified modules. | Restored all unrelated formatting changes and retained only the Machunt dispatch hunk. |
| A progress-plan patch used stale context from another plan. | Re-read the selected batch plan and made a narrower update; no product files were affected. |

## Follow-up: Upstream v2.0.0 CLI parity

### Actions Taken
- Added the exact `machunt v2.0.0` version output and listed/parsed `--redact`, `--app-integration`, and all 18 upstream `--native-*` switches.
- Implemented CLI redaction over finding titles/details/paths, notes, and baseline text before export; host/user metadata and report paths are also sanitized in text, JSON, and HTML output.
- Implemented app-integration behavior: no Desktop copy, baseline collector omitted (and therefore no Apple Events query or baseline write), plus standalone-only network, browser-extension, recent-file, and quarantine-download collectors omitted.
- Mapped each native switch to its Rust collector and made those skips effective only with `--app-integration`, matching the Bash conditions. Restored original collector ordering so the finding-cap behavior remains stable.
- Kept the Bash v2 JSON field contract unchanged. Help states that JSON cannot encode skipped-check notes and directs users to the always-written text report; text and HTML include integration-mode skip notes.
- Parent instructed not to run tests or builds during this follow-up. Ran focused `rustfmt --edition 2024 --config skip_children=true` and `rustfmt --check` on the Machunt scanner/CLI modules; both passed. `git diff --check` also passed. Earlier Cargo checks predate these edits and do not validate the current diff.
- No commit or push had been performed at this checkpoint. Unrelated pre-existing workspace changes were left untouched.

### Current Limitations
- JSON-only consumers cannot see skipped-check notes because the Bash v2 schema has no compatible field; adding one would break the preserved schema.
- At this checkpoint, no final-diff compile or runtime validation had been run. Linux compilation and runtime remained unverified.

## Parent review corrections
- Decoupled `network_settings` from `--native-hosts-mappings`: app-integration mode now always omits the standalone DNS/proxy collector, while the native switch only omits `hosts_mappings`.
- Sanitized error details when `--redact` is set, including argument parse errors, returned scan/write errors, Desktop-copy availability/copy failures, and paths embedded in OS errors. If identity lookup fails before a safe token set is available, diagnostics use a generic hidden-details message.
- Updated the help text and findings to document the corrected collector boundary and stderr privacy behavior.
- Re-ran targeted rustfmt/check and diff checks only; no builds, tests, commit, or push.

## Parent final review and validation

- Independently reviewed the `--machunt-report` dispatch, macOS-only execution path, exclusive fd-relative output creation, text/HTML/legacy JSON shape, incomplete-report refusal, all 18 native skip mappings, app-integration baseline and standalone collector exclusions, redaction paths, and unchanged Material exporters.
- Confirmed `network_settings` is always skipped under app integration and is independent of `--native-hosts-mappings`; confirmed redacted diagnostics are sanitized or hidden when identity tokens cannot be acquired.
- Focused rustfmt and `git diff --check` passed. Locked offline `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed after the final review fixes with existing Android/Homebrew dead-code and `block 0.1.6` future-compatibility warnings. No tests, CLI scan, GUI interaction, or Linux compile/runtime checks were run.
- Batch 98 is ready for a single local commit and the user's previously requested push. Windows/Linux updater feed configuration remains tracked separately in Batch 101.
