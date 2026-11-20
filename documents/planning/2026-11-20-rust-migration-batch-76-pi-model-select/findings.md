# Findings: Batch 76 pi-rust Model Selector Keybinding

- Upstream: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in the project license/notice files.
- `rpi-tui` defines `app.model.select` with default `Ctrl+L`; the app already reads `app.model.cycleForward` and `app.model.cycleBackward` settings in `ModelCycleBindings`.
- The Material chat panel already has `model_picker_requested` and `model_picker_filter`. `show_model_selector` consumes that request to open the existing searchable model popup.
- No `app.model.select` key event mapping was found in the unified chat panel. The existing `/hotkeys` response reports send, editor, autocomplete, and model-cycle hints but omits model selection.
- The select binding should use the existing shortcut parser and override semantics: valid string or array entries replace the default; null or an empty array disables the action; malformed non-empty values retain the default.
- Selection should only be consumed while the prompt composer has focus, model switching is allowed, models exist, and model/thinking/other blocking dialogs are closed. The action should set the existing popup request and repaint rather than implement another model-selection path.
- No tests or runtime UI verification were performed. The locked offline macOS host `app-unified` Cargo check passed after final source changes; formatting and diff checks passed.
- `app.model.select` must be checked before model-cycle bindings if both settings use the same key; consuming the event once gives selection deterministic priority and prevents a simultaneous cycle.
- The model selector is rendered earlier in the frame than the composer shortcut check. Set `model_picker_requested` and request repaint so the established popup opens on the next frame.
- Review found an existing override-parser edge case: a non-empty JSON array containing no strings was treated as an empty/unbinding array. Batch 76 will make only an actually empty array disable bindings; malformed non-empty arrays will fall back to defaults as documented.
- Independent review caught that `ModelCycleDirection` and the new model shortcut struct shared one Rust source file. Split the enum into its own file to follow the project one-type-per-source-file rule.
