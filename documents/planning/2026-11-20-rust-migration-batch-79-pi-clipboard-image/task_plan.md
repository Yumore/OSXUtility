# Task Plan: Rust Migration Batch 79 - pi-rust Clipboard Image Shortcut

## Goal
Map pinned pi-rust `app.clipboard.pasteImage` into the egui Material composer using safe existing clipboard and attachment paths where their behavior matches upstream.

## Next Step
Continue the remaining pi-rust clipboard parity gap: native Finder/Explorer file-list formats and pasted image paths.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue full Rust migration with a focused pi-rust Material parity slice.
- [x] Identify upstream key/default/fallback behavior and current cross-platform clipboard limitations.
- [x] Trace current clipboard decode, validation, attachment limits, and prompt submission behavior.
- [x] Document findings in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a safe, explicit Material interaction for bitmap image paste and ordinary text fallback.
- [x] Reuse existing image validation and attachment pathways where compatible.
- **Status:** complete

### Phase 3: Implementation
- [x] Add configurable `app.clipboard.pasteImage` support and the Material composer action/shortcut.
- [x] Preserve image size limits, localization, and no-implicit-send semantics.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, `git diff --check`, plan validation, and locked offline macOS host Cargo check.
- [x] Review empty/text/image clipboard, size limits, unsupported platform, focus/overlay, and streaming behavior; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [ ] Independently review and commit only Batch 79 changes.
- [ ] Push under existing user authorization and verify remote/worktree state.
- [x] Independently review and commit only Batch 79 changes.
- [x] Push under existing user authorization and verify remote/worktree state.
- **Status:** complete

Implementation commit: `e07561e5` (`feat: add pi clipboard image paste`), pushed to `origin/main`.

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Implement bitmap paste and ordinary text fallback in this batch; leave native Finder/Explorer file-list formats as an explicit follow-up gap. | Native aliases and CF_HDROP need separate macOS/Windows clipboard integrations; app attachment size/count rules also differ from the TUI queue. |
| Run clipboard reads and PNG encoding off the UI thread; insert fallback text with the prompt editor's cursor-aware insertion method after the async result is known. | Avoid blocking the UI and preserve editor selection behavior when no image is present. |
| Match upstream default bindings: Ctrl+V off Windows; Ctrl+V and Alt+V on Windows. | Preserve pi-rust keybinding configuration and platform defaults. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
