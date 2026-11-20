# Findings & Decisions

## Requirements
- Add explicit completion status for Machunt section 12 recently modified sensitive files.
- Preserve the current standalone-only behavior, scan roots, depth, seven-day window, exclusions, bounds, and lack of risk scoring.
- Display status in CLI text/HTML and Material UI with Simplified Chinese, Traditional Chinese, and English labels.
- Keep `OSXUtility/Resources/machunt.sh` and its MIT notice until full parity and reachability review is complete.

## Research Findings
- Batch 118's coverage map lists recently modified configuration files without a structured `CheckStatus`; Batch 124 added browser-extension status.
- Legacy section 12 uses `find` over `/Library/LaunchAgents`, `/Library/LaunchDaemons`, `$HOME/Library/LaunchAgents`, `/etc`, `/Library/PrivilegedHelperTools`, and `$HOME/Library/Preferences`, with `-maxdepth 2 -type f -mtime -7`. It excludes `.plist.lockfile` and paths containing `/com.apple.`; it lists paths without assigning score penalties.
- Rust uses the same roots and exclusions, with a seven-day exact age window, depth 2, 5,000-entry cap, five-second cap, and 100 displayed paths. Missing/unusable HOME marks incomplete while system roots remain scanned; absent roots are normal, while configured roots that are not directories, traversal/metadata errors, safety caps, and unavailable roots affect report status.
- The collector preserves partial paths in a note but currently emits no structured `CheckStatus`; Material localization already covers the existing note and incomplete-limit messages.
- A non-empty but nonexistent/non-directory HOME previously omitted user roots without setting the `home.is_none()` incomplete flag. HOME availability must be validated before claiming complete user-scoped coverage.
- Status model access in shared `security_ui.rs` must stay inside the macOS-only cfg guard; the standalone CLI's text/HTML renderer already handles status values.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Treat any recent paths as REVIEW only when inventory coverage is complete; classify missing roots as normal. | This matches the section's informational purpose and legacy absent-directory handling. |
| Treat HOME resolution failure, all roots absent, traversal/metadata failures, scan limits, and displayed-path caps as INCOMPLETE while retaining found paths. | These conditions leave some intended locations or results unverified. |
| Treat an existing configured root that is not a directory, or a queued child directory that changes type before traversal, as INCOMPLETE. | These paths were expected to be scan roots/directories and cannot be treated as a complete traversal when their type changes. |
| Do not add risk penalties for recent paths. | The legacy section only reports paths for human inspection. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`, section 12
- `runtimes/app-unified/src/features/security/machunt_audit/recent_configuration_files.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/planning/2026-11-21-rust-migration-batch-118-machunt-standalone-parity/findings.md`
