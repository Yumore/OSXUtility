# Findings & Decisions

## Requirements
- Continue the active project-wide Rust migration with the existing egui + Material UI, platform capability detection, and Simplified Chinese, Traditional Chinese, and English support.
- Preserve legacy files until feature parity and user reachability are independently reviewed.
- Run no tests unless explicitly requested. Root owns language-table changes, shared records, final review, validation, commits, and push.

## Confirmed Gaps
- Pi `rpi.pet` v1 status and its upstream `layout=work` transcript/pet split are now mapped into Material. Remaining pi-rust TUI components stay in the ongoing integration demand.
- Cleaner Plus Python has four page-specific log buffers (`clean_log`, `big_log`, `uninst_log`, `more_log`) included by its export path. This batch routes the selected Rust page operations and errors through bounded Activity logs and the existing diagnostics export; broader page-by-page Cleaner parity remains under review.
- Kudu 3.8.0 upstream (`f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT) includes Linux recent-file lists and macOS quarantine/recent records. This batch adds a POSIX provider/UI for standard shell/REPL history, Linux GTK/KDE recent lists, and macOS Recent Items lists. macOS quarantine-event database cleanup and user-defined `HISTFILE` support remain open parity gaps.
- There are 220 tracked PowerShell files. Defender maintenance wrapper modes already dispatch to Rust and the wrapper remains a packaging dependency; do not choose that wrapper as a migration candidate. This batch traced Win11 Debloat operations to reachable Rust routes and found no concrete missing feature; its standalone launcher elevation remains a host-flow difference.

## Scope Boundaries
- Pi lane owns only Agent chat rendering; root integrates shared translations after the lane returns.
- Cleaner Plus lane owns Rust feature/activity/export code; Python sources remain unchanged.
- POSIX lane owns the Kudu provider and its reachable UI integration; do not modify unrelated Windows providers.
- Win11 Debloat lane must report exact source-to-Rust reachability and implement a narrow gap only if current user-facing behavior is genuinely missing; do not delete legacy code.

## Batch 12 Results
- Pi layout uses a transcript/pet split at widths of at least 760 egui points and keeps the stacked card on narrower windows. The chat content renderer is shared by both layouts.
- Cleaner page logs are capped at 40 entries per operation and 768 bytes per entry; the existing Activity center and diagnostic export provide storage, caps, and home-path redaction. No second log store or Python edit was added.
- POSIX trace candidates are unselected by default. Cleanup requires explicit confirmation and revalidates a single-link regular file through retained directory descriptors before truncating/deleting it. Paths are absent from candidate labels and receipts; unsupported Unix platforms show a localized unsupported state.
- Win11 Debloat registry/profile, app removal, start menu, Store suggestions, telemetry tasks, optional features, restore point, and Explorer restart routes were traced to existing Rust UI/provider implementations. No code change was warranted.
- Root review fixed an extra `Arc` wrapper in home-directory setup and a localized UI value type mismatch discovered by Cargo. The macOS build caught and verified the latter. A `#[cfg(target_os = "linux")]` boundary avoids a macOS-only dead-code warning.
