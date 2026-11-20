# Task Plan: Rust migration Batch 89 pi-rust Bash command summary

## Goal
Show a sanitized, bounded Bash command summary in the collapsed Rust Material tool card, with the full arguments retained in the expanded view.

## Next Step
Stage only the Batch 89 Rust changes, demand, logger, and planning files; then commit, push, and verify origin/main.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the requested pi-rust TUI migration into the Material chat card
- [x] Confirm the collapsed command display must not reveal unbounded control text
- [x] Record initial scope and safety constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define command extraction, sanitization, and truncation behavior
- [x] Confirm the existing expanded argument path remains unchanged
- **Status:** complete

### Phase 3: Implementation
- [x] Render the collapsed Bash command summary in Material
- [x] Add Simplified Chinese, Traditional Chinese, and English labels
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and macOS host compile checks
- [x] Independently review malformed arguments, control characters, and long commands
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the focused code and documentation change
- [ ] Push to origin/main and verify the remote tip
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the full command in the existing expanded JSON arguments and display only a sanitized preview while collapsed. | Preserves transparency without letting a long single-line shell command dominate the transcript. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial combined patch expected Bash metadata merging in app-agent, but that merge is in app-unified. | Split the data-model, parser, UI, and localization changes into separate context-specific patches. |
| Closeout patch expected a different progress-table heading than the initialized template. | Re-read the plan files and reapplied the updates against their exact structure. |
