# Findings & Decisions

## Requirements
- Continue full-project migration to Rust with the egui + Material interface and Simplified Chinese, Traditional Chinese, and English UI.
- Keep the pinned pi-rust behavior and configuration contract visible in Material.
- Do not replace the unified GUI with terminal-only behavior.

## Research Findings
- `rpi-tui` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` defines `app.message.followUp` with Alt+Enter by default; Windows additionally supports Ctrl+Q.
- Upstream uses the binding while a turn is running to queue a follow-up; while idle, the same gesture submits the current prompt.
- `ChatKeyBindings` already reads per-action pi-rust overrides and formats them for `/hotkeys`, but does not include `app.message.followUp`.
- Material already has `send`, `queue_message(ChatQueueKind::FollowUp)`, and existing busy/attachment/queue guards. The composer remains enabled during a turn unless a queue submission or OAuth action is pending.
- Existing keyboard event consumption for model selection, cycling, thinking controls, clipboard paste, and external editing occurs before the multiline editor is rendered; the new binding must follow that pattern.
- The Material send path is guarded by current idle/session state; its queue path is guarded by pending submission, queue clearing, OAuth, and image capability state. During a run, the composer remains enabled so the existing follow-up button can queue content.
- Upstream source checkout is at `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7` and is pinned by the workspace manifest. License and notice are retained under `LICENSES/third-party/`.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use the shared settings parser and existing `ChatKeyBindings` model | Preserves string/array/null/empty override semantics and displays the actual resolved binding. |
| Route through the existing Material send/queue methods | Avoids a second submission pipeline and retains localization, image handling, command dispatch, and busy guards. |
| When idle the binding calls `send`; while running it calls the existing follow-up queue method | Matches the upstream action's dual behavior while preserving Material's existing send and queued-message state handling. |
| Do not map the terminal-only Ctrl+C/Ctrl+D exit semantics to desktop window behavior in this batch | The app has native close controls and terminal semantics are not equivalent to Material interaction. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
