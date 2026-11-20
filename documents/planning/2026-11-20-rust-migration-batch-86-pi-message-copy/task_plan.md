# Task Plan: pi-rust message copy shortcut parity

## Goal
Integrate upstream `app.message.copy` into the shared egui Material chat, including configurable keybinding, copy priority for transcript/draft selections and latest assistant reply, and localized `/hotkeys` help.

## Current Phase
Phase 4: delivery

## Phases

### Phase 1: Requirements and discovery
- [x] Confirm pinned pi-rust keybinding, default shortcut, and copy-source priority
- [x] Inspect existing egui transcript, composer, slash command, and localization APIs
- **Status:** complete

### Phase 2: Implementation
- [x] Add the configurable `app.message.copy` binding and Material chat dispatch
- [x] Enable mouse selection only for transcript Markdown and copy selection safely
- [x] Add Simplified Chinese, Traditional Chinese, and English shortcut guidance
- **Status:** complete

### Phase 3: Verification and independent review
- [x] Run focused formatting and `git diff --check`
- [x] Run locked offline macOS `cargo check` for the unified app
- [x] Review copy priority, selection bounds, shortcut conflicts, and unrelated changes
- **Status:** complete

### Phase 4: Delivery
- [ ] Commit the focused code and documentation change
- [ ] Push to `origin/main` and verify remote HEAD/worktree
- **Status:** pending

## Decisions
- Preserve upstream Ctrl+X as the default and use settings override key `app.message.copy`.
- For copy priority use transcript label selection first, composer selection second, latest non-empty assistant reply third.
- Keep selection enabled only for chat transcript Markdown; do not change remote transcript, command, or other Markdown views.
- Reuse existing `/copy` localized notices for assistant replies and add localized notices for selected text.
- When a transcript selection is active, inspect and consume the copy binding before labels are rendered, queue assistant/draft fallback copies, inject egui `Event::Copy`, then remove that synthetic event before the composer is rendered. This preserves selection priority even if egui reports a collapsed cursor and prevents the composer from cutting or overwriting transcript text.
- If no transcript selection is active, handle copying after existing shortcuts so current shortcut precedence is preserved.

## Validation scope
- `rustfmt --check --edition 2021 --config skip_children=true` passed for the four touched Rust files.
- `git diff --check` passed.
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS with existing Android/Homebrew dead-code warnings and the `block 0.1.6` future-compatibility notice.
- No automated tests were added or run. Cargo check and static review validate compilation and implementation structure only; no GUI/device interaction is claimed.
