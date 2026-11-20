# Task Plan: Rust migration Batch 92 edit diff cards

## Goal
Render `edit` tool `details.diff` payloads as bounded, color-coded previews in Rust Material chat cards.

## Next Step
Commit the focused implementation and planning record, push it to `origin/main`, and verify the remote tip.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the pinned upstream `edit` diff source and preview limits
- [x] Confirm app-agent receives `details.diff` on tool result events
- [x] Preserve generic output and per-session expansion behavior
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Add bounded ANSI/control-clean diff extraction for `edit` only
- [x] Add theme-aware Material colors and localized diff labels
- **Status:** complete

### Phase 3: Implementation
- [x] Render a 6-line collapsed preview and a 40-line expanded view
- [x] Preserve diff data across update/end event merges
- [x] Keep existing output and non-edit tool card behavior
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and macOS host compile checks
- [x] Independently review malformed, long, and non-edit diff details
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit and push the focused implementation and planning record
- [ ] Verify local and remote branch tips
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Parse `details.diff` only for `edit` tools, with bounded sanitized text and bounded rendered rows. | Mirrors upstream's dedicated edit diff panel while limiting work per card. |
| Use Material theme semantic colors for added and removed lines. | Keeps the diff readable in light and dark themes. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
