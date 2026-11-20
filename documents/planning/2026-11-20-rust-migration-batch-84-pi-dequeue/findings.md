# Findings & Decisions

## Requirements
- Continue the project-wide Rust migration objective; this batch does not close the overall migration.
- Follow pinned pi-rust `app.message.dequeue` semantics in the unified egui Material chat.
- Preserve draft text and every queued image. Do not run tests unless requested.

## Research Findings
- Pinned upstream checkout: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT; notices already recorded in `LICENSES/third-party/`).
- Upstream defaults: Alt+Up outside Windows and Alt+Q on Windows. The handler drains queued steering messages first, then follow-up messages; it prepends all queued text joined with blank lines to the existing editor draft and restores all queued images.
- Current `app-agent` `ChatQueuedMessage` is a display-only summary with `image_count`; `ChatClient::clear_queue` discards the `QueuedMessages` returned by `lane.clear_queue()`.
- Material displays the queue in a card and only offers Clear. The existing draft limit is 4 images, 5 MiB per image, and 16 MiB aggregate.
- The upstream drain can include more images than Material's ordinary draft limit when several queued messages are combined. Silently truncating would lose data. The chosen UI path transfers every image to the draft and blocks send/queue until the user removes enough attachments to fit.
- A current-state check showed previously documented macOS automation memory/process-history differences are already corrected in `memory_automation.rs`; that stale candidate is not part of this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a dedicated restore payload type/event instead of adding images to every queue summary update | Keeps normal queue refreshes lightweight and only transfers image payloads on explicit dequeue. |
| Carry queue kind, text, and image payloads in returned order | Preserves steering/follow-up identity and lets the Material UI restore the full action. |
| Keep all restored images in Material even if the draft exceeds its normal cap | A dequeue must not destructively discard queued images; send/queue remains disabled until the user trims the restored attachments. |
| Add both an explicit queue-card button and the configurable shortcut | Keeps the action discoverable and aligned with upstream keybinding settings. |

## Upstream References
- `crates/rpi-tui/src/keybindings.rs` (`app.message.dequeue` defaults)
- `crates/rpi-cli/src/interactive_tui.rs` (dequeue key dispatch)
- `crates/rpi-cli/src/interactive_tui/events.rs` (`restore_queued_messages_to_editor` and text merge)
- `crates/rpi-harness/src/agent_harness.rs` (`QueuedMessages::iter` restore order)

## Issues Encountered
| Issue | Resolution |
|-------|------------|
