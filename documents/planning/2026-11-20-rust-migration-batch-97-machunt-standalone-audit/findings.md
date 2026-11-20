# Findings & Decisions

## Requirements
- Read-only audit `OSXUtility/Resources/machunt.sh` standalone `--deep` and text/JSON/HTML workflow against Rust.
- Trace script callers and packaging; preserve and verify the MIT notice.
- Exclude already migrated Rust app audit/export and Machunt DNS/network/IOC slices.
- No code edits, builds, tests, commits, or pushes.
- Deliver only verified gaps and one smallest actionable Rust migration slice.

## Research Findings
- The source script is `OSXUtility/Resources/machunt.sh`; its adjacent notice is `OSXUtility/Resources/Machunt-LICENSE.txt`.
- Rust feature code is under `runtimes/app-unified/src/features/security/machunt_audit/`, with standalone shell source still tracked.
- Existing demand/log entries show many shell sections were intentionally skipped in app-integration because their outputs were text-only and not displayed by the app; Rust app migration does not establish standalone workflow parity.
- Prior entries already migrated app report export (Batch 69), and network neighborhood, DNS/network/IOC slices are explicitly out of scope.
- Current worktree includes concurrent Pi code/docs changes and Batch 94–96 planning. Do not touch them.
- The standalone script is 1,050 lines and parses `--json`, `--html`, and `--deep`; usage says `--deep` enables slower unified-log triage. It describes a timestamped report and no system modifications.
- An initial exact caller search found no source-level caller of `OSXUtility/Resources/machunt.sh` beyond its own usage comments; the macOS packager explicitly stages `Machunt-LICENSE.txt`. Need inspect resource staging to verify whether the shell file ships in the app bundle.
- The Rust scanner has `unified_log.rs` and `export.rs`; parent explicitly excludes the export work already done, so only format/content parity around current standalone audit may be considered if a distinct missing behavior is confirmed.
- Rust `scan_with_options(include_deep_unified_log)` and the Material checkbox expose the standalone `--deep` concept natively. Its deep scanner uses the same 12-hour unified log predicate and 30-second timeout, but Rust reports structured finding details with 1 MiB output and 40-line/512-character caps plus explicit incomplete notes.
- Rust `export::{text,json,html}` and Material save dialogs already provide all three report formats. An extra export button/format would duplicate Batch 69 and is excluded.
- The shell script additionally exposes standalone command-line invocation, `--redact`, current-working-directory timestamped text report and default Desktop copy (`--no-desktop` disables the copy). These features require caller and package tracing before treating as migration gaps.
- Current `machunt_audit::scan_macos` calls native Rust modules for sections 1–23 and conditionally `unified_log::scan()` for section 24. The Rust deep-log query uses the same `log show --style syslog --last 12h` predicate as Bash; it has bounded output/line lengths and explicit incomplete status. This is not a missing Material deep-scan behavior.
- The shell text artifact is always written as `machunt_report_<timestamp>.txt` in the invocation working directory; unless `--no-desktop` is passed it is also copied to `$HOME/Desktop`. `--html` and `--json` create additional timestamped files in that same directory and also copy them to Desktop by default.
- Rust Material already has the text/JSON/HTML renderers and per-format save dialogs, but only after running the in-app scan. It writes the chosen path. There is no Machunt invocation mode in `app-unified::main`; `main()` recognizes other internal modes, then starts the GUI. `app-cli` has no Machunt module and is a Windows-targeted CLI crate.
- Current code/package search found no runtime or release-script invocation of `OSXUtility/Resources/machunt.sh`. Current `app-macos-packager::assemble_bundle` copies the app executable, icons, license tree, YARA database, and explicitly `Machunt-LICENSE.txt`; it does not copy `machunt.sh`. This differs from older integration notes documenting an earlier shell-resource packaging arrangement; current source wins for present packaging.
- The script itself documents direct invocation (`./machunt.sh`), `--deep`, `--html`, and `--json`; it identifies Machunt v2.0.0 and the `mobinert/machunt` GitHub URL. `Machunt-LICENSE.txt` contains MIT terms and the 2026 Mobin Erteghaie copyright. The current bundle still stages that license at `Contents/Resources/Licenses/Machunt-LICENSE.txt` even though it no longer stages the script.
- Current Rust JSON and standalone Bash JSON are not schema-compatible: Rust adds `schema_version`, `platform`, `read_only`, mapped/other/truncated/deep status, notes, and `{category,title,detail,path}` findings; Bash emits `host`, `scanned_at`, `privileged`, `report_file`, severity counts, and `{module,message}` findings. No checked-in consumer of the Bash JSON was found. A future standalone CLI should either explicitly define/use the Rust schema or add a deliberate compatibility mapping; it must not claim schema parity by simply forwarding `export::json`.
- `app-unified::main` already dispatches special headless modes before GUI startup, then otherwise launches `run_application`; this is a concrete, bounded insertion point for a Rust standalone Machunt report mode that can call the existing scanner/export modules without another scan/export implementation.
- Verified remaining workflow gap: users have no no-GUI Rust command-line entry for Machunt reports. The smallest coherent next slice is an early headless mode in the existing `osxutility-unified` executable that reuses `machunt_audit::scan_with_options` and the existing `export::{text,json,html}` functions, supports default text plus `--deep`, `--json`, and `--html`, and writes timestamped outputs to the working directory with an explicit opt-out/choice for Desktop copies. Do not add another scanner or renderer. Preserve the existing MIT notice through packaging and retain the shell source until standalone behavior parity is reviewed.

## Audit Decision

| Candidate | Status | Evidence |
|----------|--------|----------|
| `--deep` scan itself | Already migrated to Rust Material | Material deep toggle → `scan_with_options` → `unified_log::scan`; same 12-hour predicate and bounded result path. |
| Text/JSON/HTML rendering | Already migrated to Rust Material | `MachuntExportFormat` calls existing `export::{text,json,html}` and save dialogs write the selected file. |
| Standalone CLI workflow | Verified remaining gap | Script is directly user-invocable and writes timestamped current-directory files plus optional Desktop copies; no Rust Machunt CLI mode or script caller exists, and the app packager does not include the script. Rust's JSON schema differs, so migration needs a deliberate CLI JSON contract. |

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Audit standalone mode on its own | It has CLI/report behavior and may still be shipped or called even when the app uses native Rust paths. |
| Do not report a gap until both shell behavior and Rust call/package evidence are checked | A shell section being present or app-integration skipping it alone does not show active reachability or missing behavior. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`
- `OSXUtility/Resources/Machunt-LICENSE.txt`
- `runtimes/app-unified/src/features/security/machunt_audit/`
- `documents/loggers/2026-11-08-rust-cross-platform-integration.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
