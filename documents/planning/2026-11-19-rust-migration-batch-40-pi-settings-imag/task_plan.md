# Task Plan: Rust Migration Batch 40 - Pi Material Settings and Images

## Goal
Map pinned pi-rust `/settings` and `/images` commands into existing Material chat/settings flows, with an ephemeral panel-scoped image preview toggle and three-language UI.

## Next Step
Continue the full project-wide Rust migration in the next audited parity batch; Batch 40 does not complete the project goal.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue the active project-wide Rust migration and close verified pi-rust Material command gaps.
- [x] Identify constraints: use existing Rust UI, preserve attachment/message data, keep image visibility ephemeral, support three languages, do not add/run tests, retain upstream sources.
- [x] Document upstream command semantics and current Material routes in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Route `/settings` to the existing Agent Settings view.
- [x] Route `/images` to a Material selector with show/hide options; default to visible and preserve the existing image-count summary.
- [x] Ensure hidden previews do not enqueue image decoding, and keep command handling available while a turn runs.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement parser/dispatch, dialog state/rendering, help/autocomplete, and Simplified Chinese, Traditional Chinese, and English strings.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Do not add or run tests unless explicitly requested.
- [x] Run targeted Rust formatting, localization audit, `git diff --check`, planning validation, and locked offline macOS host `cargo check`.
- [x] Independently review command reservation, attachment handling, panel state lifetime, and preview decode gating.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing pi integration demand and logger.
- [x] Commit this batch, push under standing authorization, and verify remote/worktree state.
- [x] Keep the full project migration active; do not clean legacy/upstream sources or claim completion.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep image preview visibility in the Material chat panel only; do not persist it to pi settings. | Upstream stores the toggle in live TUI state, and preview visibility must not change submitted image payloads. |
| Reuse Agent Settings navigation for `/settings`. | The Material page already owns runtime settings; a duplicate selector/state model would diverge. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial `rustfmt --check` found layout changes in the new dispatch and selector code. | Ran Rust 2021 rustfmt on the changed Rust files. |
| Independent review found no visible confirmation when changing image previews in a chat without images. | Added localized visible/hidden notices after the user applies the selector. |
| A broad source patch used stale layout context and did not apply. | Re-read the exact surrounding code and split the change into smaller patches; the failed patch made no changes. |
| A combined command-routing patch did not match the current indentation/context. | Applied the attachment-handling and dispatch changes as separate patches. |
| An exploratory `rg` command referenced an unmatched zsh glob. | Reran targeted searches against existing paths; no source state changed. |
