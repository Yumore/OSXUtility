# Findings & Decisions

## Requirements
- Move Kudu's Windows hardware-monitoring capability into the unified egui + Material UI.
- Keep WMI reads off the UI thread and compile the panel only for Windows.
- Keep localized Simplified Chinese, Traditional Chinese, and English labels.
- Preserve the existing provider contract: temperature reads are read-only, depend on a pre-installed hardware-monitor WMI provider, and do not install or start drivers. Disk health is read-only Windows Storage WMI data.
- Do not run tests unless requested; distinguish macOS host compilation from Windows target compilation and runtime/UI behavior.

## Research Findings
- Batch 26 is pushed at `63d893b8`; local and remote `main` match and the worktree is clean.
- The user confirmed the earlier Batch 15 localization correction. Current source uses the existing `download_organizer_no_download_roots` key with Simplified Chinese, Traditional Chinese, and English entries; Batch 15 records the fix as pushed in `713a81cf`.
- `app-core::KuduPerformanceMonitorProvider` exposes `temperatures()` and `disk_health()`; `app-platform-windows::WindowsKuduPerformanceMonitor` implements them.
- Legacy `app-ui` polls temperature every five seconds, backs off to 15 seconds on error, and loads disk health when monitoring starts. Its labels explain that sensor readings require an already installed LibreHardwareMonitor/OpenHardwareMonitor provider; this app does not install/start a driver.
- The unified app already has a Material Monitoring page with asynchronous snapshots, but it does not use `KuduPerformanceMonitorProvider`.
- `WindowsKuduPerformanceMonitor` implements `Default` and is re-exported by `app-platform-windows`; `app-unified` already depends on it under `cfg(windows)`. The unified page uses `monitoring_ui::show_monitoring`, and the metrics content is inside a vertical `ScrollArea`.
- A dedicated Windows panel can use `std::sync::mpsc` worker threads, retain one provider instance, draw inside the existing Material monitoring scroll region, and schedule repaints for pending work and temperature deadlines.
- Windows target standard library was unavailable in Batch 26; recheck before final validation.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Keep this provider panel under `cfg(windows)` and sample only while the unified Monitoring page is shown. | Avoid WMI work on other platforms or when the user is elsewhere in the app. |
| Surface provider failures as localized context plus the provider's error text. | Preserve actionable diagnostics without logging system paths or changing provider behavior. |
| Schedule repaint while work is pending and at the next temperature deadline. | Keep async sampling alive even when general auto-refresh is disabled. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The `rustup` command is unavailable, and neither x86_64 Windows GNU nor aarch64 Windows MSVC target libraries are installed. | Windows target compilation is unavailable here; macOS host compilation does not compile the new `cfg(windows)` module. |
| Recursive rustfmt reported unrelated pre-existing formatting differences in the large app entry point and child modules. | The new panel, monitoring UI, and language table passed focused rustfmt checks; changed `main.rs` hunks were manually reviewed. |
| The first Git fetch used an SSH proxy that closed its local connection. | Retried without the configured SSH proxy for that invocation; the fetch succeeded and remote main matched the expected base. |
| Initial source lookup used stale `apps/app-unified` paths. | Re-ran discovery under `runtimes/app-unified`. |

## Resources
- Batch 26 source and delivery record: `documents/planning/2026-11-19-rust-migration-batch-26/`.
