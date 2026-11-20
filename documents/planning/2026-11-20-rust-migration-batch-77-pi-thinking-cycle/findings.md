# Findings: Batch 77 pi-rust Thinking-Level Cycle Shortcut

- Upstream: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in the project license/notice files.
- `rpi-tui` defines `app.thinking.cycle` as Shift+Tab. `rpi-cli` reads the current model's supported levels, defaults the current value to Medium, wraps to the next supported level, and selects the first level when the current value is not in the supported list. Empty levels or a failed model lookup produce no update.
- Material's `show_thinking_selector` already reads `model.supported_thinking_levels()`, displays the active/pending level, and changes it through `ChatClient::set_thinking_level`.
- The chat panel currently binds only model select/cycle shortcuts. Its model-only binding struct will be renamed to `ChatKeyBindings` because this batch adds an app-level thinking action using the same settings map/parser.
- The shortcut should be consumed only when the composer is focused and the existing `can_manage_turn` state allows the action; the same popup/dialog gates used for model shortcuts prevent stealing selector input.
- A matched shortcut with no supported levels is consumed but makes no update, matching pi-rust's app-level key handling. Explicit null or an empty array disables the binding; malformed non-empty values keep Shift+Tab.
- If overrides collide, evaluate model selection before model cycling and thinking cycle after both, so one key event triggers at most one action.
- `app.thinking.toggle` is intentionally outside this slice: upstream toggles and persists per-session `display.hide_thinking`, while Material's current preference is global/project scoped. A separate session-metadata contract is needed for exact parity.
- Source changes now add configured Shift+Tab handling through the existing idle/focus and pending-level paths; formatting and compilation remain pending.
