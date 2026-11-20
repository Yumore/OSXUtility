# Task Plan: Rust Migration Batch 127 Pi Bash Execution Duration

## Goal
Show the completed execution duration on Rust Material Bash tool cards using the existing chat event lifecycle, matching pinned pi-rust display behavior without inventing durations for historical records.

## Next Step
Batch complete. Continue with the next parity audit in a separate task directory.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare pinned pi-rust Bash timing with current Material tool cards
- [x] Confirm existing ToolExecutionStart/End event boundaries and history behavior
- [x] Document the display scope and validation limits in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a per-call-ID `Instant` map and leave historical details unset
- [x] Keep elapsed formatting and localized presentation in the existing Material UI path
- **Status:** complete

### Phase 3: Implementation
- [x] Capture elapsed time by Bash call ID with a bounded in-flight timer map
- [x] Pass optional duration through app-agent into the Material card
- [x] Add Simplified Chinese, Traditional Chinese, and English duration labels
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust formatting and `git diff --check`
- [x] Build the locked offline macOS x86_64 Release app and package the `.app`
- [x] Independently review concurrent calls, event ordering, and historical records
- [x] Verify app/helper/Finder architectures, plist files, deep strict signature, and matching Mach-O UUIDs
- **Status:** complete

### Phase 5: Delivery
- [x] Review outputs
- [x] Record that the local bundle is preview-only because 72 Cargo packages lack local license files
- [x] Deliver the migration slice and build artifact
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse the existing host target instead of a separate explicit-target artifact directory. | The host triple already is `x86_64-apple-darwin`; this avoids rebuilding the entire dependency graph into a second directory. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial release compilation found `status` referenced on `ChatBashToolDetails`, which does not own the status field. | Read status from the enclosing `ChatToolExecution`; the corrected macOS release build completed successfully. |
