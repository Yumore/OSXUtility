# Findings & Decisions

## Requirements
- Continue the user's full Rust migration objective with unified egui + Material UI, runtime/target platform gates, and zh-CN/zh-TW/en localization.
- Inspect Kudu monitoring, pi-rust Material built-ins, Windows Defender maintenance CLI behavior, and macOS quarantine database safety.
- Do not remove legacy/upstream source until end-to-end parity and source reachability are reviewed.
- Do not add or run tests unless the user asks.

## Research Findings
- Batch 30 commit `8c470070` is on `main` and matches `origin/main`; the worktree was clean at batch start.
- Current source inventory: 728 Rust files, 552 JS/TS files (all under `upstream` path segments), 229 PowerShell-family files, 3 Python, 4 shell, 1 cmd/batch, 0 Swift and 0 C#. These are file counts, not feature completion percentage.
- A path-based review of all 789 tracked non-Rust source files classifies 682 under `upstream`/`thirdParty`, 49 under the vendored `runtimes/powershell/Modules`, 4 under archive/backup paths, and 54 first-party candidates. These path buckets are only an audit index; they are not a deletion list or migration percentage.
- Windows registry MRU and macOS quarantine SQLite blockers remain recorded in Batch 29; implementation must retain whole-list/database identity and recovery semantics.
- The workspace pins `rusqlite` 0.39.0 with bundled SQLite/hooks, but only `app-platform-windows` declares the dependency. `app-platform-posix` has no current SQLite provider; existing POSIX privacy operations are descriptor-anchored file-level operations. A real quarantine DB feature still needs a VFS or equivalent that routes the DB and WAL/SHM operations through the retained directory handle and can report partial checkpoint results.
- The Windows Defender PowerShell entrypoint has script-level `ValidateSet` constraints for several optional switches regardless of selected mode. Rust mode-specific parsing can otherwise ignore an invalid value on an unrelated mode; this is a real observable CLI validation gap. The maintenance lane is adding global validation only for the legacy 19-mode surface while preserving Rust-only modes.
- The pinned `rpi-cli` exposes bundled changelog data/formatting, which maps to the existing Material Markdown renderer without a network fetch; `/changelog [all]` is a reachable read-only slice.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Render Kudu history from the shared bounded sample window and keep the existing sustained-CPU threshold separate. | This exposes more history without altering alert behavior or allowing unbounded plot work. |
| Route changelog rendering through pinned pi-rust bundled data and the existing Markdown widget. | The upstream API is read-only and already packages the release data; network access and new renderer code are unnecessary. |
| Validate legacy `ValidateSet` inputs before dispatch for the original 19 modes only. | PowerShell validates its script parameters regardless of mode; this restores that observable CLI contract while keeping Rust-only commands unchanged. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Shared integration patch repeated the six performance strings and four changelog strings. | Removed the duplicates and checked every new key for one definition, three locales, and placeholder parity. |
| `rustfmt --check` on the legacy CLI entrypoint reports two pre-existing whole-file formatting differences. | Kept the unrelated regions untouched; the formatter's only reported differences are outside the added helper and dispatch call. |

## Batch 31 Implementation Results
- Windows Kudu performance panel now stores at most 901 one-second quick-stat samples, offers 1/5/15-minute windows, downsamples to at most 120 chart points, and plots CPU, memory, combined disk I/O, and combined network I/O. Sampling errors no longer show an indefinite empty-history spinner; the existing sample error UI remains the signal.
- Pi Material chat handles `/changelog` for the latest release and `/changelog all` for the bundled complete history, with localized usage/empty states and autocomplete. The result is rendered in a 320 px scrollable Material card.
- `app-cli` validates the five legacy value sets `ScanLevel`, `CombinedScanUpdatePolicy`, `SignatureUpdateSource`, `DefenderCommand`, and `DefinitionAction` case-insensitively on the same 19 PowerShell modes. Rust-only modes skip the helper; the runtime/error mapping is unchanged.
- Windows Kudu SQLite/MRU and macOS quarantine SQLite were reviewed but left unimplemented because current providers do not support the required grouped registry recovery and descriptor-anchored SQLite/WAL semantics.
- Verification: app-unified macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with existing dead-code and `block 0.1.6` future-incompatibility warnings. Four changed app-unified Rust files pass focused Rust 2021 rustfmt. The added CLI file parses with rustfmt; its whole-file check reports only two untouched formatting regions. All ten new localization keys are unique with three locales; `git diff --check` passes. No tests, Windows target build, GUI, or runtime validation were run.

## Resources
- Previous batch: `documents/planning/2026-11-19-rust-migration-batch-30/`.
