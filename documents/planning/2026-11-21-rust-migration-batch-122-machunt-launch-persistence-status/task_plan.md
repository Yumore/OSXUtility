# Task Plan: Rust Migration Batch 122 Machunt Launch Persistence Status

## Goal
Report complete, review-needed, or incomplete outcomes for Machunt section 2 LaunchAgent/LaunchDaemon scans through the shared Rust report, CLI, and localized Material UI while preserving existing scan scope and findings.

## Next Step
Stage only the Batch 122 source and documentation files, commit them, push under the existing authorization, and confirm the remote hash.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare Machunt section 2 directories, plist program extraction, signature checks, and suspicious-path rules with the Rust collector
- [x] Trace the shared startup scanner, standalone-only report merge, CheckStatus CLI renderer, and Material platform guards
- [x] Record existing data limits, expected absences, warning/error cases, and existing risk-score behavior
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR/REVIEW/INCOMPLETE precedence and privacy-safe status summaries
- [x] Preserve the legacy active-plist/root scope and existing finding scores
- [x] Confirm note and finding caps and three-language UI mapping
- **Status:** complete

### Phase 3: Implementation
- [x] Add status outcomes to the Machunt LaunchAgent/Daemon collector
- [x] Treat parse, command, inventory, unclassified-program, and display limits as incomplete while preserving findings
- [x] Add localized Material status labels behind the macOS-only status field boundary
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and diff checks
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Build the local macOS Release binaries and assemble a local `.app`
- [x] Independently review status precedence, path coverage, scores, and cfg boundaries
- [x] Record tests, live scans, UI, and non-macOS validations not run
- **Status:** complete

### Phase 5: Delivery
- [x] Update the migration demand document and planning log
- [x] Review only task files and preserve unrelated worktree changes
- [ ] Commit the batch, push under existing authorization, and verify remote synchronization
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse the current `scan_for_machunt()` inventory and retain its active plist, root-only System directory, symlink, item, byte, and time boundaries. | These settings align with the legacy section's directory/glob behavior while retaining the Rust scan's safety limits. |
| Mark unrecognized or failed inventory/signature coverage INCOMPLETE; mark suspicious findings or any Developer ID publisher review REVIEW; otherwise mark CLEAR. | The shell distinguishes verified Apple signatures, requests review of third-party publishers, and emits warnings for unsigned, ad-hoc, invalid, unnotarized, or suspicious-path targets. |
| Let INCOMPLETE take precedence over REVIEW while retaining findings and existing penalties. | Partial coverage must not imply a clean result, and observed evidence must survive failures elsewhere in the scan. |
| Keep all status reads in shared Material UI behind `#[cfg(target_os = "macos")]`. | `Report.check_statuses` is macOS-only but the UI module is cross-platform. |
| Treat an empty HOME as unavailable across the shared macOS startup scanner. | Empty HOME must not turn absolute LaunchAgents paths into relative current-directory paths. |
| Keep skipped-path warning reporting opt-in for Machunt. | Startup UI and security-audit scans preserve their previous reporting behavior. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
