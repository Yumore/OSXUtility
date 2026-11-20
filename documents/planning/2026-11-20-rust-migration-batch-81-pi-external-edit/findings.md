# Findings & Decisions

## Requirements
- Integrate the pinned pi-rust `app.editor.external` action into the egui + Material chat composer.
- Respect `settings.keybindings` forms already used by the app: string, string array, and explicit null/empty unbinding; report the effective shortcut in `/hotkeys` and all three languages.
- Do not block UI while the editor runs. Preserve attachments and never auto-send edited text.
- Never apply a stale edit to a different session or to text the user changed while the editor was open.

## Research Findings
- Upstream reference: `bigfish1913/pi-rust`, commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already pinned in the project.
- Upstream `app.editor.external` defaults to Ctrl+G. It writes the draft to a temporary `.md`, chooses `RPI_EXTERNAL_EDITOR`, then `VISUAL`, then `EDITOR`, then `notepad` on Windows or `nano` elsewhere, starts the executable directly with the file path, waits for exit, and reads the file back only on success.
- The Material desktop adaptation uses a new TextEdit instance through `/usr/bin/open -n -W -a TextEdit` as the macOS fallback, because a GUI app has no terminal for the upstream `nano` default. Windows keeps `notepad.exe`; Linux keeps upstream `nano`.
- Material already has lazy-loaded shortcut configuration in `agent_chat_ui/chat_key_bindings.rs`, composer focus gating in `agent_chat_ui.rs`, and `/hotkeys` rendering with localized hint templates.
- The editor should receive only composer text. Current image/text attachments remain in Material and must survive the operation unchanged.
- `tempfile` is already used by app-unified; no additional dependency should be needed.
- When edited text returns, use the ordinary editor-change notification (`from_extension=false`); the action is not an extension edit and must not be mislabeled to extension callbacks.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use a secure temporary file and a background worker, following upstream's no-shell launch model. | Keeps the UI responsive and avoids shell interpolation of user environment configuration. |
| Store the launch session and original text with the task; discard results if either changed. | The app stays interactive while an external editor is open. |
| Preserve current Material attachments and only update the text draft. | Upstream's editor action operates on text; attachment state belongs to the Material composer. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned pi-rust source: `crates/rpi-tui/src/keybindings.rs`, `crates/rpi-cli/src/interactive_tui/state.rs`, and `crates/rpi-cli/src/interactive_tui/run.rs` at commit `668d7d7b570954715f7781bf22e005ad83d51b2e`.
- Linux's upstream `nano` fallback may fail when the desktop app has no terminal; surface a localized error and retain the draft.
