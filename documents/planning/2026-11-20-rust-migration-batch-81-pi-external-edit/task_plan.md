# Task Plan: Rust Migration Batch 81 - pi-rust External Editor

## Goal
Map pinned pi-rust `app.editor.external` into the egui Material composer with configurable keybinding, bounded temporary-file handling, localized status, and stale-session/draft protection.

## Next Step
Continue the remaining project-wide parity audit in the next migration slice.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the pinned upstream key, environment fallback order, and edit result behavior.
- [x] Inspect Material keybinding loading, composer focus/session lifecycle, and existing localization.
- [x] Record environment and draft-preservation constraints in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a worker that edits a secure temporary Markdown file without shell evaluation.
- [x] Preserve attachments and apply output only when session and original draft still match.
- [x] Keep planning artifacts under `documents/planning/2026-11-20-rust-migration-batch-81-pi-external-edit/` per project instructions.
- **Status:** complete

### Phase 3: Implementation
- [x] Add the configurable `app.editor.external` shortcut and Material status flow.
- [x] Apply edited text only to the unchanged draft in the same session.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, diff/planning validation, and locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review process launch, stale results, attachment preservation, and localization; fix the editor-change origin flag found in review.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the focused implementation and documentation, then push under existing user authorization.
- [x] Verify remote synchronization and clean worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Pass the configured editor as a single executable path, without a shell. | Matches pinned pi-rust behavior and avoids interpreting configuration as shell syntax. |
| Keep editor process and file I/O on a worker thread. | An external program may remain open for an arbitrary period and must not block egui. |
| Apply the returned file only if both active session and draft still match their launch values. | Prevents an old editor result from overwriting a new session or newer text. |
| On macOS, launch a new TextEdit instance with `open -n -W`. | Avoids tying the wait to an already-open TextEdit process while keeping the operation blocking until the editor instance exits. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
