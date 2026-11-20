# Task Plan: Rust Migration Batch 120 Machunt Quarantine Coverage

## Goal
Complete structured coverage reporting for Machunt section 16's recently downloaded quarantined executables in the Rust report, preserving informational-only findings, bounded scanning, and standalone CLI parity.

## Next Step
Continue the project-wide Rust migration with the next audited parity gap.

## Current Phase
Phase 5: Delivery (complete)

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare retained Machunt section 16 with the Rust quarantine collector
- [x] Trace collector registration, APP_INTEGRATION behavior, report/status rendering, and existing privacy/redaction flow
- [x] Record confirmed parity requirements and safety boundaries in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR, REVIEW, and INCOMPLETE outcomes for empty, found, and partial scans
- [x] Keep quarantine source identifiers and paths within current sanitization and output limits
- [x] Confirm the existing shared status model is sufficient without changing export schemas
- **Status:** complete

### Phase 3: Implementation
- [x] Add section 16 coverage status to the Rust report
- [x] Preserve partial findings and mark incomplete conditions without changing scoring
- [x] Ensure Material and standalone CLI expose the new status through existing paths
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped formatting and diff checks after the final edit
- [x] Run a locked offline macOS host cargo check with six jobs after the final edit
- [x] Independently review bounds, symlink handling, coverage semantics, scoring, and scope
- [x] Record unrun filesystem, GUI, test, and non-macOS validation
- **Status:** complete

### Phase 5: Delivery
- [x] Update the cross-platform migration demand document and this batch log
- [x] Review the final diff while preserving unrelated working-tree changes
- [x] Create one local commit, push under existing user authorization, and verify remote synchronization
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Extend the existing quarantine collector and `CheckStatus` model. | The Rust scanner already handles section 16 paths and data; the missing parity signal is whether coverage was clear, found, or incomplete. |
| Keep quarantine records informational. | Section 16 reports download metadata for review and should not imply malware solely because a file was quarantined. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initialized task_plan.md was accidentally deleted during an attempted edit. | Reconstructed the initializer's five-phase structure and will validate the exact plan path before implementation. |
| Initial Rust import and UI helper patches used stale context. | Inspected the current source and reapplied each change with exact anchors. |
| First scoped `rustfmt --check` found a tuple-match layout difference. | Applied scoped `rustfmt` to the three changed Rust files; rerun the check. |
| Attempted note-localization patch did not match because the mappings were already applied. | Confirmed the current diff contains the localization cases; made no additional source change. |
| Cargo `check` rejected the Gradle-specific `--no-parallel` flag. | Removed the Gradle-specific flag; the locked offline check passed with `--jobs 6`. |
| A final phase-update patch used outdated plan text. | Re-read the current plan and applied the phase transition with exact anchors. |
| A progress-file patch included a resource line that exists only in findings.md. | Split the updates and used the correct file-specific context. |
