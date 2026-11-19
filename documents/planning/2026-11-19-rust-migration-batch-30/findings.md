# Findings & Decisions

## Requirements
- Continue the user's full Rust migration objective with unified egui + Material UI, Windows/macOS/Linux runtime or build target gates, and zh-CN/zh-TW/en UI localization.
- Inspect reachable gaps across Pi Material commands, Windows Kudu process inspection, Cleaner Plus legacy workflows, and Android CLI status/diagnostics.
- Preserve source materials until a feature-by-feature parity and reachability review supports removal.
- Do not add or run tests unless the user requests them.

## Research Findings
- Batch 29 is pushed at `8675b964`; its host worktree and `origin/main` were clean and synchronized before this batch.
- Current inventory counts are recorded in the demand/logger; file counts are not a migration percentage.
- Windows MRU and macOS quarantine SQLite remain blocked on safety/API contracts documented in Batch 29; do not re-open either as a file-level delete shortcut.
- Android `status-json` already returns screen size, the geometry-only fold hint, and the nullable `inputBlocked` field through schema v6. The CLI `android check` summary now also has the screen size/fold heuristic but its human-readable output had not displayed it; a bounded output line can expose the existing observation without another device probe or schema change.
- Cleaner Plus route audit found the existing Rust left-navigation mapping for Clean, Rule Store, Schedule, Settings, Uninstall, Big File, and Toolbox workflows. Size sorting already consumes the shared estimates; no source edit is justified for these routes in this batch.
- Windows Kudu process rows now carry an optional verified parent PID based on the same post-snapshot's parent record plus known, strictly ordered start ticks. Material UI displays only this read-only link and explains when it is omitted; process selection and termination behavior stay untouched.
- The Android CLI `android check` output now prints the diagnostics summary's existing screen size and fold-ratio hint. It names the hint as an estimate and does not add another ADB query.
- pi-rust's read-only `/version` maps to `app_agent::cli::VERSION`; `/v` is a hidden manual alias and autocomplete exposes `/version` only.

## Technical Decisions
| Decision | Rationale |
| Do not implement a duplicate Cleaner Plus route where the existing Rust UI and provider already reach the legacy page behavior. | Full migration work should close real gaps and avoid redundant entry points. |
| Display a process parent link only for a distinct parent in the current snapshot with known start ticks and strict parent-before-child ordering. | Avoid presenting missing, recycled, or unverifiable PID relations as a process tree. |
|----------|-----------|

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Previous batch: `documents/planning/2026-11-19-rust-migration-batch-29/`.
