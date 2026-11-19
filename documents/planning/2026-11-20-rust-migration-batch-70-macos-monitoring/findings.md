# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration; this batch is an increment, not the completion criterion.
- Preserve the shared Rust monitoring sampler and settings, macOS-specific tray/helper behavior, egui Material UI, and current Windows/Linux paths.
- Do not treat a host compile as evidence of macOS status-item, accessibility, or runtime behavior. Do not run tests unless explicitly requested.

## Research Findings
- Current main is clean and synchronized at `268b616a` before this batch begins.
- `documents/demands/2026-10-21-menu-bar-monitoring.md` recorded that the Rust unified app and independent helper took over sampling, settings, status text, and open/quit actions; this batch audited the old detailed popup behavior against current Rust.
- Current Rust has `menu_bar_agent.rs`, `menu_bar_tray.rs`, `menu_bar_settings.rs`, shared `monitoring.rs` and `memory_details.rs`, and the Material `monitoring_ui.rs`; do not duplicate existing sampling or preference controls.
- The Rust app uses a background login item and menu-bar title. Before this batch the tray menu only had Open and Quit actions. The menu helper's metrics sampler intentionally omits process data, so it needed a separate bounded five-second process refresh to show a top-five list.
- Historical `MenuBarMetricsWindow` behavior includes a live memory-pressure badge; used/free/compressor/total/swap rows; enabled menu metrics; top five memory processes refreshed every five seconds; a logged macOS memory-purge operation; and Open/Preferences/Quit actions. It opens and closes a detailed monitoring sampling session while visible.
- Historical `BeagleXMemoryInsightsView` behavior is separate: a 24-hour memory-pressure chart plus up to five manual SIGTERM suggestions filtered to current-user processes with memory >=400 MiB, CPU <2%, and elapsed time >=1 hour. It requires explicit per-process confirmation and records an operation/automation event.
- Rust already has the 24-hour memory history in the Automation page, refreshed from the shared monitor and persisted; System Monitoring has the same five-candidate filter, current-user restriction, and process confirmation workflow. The existing Automation page also invokes the shared macOS administrator-authorized purge and records action history.
- The remaining menu-bar-specific gap was direct quick access: the tray title showed configured metrics, but the menu omitted detailed memory readings/top-five processes and the existing purge action. Batch 70 implements those menu items with localized labels and asynchronous purge handling.
- The historical direct Preferences item remains unimplemented in the tray menu. Main-app menu-bar settings remain reachable from the Monitoring page; opening Preferences from the background helper does not yet navigate directly to that page.
- The historical Monitoring Preferences file also contains theme/language, MacPorts credential/source, app update region, main-app login item, and menu-bar settings. Many of these live elsewhere in the current Rust app; audit reachability before claiming or implementing them as missing.
- Swift sources are absent from the working tree but recoverable from Git history. The initial probes targeted deleting commits and failed; the next inspection must use their parent revisions.
- The existing source inventory in the prior report counts files, not a migration percentage. Continue reporting functional gaps rather than extrapolating a percentage.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use the pre-removal Swift revisions as behavior evidence, then compare every candidate against current Rust before coding. | Prevent reimplementing behavior already migrated or relying on stale demand notes. |
| Reuse the shared Rust snapshot and `monitoring::purge_memory()` from the macOS helper menu. | Preserve one sampler, existing admin authorization behavior, and avoid duplicating the memory automation pipeline. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `git show <deleting-commit>:<deleted-path>` returned path-not-found for historical Swift files. | Use `<deleting-commit>^:<path>` after confirming the path in the deletion commit. |

## Resources
- `documents/demands/2026-10-21-menu-bar-monitoring.md`
- `runtimes/app-unified/src/features/monitoring/menu_bar_agent.rs`
- `runtimes/app-unified/src/features/monitoring/menu_bar_tray.rs`
- `runtimes/app-unified/src/features/monitoring/menu_bar_settings.rs`
- `runtimes/app-unified/src/features/monitoring/monitoring.rs`
- `runtimes/app-unified/src/features/monitoring/memory_details.rs`
- `runtimes/app-unified/src/features/monitoring/monitoring_ui.rs`
- `runtimes/app-unified/src/features/automation/memory_automation.rs`
- `runtimes/app-unified/src/features/automation/memory_automation_ui.rs`
