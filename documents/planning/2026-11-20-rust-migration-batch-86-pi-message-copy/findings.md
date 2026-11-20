# Findings: pi-rust message copy shortcut parity

## Upstream reference
- Repository: https://github.com/bigfish1913/pi-rust
- Pinned local revision: `668d7d7b570954715f7781bf22e005ad83d51b2e`
- License: MIT; upstream license and notice are already retained in `LICENSES/third-party/`.
- Upstream shortcut ID: `app.message.copy`; default is Ctrl+X on all platforms.
- Upstream copy order: terminal mouse selection, editor selection, then latest assistant reply. A clipboard failure must keep selection intact. Ctrl+C remains reserved for clear/exit.

## Existing app support
- The Material chat already implements `/copy`, including latest non-empty assistant reply and three localized notice states.
- `ChatKeyBindings` already loads pi-rust `settings.keybindings` overrides and exposes labels to `/hotkeys`.
- egui 0.33.3 `Label::selectable(true)` supports cross-label mouse selection. Its `LabelSelectionState` plugin exposes whether a transcript selection is active, but not the selected range. A synthetic `Event::Copy` lets selected labels write the clipboard before the composer is drawn. Since the plugin can also report a collapsed cursor, assistant-reply and composer-selection clipboard requests are queued first as fallbacks; a non-empty transcript selection is written last and takes priority.
- The composer uses a stable `TextEdit` ID and persists `TextEditState`; selected character ranges can be bounded against the draft before copying.

## Scope limits
- egui's clipboard API requests a clipboard write but does not report native clipboard failure. The app can preserve editor/transcript selection and report its own request state, but cannot reproduce upstream's clipboard failure/retry detection exactly.
- Current transcript rendering is Markdown split into display lines. Selectable egui labels provide visible text selection/copy; clipboard text reflects rendered Markdown text rather than the original Markdown source.
- Linux and Windows Rust targets are not installed locally; only the macOS target is available for Cargo checking.
