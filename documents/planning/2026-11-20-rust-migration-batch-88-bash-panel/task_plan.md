# Task Plan: Rust migration Batch 88 pi-rust Bash status panel

## Goal
Show pi-rust Bash exit-code and output-truncation metadata in the Rust egui Material tool card while preserving complete streamed-output snapshots.

## Next Step
Independently review history/live metadata merging, structured-path display, status fallbacks, and all three localization strings; then record limits and deliver.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the requested end-to-end Rust migration with the next documented pi-rust Material UI gap
- [x] Identify current Bash execution fields and existing tool-card rendering
- [x] Document initial evidence and questions in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define the metadata model and localized Material presentation
- [x] Confirm history/live-event handling and safe path display
- **Status:** complete

### Phase 3: Implementation
- [x] Preserve Bash exit/truncation metadata through live and historical chat paths
- [x] Render localized status and truncation details in the Material card
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and compile checks
- [x] Independently review live completion, history reload, and display bounds
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the focused code and documentation change
- [ ] Push to origin/main and verify the remote tip
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Preserve only upstream-provided exit/truncation metadata; do not infer status from rendered text. | Tool details are structured, and output text may be truncated or contain arbitrary user data. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial app-unified Cargo check found `name`/`tool_name` borrowed after moving into `ChatToolExecution`. | Parse Bash metadata into a local before moving the tool-name field; rerun the focused check. |
