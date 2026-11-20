# Task Plan: Batch 106 Machunt background-item status

## Goal
Add truthful CLEAR/REVIEW/INCOMPLETE reporting for Machunt's macOS registered background-item check in Rust, preserving bounded collection and existing findings.

## Next Step
Batch 106 is delivered; continue with the next verified Rust parity gap.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Trace shell section 3 and the Rust background-item collector
- [x] Identify explicit completion, error, and unrecognized-output paths
- [x] Record scope and safety constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Use the existing structured status model and standalone CLI renderers
- [x] Keep summary labels static and avoid changing shared export schemas
- [x] Create this batch record under documents/planning
- **Status:** complete

### Phase 3: Implementation
- [x] Add a status only after interpreting the sfltool result
- [x] Preserve findings, safety bounds, and app-integration collection behavior
- [x] Group multiple section outcomes correctly in standalone HTML reports
- [x] Update the migration demand record
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped rustfmt and git diff checks
- [x] Run the locked offline macOS host cargo check after checking for active builds
- [x] Independently review outcome classification and report visibility
- [x] Record unavailable tests/runtime/platform validation
- **Status:** complete

### Phase 5: Delivery
- [x] Commit only reviewed Batch 106 files
- [x] Push to the previously requested origin and verify remote sync
- [x] Preserve the unrelated release_package.rs worktree edit
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| A missing command, nonzero exit, or unrecognized non-empty output is INCOMPLETE. | Those states do not prove that the check completed cleanly. |
| Only successful empty sfltool output is CLEAR; parsed Name entries are REVIEW. | This follows the shell's explicit empty-output message and reuses existing per-item findings. |
| Keep report status text static and do not modify shared export schemas. | Existing status renderers support this and no new UI schema migration is needed. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Planning initializer writes under `.planning` by default. | Initialized in a temporary directory, then copied the generated files to the required `documents/planning` task path. |
| Initial planning patch used stale delivery checklist text and was rejected without applying. | Re-read the generated file and applied a patch against its exact template text. |
| Independent review found standalone HTML placed every status under the first section heading. | Updated HTML rendering to open and close a card for each consecutive section, matching the text report grouping. |
