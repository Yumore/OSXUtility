# Findings & Decisions

## Requirements
- Continue the full Rust migration; this batch is a progress slice and does not redefine completion.
- Preserve the egui + Material UI, system/light/dark themes, left-aligned navigation, and Simplified Chinese/Traditional Chinese/English support.
- Use four bounded lanes: Cleaner Plus worker diagnostics, Windows Kudu YARA include semantics, first-party PowerShell reachability, and coordinator pi-rust API/ledger review.
- Do not modify upstream source snapshots or delete compatibility/vendor source without provenance, parity, caller, and packaging evidence.
- Do not add or run tests unless the user asks; use source review and formatting/diff checks here, with build and runtime validation left unclaimed.

## Research Findings
- Current branch is `main` at `6f9bd0b6`, clean and aligned with `origin/main` after batch5.
- The master migration ledger marks Cleaner Plus Clean-page column resizing as an open gap, but current Rust source already uses `egui_extras::TableBuilder` with `.resizable(true)` and a 420 px scroll cap. The stale ledger note is contradicted by current code; verify remaining interaction semantics and reconcile the record rather than rewriting the UI.
- The upstream Python UI contract checks five interactive columns; current Rust exposes six resizable columns (enabled, name, path, type, note, actions). `egui_extras` 0.33.3 is already pinned in Cargo.toml/Cargo.lock. Static source evidence confirms resizable behavior, while actual GUI drag behavior is not being run in this task.
- The Python main module and two Python test files are upstream Cleaner Plus sources, not first-party Rust deletion candidates by file count alone.
- Cleaner Plus `CcleanerRuleExecutionPanel::poll` already surfaces a generic inline error and records an unknown execution history result when its worker disconnects, but it did not add a bounded Activity session diagnostic. It now samples a path-free scan or cleanup diagnostic up to three times per session for a current-generation disconnect; cleanup wording states that state may be unknown. The panel is Windows-only, so this change has no macOS/Linux runtime coverage here.
- The Windows Kudu YARA loader concatenates flat `.yar` sources and the upstream loader compiles the combined text without include roots. YARA-X include lookup can otherwise resolve against the worker's current directory. The Kudu compiler path now disables includes; the separate fixed-root rule-tree compiler retains its validated relative-include support.
- The first-party PowerShell reachability audit found no additional active gap in scope: Kudu GPU restart and Win11 compatibility route through Rust CLI/native providers; Windows Update driver management uses the Rust provider and WUA COM; the old `SoftwareUpdateStore.psm1` has no product caller, and the vendored Kudu cloud-agent PowerShell path has no active Rust UI caller. No PowerShell or vendor source was removed.
- Pinned `rpi-cli::session::prepare_extensions` is public (the previous ledger called it private), but its native-resource and regular loader branches construct `NullDiagnostics`. The public `PreparedExtensions` exposes the loaded session but no diagnostics-injection parameter; duplicating extension loading would bypass the CLI-owned action bridge/resource preparation or load plugins twice. Treat this as an open integration gap pending an upstream-supported injection seam or an intentional pinned-source patch.
- Current source contradicts two old ledger notes: `CcleanerRuleManagerPanel` uses `TableBuilder::resizable(true)` with a 420 px maximum scroll height and the workspace already pins `egui_extras`; POSIX Kudu reads `settings.exclusions` and passes them into discovery and signature-scan stages. Those facts do not prove GUI gestures or POSIX runtime behavior.
- Batch5's Win11 compatibility and full-disk scanner changes remain pushed at `6f9bd0b6`; no uncommitted user changes are present.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Resolve feature contracts from actual current source and callers before editing | The long-lived migration plan contains historical gap notes that can become stale. |
| Keep each lane scoped to distinct files/features | Shared worktree edits must not overlap or replace another lane's changes. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Task-plan Python edit failed before writing due an apostrophe syntax error | Reapplied the edits using `apply_patch`; no source files were changed. |
| Exploratory `rg` expression used an invalid repetition quantifier | Re-ran the lookup with simpler literal terms. |
| Exploratory zsh glob assumed a registry source checkout that was not present | Located the pinned pi-rust git checkout directly under Cargo's git checkouts. |
| Activity task handle lookup used the wrong source path | Located the handle under `features/automation/` and referenced the neighboring estimate-panel diagnostics. |

## Resources
- `documents/planning/2026-11-13-rust-migration/task_plan.md`
- `documents/planning/2026-11-13-rust-migration/findings.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `scripts/cCleanerPlus/upstream/main.py`
- `runtimes/app-unified/src/features/cleanup/ccleaner_rule_manager_panel.rs`
