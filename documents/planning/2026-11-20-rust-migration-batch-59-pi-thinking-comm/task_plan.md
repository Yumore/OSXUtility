# Task Plan: Rust Migration Batch 59 - Pi Thinking Visibility

## Goal
Port pi-rust's persisted `hide-thinking` behavior to Material chat by preserving assistant thinking blocks from history and live updates, displaying them by default, and letting users hide/show them from a localized control.

## Next Step
Continue the project-wide Rust parity audit with the next verified gap.

## Current Phase
Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue the project-wide Rust migration by closing a documented pi-rust command gap
- [x] Verify the pinned upstream `/thinking` command is already implemented in Material
- [x] Verify the pinned upstream `hide-thinking` setting and current message/rendering gaps
- [x] Document requirements and constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a source-faithful message and preference path for historical and streaming thinking blocks
- [x] Record affected modules and three-language UI surfaces
- **Status:** complete

### Phase 3: Implementation
- [x] Preserve typed assistant thinking in app-agent history and stream events
- [x] Render or hide thinking blocks in Material using the Pi setting
- [x] Localize and persist the visibility control without changing model thinking level
- [ ] Add/update tests only if required by the user; do not run tests unless requested
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run appropriate static checks and a macOS host Cargo check
- [x] Independently review history/live streaming, visibility precedence, trust scope, localization, and unrelated diffs
- [x] Document exact validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Create one issue-scoped local commit after review
- [x] Push to origin under the user's standing explicit authorization and verify sync
- [x] Deliver the slice while keeping the project-wide goal active
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep assistant thinking as a typed `ChatMessage` field and include it in live stream events. | Preserve source content through history and live rendering without folding it into the assistant answer. |
| Render thinking in its own labeled block; visibility defaults to on. | Match pi-rust `hide_thinking_block` semantics and keep presentation separate from model thinking-level generation settings. |
| Read a trusted project override before the global setting; update only an existing project override, otherwise save globally. | Preserve the Pi precedence without creating project settings as a side effect of the Material display control. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Review found the initial history predicate edit applied to the user-message arm. | Moved the thinking-only retention condition to the assistant arm before validation. |
| Initial focused rustfmt check reported formatting adjustments. | Applied the reported changes and reran the focused check successfully. |
