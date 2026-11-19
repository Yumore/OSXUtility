# Findings & Decisions

## Requirements
- Continue the user's whole-project Rust migration; Batch 27 is complete but Windows target/UI validation remains unavailable.
- Keep existing app-unified egui + Material UI, platform compile/runtime gates, and Simplified Chinese/Traditional Chinese/English UI labels.
- Do not remove Python/upstream components until behavior parity and Rust reachability are established.
- Do not add or run tests unless the user asks; use host compilation and static checks with clear validation boundaries.

## Research Findings
- Batch 27 is pushed at `d3fea42e`; local `main` and `origin/main` match and the worktree is clean.
- The user previously explicitly asked for four concurrent migration subtasks. This batch will use three non-overlapping workers plus root integration.
- The unified Monitoring UI already displays per-core CPU utilization, processor/system details, an aggregate CPU history chart, process snapshots, and process-tree management; those aren't missing Kudu capabilities.
- Batch 27 moved CPU/GPU temperatures and disk health into the same Material Monitoring route. The legacy Kudu page also has one-second quick-stat sampling, 901-point history, app-grouped process statistics, and a sustained-high-CPU alert; the unified route already covers history/process display, while this batch fills the remaining alert gap.
- The sustained-high-CPU alert is a concrete remaining gap: the legacy page raises a dismissible warning when its latest five quick-stat samples all exceed 90%, then resets dismissal when that condition clears. Unified Monitoring has a CPU history chart but no equivalent threshold alert.
- The shared `app-core::kudu_performance_monitor::has_sustained_high_cpu` implements the exact five-sample `>90%` condition. Root is reusing it with one-second asynchronous Windows quick-stat reads and a bounded five-sample buffer; errors back off to two seconds, matching the legacy poll loop.
- Android CLI worker found a parity gap in `runtimes/app-cli/src/features/android/android_cleaner_cli.rs`: Python returns top-level help for no arguments or first-argument `-h/--help` before constructing ADB, while Rust previously installed a console cancellation handler first. The worker moved Rust help handling before that setup without invoking device APIs.
- Pi worker found pi-rust's pinned `ExportCommand` supports markdown (default aliases `md`/`markdown`), `html`, and `jsonl`. Material now dispatches `/export [format]` through the existing `ChatClient::export`/save dialog path and shows a localized format notice; the Material chooser intentionally preserves its existing explicit save-location UX.
- Machunt worker found bundled v2.0.0 MIT section 10 inventories Safari entries and Chromium extension manifests. Rust adds a bounded, read-only scanner and report notes; manifest reads are capped at 128 KiB and use no-follow/nonblocking opens with identity checks. The bundled source provides no exact upstream commit id, so the version/license are recorded without inventing one.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| First macOS host check found an unresolved import for `std::io::ReadDir` in the Machunt worker's new module. | Corrected the import to `std::fs::ReadDir`; the repeated host check passed. |
| `rustfmt --check` on the full `security_ui.rs` file reports pre-existing import-order and unrelated Defender formatting differences. | Changed helper and rendering hunks were reviewed; unrelated formatting was not rewritten. |

## Resources
- Batch 27 source and delivery record: `documents/planning/2026-11-19-rust-migration-batch-27/`.
