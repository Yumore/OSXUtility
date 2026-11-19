# Findings & Decisions

## Requirements
- Continue the pi-rust Material parity migration in a bounded batch.
- Map pinned `/hotkeys` to actual Material keyboard behavior, with Simplified Chinese, Traditional Chinese, and English.
- Allow only local-only reference and selector commands from the active-turn queue controls, without losing attachments.
- Do not run tests or remove legacy/upstream sources.

## Research Findings
- Pinned pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` implements `/hotkeys` by appending a terminal-specific shortcut reference to the transcript.
- Batch 41 was pushed before this batch began; its `/tools` route is already available while a turn is running.
- Material already exposes localized `agent_chat_send_shortcut_hint` and `agent_chat_editor_shortcut_hint` strings that describe its actual send, editor, navigation, undo/redo, and kill-ring behavior.
- `hotkeys` is reserved by `is_reserved_pi_builtin`, but currently parses as `UnsupportedBuiltin` and is omitted from Material `/help` and autocomplete.
- During a running turn, the composer offers steering/follow-up buttons. `/images`, `/help`, and `/hotkeys` are local UI actions. `/tools` is a narrowly scoped live active-tool update through the existing lane API and approval wrappers. Other session/provider/settings mutations retain their existing idle-only behavior.
- Queue command routing must require no image or text attachments so no user-selected content is silently discarded.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Build the `/hotkeys` card from existing localized Material hint strings. | It keeps documentation aligned with implemented behavior and avoids a second drifting shortcut catalog. |
| Intercept only the four local commands when active and only with no attachments. | The rest may mutate session or external state, and queued messages with attachments must remain intact. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
