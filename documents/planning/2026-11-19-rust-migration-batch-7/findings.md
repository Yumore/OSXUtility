# Findings & Decisions

## Requirements
- Preserve the active project-wide goal: migrate all in-scope functionality to Rust, keep one egui + Material-style UI, system/light/dark themes, left-aligned navigation, Simplified/Traditional Chinese and English, and select platform behavior through build/runtime detection.
- Remove legacy first-party language components only after feature parity, caller reachability, and packaging evidence; preserve upstream/vendor provenance and licenses.
- Do not add/run tests unless explicitly requested; accurately distinguish source review, formatting, compilation, runtime, and platform/UI verification.
- Store all planning files only under `documents/planning/<task-id>/` per repository instructions.

## Research Findings
- Current branch is `main` at `16aa8811f34da5e542356204787bf24189e1bd21`, and `origin/main` points to the same commit. Initial working tree is clean.
- Active goal remains `active`: complete the project-wide Rust migration, preserving the shared UI and delaying legacy-source cleanup until parity/reachability review.
- The master plan still lists the broad residual Cleaner Plus session/workflow audit, full Kudu coverage, optional pi-rust durable SQLite journaling with canonical JSONL dual-write/recovery/retention, extension diagnostics, remaining CLI/RPC/connect paths, and Windows/macOS/Linux verification.
- Current source contains `posix_kudu_malware_panel` construction, polling, busy-state checks, and Security-page rendering for Linux/macOS in `runtimes/app-unified/src/main.rs`; the older findings statement that the POSIX Kudu scan panel is not integrated is stale and must be reconciled after reviewing the route's current stage coverage.
- The shared Kudu quarantine panel provides `create_posix_panel` and uses the POSIX scanner/settings/action provider. Kudu full coverage remains deliberately false because other upstream stages are still unverified or missing.
- Cleaner Plus residual-workflow audit found a reachable Windows startup behavior mismatch: Python hides the window only if both tray and start-hidden preferences are enabled, while Rust's Windows login command passes `--startup` and Rust treats that flag as a hide request whenever tray is enabled. Startup registration is reachable from the unified Startup page. Root is fixing the flag contract without changing unrelated tray behavior.
- The first-party build/release script audit found Rust orchestration already implements build/finalize actions, but `BuildRust.ps1` remains the clean-checkout bootstrap and compatibility callers/tests remain; no safe deletion was established.
- Current Kudu audit found a concrete cross-platform UI parity gap: upstream exposes a collapsible scan-coverage card with actual roots, max depth, per-root file cap, and extensions. Rust already has a `MalwareScanCoverage` model, but the shared quarantine panel does not construct or render it; the Windows/POSIX roots and limits exist in separate providers, while extensions are separately defined. The UI must derive data from the same provider configuration used by the scanner.
- The app-agent startup path uses pinned `cli::session::prepare_extensions` and `build_prepared`, then `AgentSession::new`; normal session listing uses `JsonlSessionRepo`. At pinned pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`, `rpi-harness` gates SQLite behind `durable-sqlite`; `Session::set_durable_writer` only installs a host capability, default append methods still use `SessionStorage`, and `append_*_to_durable` does not update default storage/state. No app `durable-sqlite` feature is enabled. Keep the full lifecycle contract open until canonical JSONL/SQLite writes, replay/recovery, migration, session switching, and retention have one defined authority.
- Cleaner Plus startup fix now keeps `--startup` as a launch marker but no longer treats it as a request to hide the window. Initial tray hiding follows the persisted `application_tray_enabled && application_tray_start_hidden` condition, matching Python. Existing task discovery continues to recognize older commands that include `--startup`.
- `KuduMalwareScanProvider` now exposes defaultable scan coverage metadata. Windows coverage is assembled from the scanner's exact stored roots and `WINDOWS_MALWARE_EXTENSIONS`; POSIX coverage uses the scanner's stored roots and the same extension set used by its YARA discovery. The Material Security panel renders the roots, per-root depth/file caps, and extensions in a collapsed-by-default section with three-language labels.
- Three independent audits are active: Cleaner Plus residual Python workflow parity, current Kudu stage parity, and first-party build/release script reachability. Root owns pi-rust SQLite session-journal integration review.

## 2026-11-19 Batch 7 completion review
- Windows login launch still emits `--startup` for task identity, but initial window hiding now follows only the saved `application_tray_enabled && application_tray_start_hidden` preferences, matching the audited Python behavior. Startup item discovery still recognizes the argument.
- The shared Security panel now renders provider-sourced scan roots, per-root depth/file caps, and platform file extensions in a collapsed-by-default section with Simplified Chinese, Traditional Chinese, and English labels. Windows uses the same roots and extension constant as its scanner; Linux/macOS use the same configured roots and YARA discovery extension set as POSIX scanning. Full Kudu parity remains false because other upstream stages and platform runtime checks remain open.
- Cleaner Plus's residual audit identified and fixed the startup preference mismatch; the PowerShell/build-release audit found no new safe-to-remove or active-feature gap, and confirmed `BuildRust.ps1` remains a clean-checkout Windows bootstrap. No upstream/vendor or legacy language source was deleted.
- Formatting passed on the five changed feature/provider Rust files and `git diff --check` passed. `rustfmt --check` on the large `main.rs` reports pre-existing module-order/format drift outside this change; it was left untouched. No Cargo build, tests, runtime scan, GUI, or Windows/Linux target validation ran.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Inspect the pinned pi-rust API and current app session construction before coding | SQLite journaling is explicitly optional, while JSONL is the canonical current store and partial dual-write risks divergence. |
| Reconcile historical gap notes against current callers and UI routes | The prior batch already found stale claims about Kudu exclusions, table sizing, and extension API visibility. |
| Fix the Cleaner Plus `--startup` mismatch at the argument contract | The Windows login registration is user-reachable; preserve separate tray and start-hidden preferences. |
| Reuse the existing `MalwareScanCoverage` model for the Kudu coverage card | Display should reflect live provider roots and limits rather than duplicate static UI constants. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `resolve-plan-dir.sh` returned an empty path because it only searches `.planning/` by default | Used `documents/planning/.active_plan` to restore the selected master plan; created this batch through the initializer and moved its files into the mandated planning root. |
| One exploratory search targeted a nonexistent `runtimes/app-unified/src/features/chat` directory | Located the Material chat module with `rg --files` and continued using `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`. |

## Resources
- `documents/planning/2026-11-13-rust-migration/task_plan.md`
- `documents/planning/2026-11-13-rust-migration/findings.md`
- `documents/planning/2026-11-19-rust-migration-batch6/`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/security/kudu_malware_quarantine_panel.rs`
- `runtimes/app-unified/src/features/security/posix_kudu_malware_scanner.rs`
