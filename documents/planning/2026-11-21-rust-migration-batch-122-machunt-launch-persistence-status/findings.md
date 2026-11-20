# Findings & Decisions

## Requirements
- Add explicit scan completion status for Machunt section 2 LaunchAgents and LaunchDaemons in Rust.
- Preserve the current standalone-only invocation, existing finding details, severity, score penalties, signature classifications, notarization check, and suspicious-path rules.
- Keep status summaries useful in standalone CLI text/HTML and show localized status in Material in Simplified Chinese, Traditional Chinese, and English.
- Retain `OSXUtility/Resources/machunt.sh` and its MIT notice pending full functionality and call-reachability review.

## Research Findings
- Legacy section 2 scans `/Library/LaunchAgents`, `/Library/LaunchDaemons`, and `$HOME/Library/LaunchAgents`; when running as root it also scans `/System/Library/LaunchAgents` and `/System/Library/LaunchDaemons`. The shell glob inspects active `*.plist` files, skips absent directories, and follows plist symlinks.
- Legacy program selection uses `Program`, then `ProgramArguments[0]`. It classifies Apple, Developer ID, ad-hoc, unsigned, and invalid signatures; a Developer ID binary rejected by `spctl` gets a warning, while other Developer ID entries ask the user to confirm the vendor. It flags the same temporary/shared/hidden path patterns currently implemented in Rust. It logs `RunAtLoad=true` for unsigned/ad-hoc/invalid entries without changing their score.
- Rust `persistence::scan` calls `startup_macos::scan_for_machunt()`, which uses matching directory/root/active-plist/symlink scope and bounded inventory limits: 500 candidate entries, 16 MiB total plist data, and 30 seconds of filesystem enumeration. Signature commands are bounded at 4 seconds and 256 KiB per stream; the collector adds an overall 90-second signature-audit bound.
- Rust currently emits warning findings for not-notarized Developer ID, ad-hoc, unsigned, invalid-signature, and suspicious-location entries, preserving existing per-finding penalties. It has no structured status. Inventory warnings are reduced to a count note; signature/notarization failures and paths over 4 KiB produce notes but do not mark `Report.truncated`.
- Rust stores `RunAtLoad` and `KeepAlive` in `MacStartupItem`, but the section 2 collector does not display them. It skips items with no `Program` or `ProgramArguments[0]`; those entries must not silently prove complete signature coverage.
- Machunt inventory warnings can describe skipped, unsafe, or unreadable candidate plist entries without setting the generic safety-cap `truncated` flag. The new persistence status therefore treats any scanner warning as INCOMPLETE, while keeping the generic report-limit flag reserved for actual caps.
- Machunt standalone CLI already renders shared `CheckStatus` in text and HTML, and `merge_native_report` forwards it. The Material status rows share a macOS cfg block because `Report.check_statuses` is macOS-only while `security_ui.rs` compiles on all targets.
- A report with no findings could previously show the green no-findings label when a structured check was INCOMPLETE but emitted no finding and did not set `truncated`. The Material summary now checks structured status before presenting a clean no-findings result.
- Empty `HOME` is now rejected by the shared macOS startup scanner before constructing paths. This applies to the app-startup and security-audit scan modes as well as Machunt, preventing an empty value from becoming a relative current-directory scan; Machunt-specific skipped-item warnings remain opt-in.
- The unrelated worktree edit in `runtimes/app-integration/src/features/release/release_package.rs` remains out of scope and must not be staged.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Emit CLEAR only after successful complete inventory/signature assessment with no review-required items. | Empty findings alone are not evidence of complete coverage. |
| Emit REVIEW for suspicious findings and Developer ID publishers that the user should confirm. | The legacy scanner explicitly asks users to verify third-party publishers even when notarized. |
| Emit INCOMPLETE for inventory warnings/truncation, unavailable scan roots/home, skipped or oversized program paths, command errors, and local finding caps. | These cases leave part of the section unassessed. |
| Keep existing findings and penalties even when another portion is incomplete. | Coverage state must not erase evidence already observed. |
| Keep the status in the existing report model and add Material labels rather than changing export schemas. | CLI renderers already support the model; JSON and shared export contracts stay stable. |
| Reserve `truncated` for configured safety/display limits; report skipped candidate coverage through warnings and `CheckStatus::Incomplete`. | Inventory omissions are coverage failures, not necessarily a cap event. |
| When there are no findings, show a warning if any structured status is INCOMPLETE. | A green summary must not conceal incomplete coverage without retained findings. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial source lookup used a wrong path for `startup_macos.rs`. | Located the module at `runtimes/app-unified/src/features/automation/startup_macos.rs` and continued against the actual Rust implementation. |

## Resources
- `OSXUtility/Resources/machunt.sh`, section 2
- `runtimes/app-unified/src/features/security/machunt_audit/persistence.rs`
- `runtimes/app-unified/src/features/automation/startup_macos.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `documents/planning/2026-11-21-rust-migration-batch-118-machunt-standalone-parity/findings.md`
