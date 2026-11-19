# Findings & Decisions

## Requirements
- Continue the active whole-project Rust migration with egui + Material UI, system/light/dark themes, left-aligned navigation, and Simplified Chinese/Traditional Chinese/English localization.
- Preserve cross-platform runtime/package detection and do not remove legacy/upstream sources until feature parity and reachability are proven.
- Batch 15's requested localization fix is already present in pushed history: the download organizer reuses `download_organizer_no_download_roots`; its post-fix host cargo check passed.
- Do not add or run tests unless the user asks; distinguish static checks, host compilation, target builds, runtime, and UI evidence.

## Research Findings
- Current `main` and `origin/main` both resolve to `01361c1a`; the worktree was clean at discovery.
- Batch 22 is delivered and closed. Its open actionable leads are additional Pi built-ins, remaining Android CLI parity, and further Cleaner Plus source behaviors; its broader Settings navigation-style gap would require a navigation redesign.
- Refreshed tracked-source counts are Rust 726, JS/TS 553, PowerShell-family 229 (`.ps1/.psm1/.psd1/.ps1xml`), Python 3, shell 4, cmd/batch 1, Swift 0, and C# 0. Counts include upstream/packaged code and are not migration percentages.
- Current Pi Material Agent already dispatches a subset of pinned built-ins and reserves unmapped built-ins. Existing chat UI has a thinking-level selector and provider/model settings routes; compare pinned semantics before routing commands.
- Cleaner Plus upstream entry point remains `scripts/cCleanerPlus/upstream/main.py`; Batch 15 covered softlink/cache/download/space Toolbox lanes, while Batch 22 covered Settings audit. Do not duplicate those routes.
- The pinned pi-rust `interactive_tui/commands.rs::ThinkingCommand` opens a current-model-filtered selector without arguments and accepts seven case-insensitive levels (`off`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`) for an immediate live setting with an argument. Material already has a filtered thinking selector and `ChatClient::set_thinking_level`; Batch 23 is routing only this existing functionality.
- Python Android `cmd_finish` (`scripts/android/run.py:787-798`) emits `DEV_REMINDER` only when developer options remain enabled. Rust `android finalize finish` already reports `Some(true)`/`Some(false)`/unknown; only the `Some(true)` informational text lacked equivalent safety guidance. The Rust CLI `dev-off` has an explicit interactive confirmation contract, so the migrated command hint must use Rust syntax and keep that confirmation.
- Python Cleaner Plus `CleanPage` (`scripts/cCleanerPlus/upstream/main.py:10532-10537,10635-10670`) supports default/name/path/size sort. Rust `ccleaner_rule_manager_panel.rs` stores manual interleaved rule order but has no display-sort control. `CcleanerRule` has no stable size field/cache linked to its row; size estimates live in a separate asynchronous panel, so size sorting cannot be copied faithfully in this slice. The bounded candidate is a view-only default/name/path selector that preserves stored order and permits drag reorder only in default mode.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Keep source ownership disjoint and root-owned shared files. | Root will integrate translations/docs, review all diffs, and own delivery. |
| Retain legacy code after bounded ports. | A page or command slice does not prove a legacy file unreachable. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Planning initializer points to `.planning/`, while project policy requires `documents/planning/`. | Moved only the newly created plan directory and active pointer into `documents/planning/`; no prior contents were removed. |
| Including Windows-only `app-cli` in a macOS host Cargo check caused compilation errors in `app-platform-windows`, including Windows APIs unavailable on macOS and its conditional recovery helper. | Re-ran the unified UI app as a scoped macOS host check; it passed. No Windows target compile was available, and unrelated provider files were left untouched. |

## Resources
- Batch 15 plan: `documents/planning/2026-11-19-rust-migration-batch-15/`
- Batch 22 findings: `documents/planning/2026-11-19-rust-migration-batch-22/findings.md`
- Rust migration demand: `documents/demands/2026-11-08-rust-cross-platform-integration.md`
