# Progress: pi-rust message copy shortcut parity

## 2026-11-20
- Confirmed repository is clean and `HEAD` matches `origin/main` at Batch 85 (`9554dceb`).
- Confirmed pinned upstream `app.message.copy` default is Ctrl+X and documented source priority.
- Confirmed Material `/copy` exists and identified egui label/composer selection APIs.
- Added configurable `app.message.copy` with upstream Ctrl+X default and `/hotkeys` label.
- Enabled text selection only for chat transcript Markdown and copied existing transcript selections through egui's selection plugin. The synthetic copy event is removed before drawing the composer so it cannot cut or overwrite a selected draft.
- Added bounded composer selection copying, latest assistant reply fallback, empty-reply notice, and Simplified Chinese/Traditional Chinese/English help and status text.
- Focused rustfmt check, `git diff --check`, and locked offline macOS Cargo check passed. No tests or UI interaction were run.
- Independent review found no remaining regression in selection order, composer mutation, shortcut override handling, or unrelated changes.
- Next: commit the focused code/docs and push to `origin/main`.
