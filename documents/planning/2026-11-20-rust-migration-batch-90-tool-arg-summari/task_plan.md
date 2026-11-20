# Task Plan: Rust migration Batch 90 builtin tool argument summaries

## Goal
Display concise, bounded argument summaries for pi-rust builtin tools in collapsed Rust Material cards while retaining full arguments in the expanded view.

## Next Step
Commit the focused implementation and planning record, push it to `origin/main`, and verify the remote tip.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the requested pi-rust TUI migration with generic tool card parity
- [x] Keep existing global expansion and Bash status/command metadata behavior
- [x] Record scope and safety constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Port the pinned upstream field mappings because its helper is private
- [x] Bound and sanitize displayed summaries
- **Status:** complete

### Phase 3: Implementation
- [x] Show concise argument summaries for supported built-in tools
- [x] Keep complete JSON arguments in expanded cards
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and macOS host compile checks
- [x] Independently review malformed JSON, unknown tools, and long summaries
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the focused code and documentation change
- [ ] Push to origin/main and verify the remote tip
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Limit summaries to upstream-known tool argument fields and fall back to no summary for unknown or malformed shapes. | Avoids dumping arbitrary arguments into a collapsed card. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial shared-summary refactor expected the parser fields in a different order. | Inspect the exact current struct/helper and apply the data-model, parser, and UI edits separately. |
