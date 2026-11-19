# Task Plan: Rust Migration Batch 65 - pi-rust History Pagination

## Goal
Match pi-rust `/history [older|newer|latest]` behavior in the Rust Material chat by navigating fixed-size pages of the currently loaded transcript.

## Next Step
Continue the project-wide migration with the next verified feature gap.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare upstream `/history` command and page direction behavior
- [x] Confirm Material currently scrolls by viewport and already loads the current branch's chat messages
- [x] Identify session, branch and active-run transitions that must reset or block page navigation
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Use 50 visible chat messages per page to match the upstream default entry page size
- [x] Keep existing full transcript data and rendered-message cache; page only the visible Material transcript
- [x] Add visible older/newer/latest controls and localized page status
- **Status:** complete

### Phase 3: Implementation
- [x] Add bounded page-index calculation and direction transitions
- [x] Keep latest page selected after session/history replacement and newly submitted messages
- [x] Disable history navigation while a response or queued submission is active
- [x] Localize status, empty, boundary, and busy states in three languages
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused rustfmt check on changed Rust files
- [x] Audit locale keys and placeholders
- [x] Run locked offline app-unified Cargo check
- [x] Record memory/runtime verification limits
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review the scoped diff
- [x] Commit and push this batch
- [x] Verify remote synchronization and clean worktree
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Page the existing in-memory `ChatMessage` transcript in slices of 50. | The current app already loads the full branch; this matches the upstream default visible page size without duplicating or changing stored chat data. |
| Block page changes during active/queued work and return to page zero on new messages or branch/session replacement. | Avoid hiding an in-flight response or leaving the view at a stale relative offset. |
| Keep regular manual scrolling within the selected page. | Slash command directions select a history page; the scroll area continues to handle within-page movement. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
