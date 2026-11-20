# Findings & Decisions

## Requirements
- Add explicit completion status for Machunt section 10 browser extension inventory.
- Preserve Safari and Chrome/Brave/Edge scan roots, existing metadata notes, inventory limits, privacy controls, and standalone-only invocation.
- Display status in CLI text/HTML and localized Material UI in Simplified Chinese, Traditional Chinese, and English.
- Retain `OSXUtility/Resources/machunt.sh` and its MIT notice pending full behavior and reachability review.

## Research Findings
- Batch 118's latest CLI coverage map lists browser extensions without a structured `CheckStatus`; Batch 123 addressed the running-process collector.
- Legacy section 10 lists `$HOME/Library/Safari/Extensions` and searches Chrome, Brave, and Edge user-profile extension manifests. Missing browser roots are silently skipped. The section is standalone-only and does not assign risk penalties to listed extensions.
- For every discovered Chromium `manifest.json`, the shell prints the manifest directory even if the `name` field is absent. Rust previously returned `Ok(None)` for a valid nameless manifest and silently omitted that extension from the report.
- Rust scans the same Safari, Chrome, Brave, and Edge roots. It reads Chromium manifest metadata with symlink/file-identity checks and uses a 5-second scan bound, 4,000 directory-entry cap, 200 extension-note cap, and 128 KiB per-manifest limit. Existing directory/manifest errors and safety caps add incomplete notes, but no structured status is emitted.
- The scanner previously treated missing or empty HOME as an empty report, which could appear equivalent to a successful empty inventory even though none of the per-user roots was checked. An unset HOME, empty HOME, or HOME that does not resolve to a directory must now be INCOMPLETE.
- Safari's empty-inventory note must be suppressed when an entry was skipped for unsafe metadata; otherwise a report could say no extensions were found despite incomplete inspection.
- Existing `security_ui.rs` localization handles extension names and two metadata warnings. The report status field is macOS-only and must remain inside the existing Material cfg guard.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Treat missing browser roots as normal when HOME is available, because browser installation is optional. | The shell also skips absent roots without treating them as an error. |
| Treat one or more discovered extensions as REVIEW inventory rather than a malicious finding. | The legacy section asks the user to inspect installed extensions but does not score them. |
| Treat missing HOME, unsafe metadata, and scan caps as INCOMPLETE while retaining listed extensions. | The scan cannot claim a complete per-user inventory when any required root or candidate could not be safely inspected. |
| Use the extension ID as the fallback display label for a valid manifest without a name. | Preserve the legacy manifest-path inventory without implying a name was present. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`, section 10
- `runtimes/app-unified/src/features/security/machunt_audit/browser_extensions.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/planning/2026-11-21-rust-migration-batch-118-machunt-standalone-parity/findings.md`
