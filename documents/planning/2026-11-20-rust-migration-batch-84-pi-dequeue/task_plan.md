# Task Plan: pi-rust dequeue action in Material chat

## Goal
Map pinned pi-rust `app.message.dequeue` to the egui Material chat: restore queued steering and follow-up messages in order, prepend their text to the current draft, restore their images, and expose the configurable platform shortcut and queue-card action.

## Next Step
Record the verified implementation and deliver this focused batch; continue the overall migration with the POSIX Kudu manual scan/review/confirm/receipt gap.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned upstream key defaults and queue restore order
- [x] Inspect app-agent queue commands/events and Material attachment limits
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a queue restore event that carries each message's text and images
- [x] Preserve every restored image and disable send/queue while aggregate attachment limits are exceeded
- [x] Define failure and empty-queue behavior
- **Status:** complete

### Phase 3: Implementation
- [x] Add app-agent dequeue command/result API
- [x] Add Material keybinding, visible action, draft merge, image restore, and localized feedback
- [x] Update Pi and project migration records
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Focused Rust formatting and diff checks
- [x] Locked offline macOS host Cargo check
- [x] Independent review of ordering, image limits, session changes, and busy-state paths
- **Status:** complete

### Phase 5: Delivery
- [x] Commit and push the verified batch (`8468655b`)
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Drain through the active app-agent session and return complete queued messages | Preserves the pinned harness cancellation and lane semantics while keeping Material independent of the TUI. |
| Keep queue order as the upstream `QueuedMessages::iter()` order (steering, then follow-up) | Matches the upstream restore implementation. |
| Restore every queued image, even when the result exceeds the ordinary composer cap | Avoids silently losing drained queue content; disable sending/queueing until the user removes attachments to fit the established cap. |
| Consume dequeue before follow-up when a user configures the same chord | Matches the upstream key handler order and makes conflicts deterministic. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
