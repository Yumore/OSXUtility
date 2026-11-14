# 2026-11-15 Windows System Audit unified integration

## Findings

- The old Rust `app-ui` Overview invoked `app_core::system_audit::run_system_audit`; the unified `app-unified` Overview did not expose this existing Windows-only audit.
- Windows system metrics, Defender status, Windows version, installed-application inventory, cleanup-candidate audit, and JSON/Markdown/CSV report writer already existed in `app-platform-windows`. The missing piece was the unified UI route and operation lifecycle.
- The audit is read-only. Its cleanup provider enumerates candidate files and records scan diagnostics; it does not perform cleanup.

## Changes

- Added a unified Overview panel with separate read-only scan and scan-plus-report actions.
- Displayed device resources, Defender and OS status, installed-app migration counts, cleanup totals, scan diagnostics, and bounded detail lists (500 installed applications; 200 migration candidates and cleanup files). Install, source, and target paths use the existing core user-profile redaction.
- Sent generic task metadata and terminal status to the shared Activity stream; no report paths, provider diagnostics, or candidate names are included in Activity summaries.
- Added three-language fixed UI and task text. Report paths and provider diagnostics remain local runtime data.
- Preserved the existing provider and report writer implementation.

## Validation and limits

- Audited all 67 locale references for Simplified Chinese, Traditional Chinese, English, and matching placeholders.
- Targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed.
- macOS compiles the shared panel code, but the Windows-only provider construction is excluded from this host build. Windows target compilation, audit execution, report file output, and GUI interaction were not verified. No tests or system audit were run.
