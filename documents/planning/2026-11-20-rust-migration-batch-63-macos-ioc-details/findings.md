# Findings & Decisions

## Requirements
- Continue project-wide Rust migration; this batch closes one visible-report parity gap, not full migration.
- Preserve Machunt section 14 fixed IOC path checks and the Apple-named launch-item signature heuristic.
- Keep the current known IOC penalty (30) and Apple-named unsigned target penalty (12), without adding new detection criteria.
- Display the matched path and target context in the Rust Material report using Simplified Chinese, Traditional Chinese and English fixed strings.
- Keep report details transient; do not add new persistent logging.
- Do not add or run tests unless explicitly requested.

## Research Findings
- The source section emits a critical finding for each present known IOC path and an alert containing the launch-item path and target for each Apple-named item whose target is not Apple-signed.
- `known_iocs.rs` already checks all eight fixed paths and scans launch-agent/daemon roots for names containing lowercase `apple`, parses the program path and checks Apple signing.
- The native implementation currently updates `score_penalty` and `other_findings` only, so actionable path/target details are absent from the rendered findings list.
- `Finding` has category, severity, title, detail and optional path fields; the Material panel localizes category/title through two helper functions and renders detail/path directly.
- The module has bounded entry, candidate and elapsed-time limits. Keep these unchanged.
- The shared `MAX_FINDINGS` limit is 300; the outer Machunt report merge also applies the same cap across all modules.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Represent fixed path matches as critical `Finding`s, using the matched path field and a localized fixed title/detail. | Match source severity and preserve which indicator triggered. |
| Represent Apple-named non-Apple-signed targets as warning `Finding`s with the plist path and target in the detail. | Preserve the source alert's actionable relationship without changing the signature check. |
| Respect the shared 300-finding cap and account for overflow as `other_findings`/`truncated`. | Keep report memory and UI behavior consistent with the aggregate scanner. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`, section 14
- `runtimes/app-unified/src/features/security/machunt_audit/known_iocs.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
