# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration; this slice closes Machunt section 8 parity while leaving the full goal active.
- Add read-only TCP listening-socket and established-connection inventory to the native macOS Machunt report, matching the existing standalone section's fixed lsof selectors and informational semantics.
- Run as the app's current user without requesting privilege elevation. Disclose that other users' sockets may not be visible; apply the source's listener-name filter only when the app is already root.
- Bound command time/output and displayed rows; sanitize system output. Query failures and display caps must be explicit rather than reported as a clean empty scan.
- Localize fixed user-facing descriptions/status in Simplified Chinese, Traditional Chinese, and English. Keep process/socket output local to the transient report.
- Do not remove or modify retained third-party Machunt source in this partial parity batch. Do not add or run tests unless the user asks.

## Research Findings
- Current branch `main` is clean and synchronized at `52478f7f` after Batch 60.
- The retained Machunt v2.0.0 MIT `OSXUtility/Resources/machunt.sh` section 8 runs `lsof -nP -iTCP -sTCP:LISTEN`, and `lsof -nP -iTCP -sTCP:ESTABLISHED`. When root, it filters listener rows whose first column is `rapportd`, `sharingd`, `ControlCe`, or `launchd`. When not root, it prints a note that ports owned by other users may not be visible. The section prints tables only; it creates no findings or score penalties.
- `machunt_audit::scan_macos()` has a native ARP-neighbor module and a native DNS/proxy module after Batch 60, but no TCP socket inventory. `process::run_bounded_output` supports direct commands, a process group, timeout, and bounded stdout/stderr.
- `Report.notes` are rendered in the existing Material security report. Automation history stores only score/count summaries, not these note contents. `machunt_description` is the existing three-language privacy disclosure surface.
- The full project remains mixed-language. This section-level integration does not justify deleting the retained upstream scanner, which still contains other standalone-only behavior.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add `network_connections.rs` with separate fixed LISTEN and ESTABLISHED queries, each 5 seconds and 1 MiB per stream. | Keep responsibilities separate and bound the app scan even if lsof stalls or emits excessive output. |
| Parse lsof's header separately, apply the upstream root-only listener filter, and keep up to 40 sanitized rows of at most 384 characters per query. | Retain useful context while limiting transient UI data; report truncation explicitly. |
| Use transient localized report notes and a current-user visibility note, with no finding or score changes. | Match the source section and make the app's privilege boundary clear. |
| Expand the existing Machunt privacy disclosure to mention DNS/proxy settings, process IDs, and local/remote socket endpoints. | Network audit tables/settings can contain user, process, and endpoint details and remain visible in the report. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
