# Task Plan: Rust Migration Batch 56 - Pi Session Share

## Goal
Bring the pinned pi-rust `/share` command into the unified Material chat, preserving upstream share output while requiring explicit consent before any network upload and supporting the clipboard fallback.

## Next Step
Continue with the next remaining parity gap in the project-wide Rust migration.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned upstream exposes `/share` and locate its implementation.
- [x] Inspect upstream output, fallback, process, and error behavior.
- [x] Inspect Material transcript export, clipboard, async process, localization, and busy-state seams.
- [x] Record the correction to the previous `/share` audit.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a Material review dialog with a local copy action and a distinct external gist action.
- [x] Require idle session state and refuse pending composer attachments so the exported content is unambiguous.
- [x] Serialize the persisted current entry chain with upstream `/share` message filters and formatting.
- [x] Keep `gh` invocation in a bounded background worker, validate its returned URL, suppress stderr, and never echo transcript contents in errors.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement `/share` in Material using the upstream persisted user/assistant transcript representation.
- [x] Add safe process invocation, confirmation, status, and clipboard fallback.
- [x] Add Simplified Chinese, Traditional Chinese, and English command text.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, static localization checks, and `git diff --check`.
- [x] Run locked offline macOS host Cargo check after confirming no Cargo job is active.
- [x] Independently review consent, command injection, session data exposure, busy/attachment handling, and output/error handling.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing demand/logger documentation.
- [x] Create one reviewed local commit and push under the user's standing authorization.
- [x] Verify remote and worktree state.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Never upload session content as a side effect of typing `/share`; require a separate explicit confirmation for a GitHub gist. | The command transfers private conversation data to an external service. |
| Keep the clipboard fallback available without starting a network request. | This matches upstream's local fallback and lets the user choose their own sharing destination. |
| Serialize only the persisted current entry chain using upstream `/share` formatting. | This excludes recovery-copy and internal entry variants while retaining the upstream user/assistant text, thinking, tool-call, and image-placeholder rules. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Previous status audit incorrectly concluded that pinned pi-rust has no `/share`. | Corrected after searching the actual `crates/rpi-cli/src/interactive_tui` implementation. |
| The first planning update patch did not match the exact current Markdown table context. | Re-read the initialized planning files and will apply smaller patches against the current content. |
| A follow-up planning patch targeted findings text under the task-plan file. | Re-read the separate plan and findings files, then split the edits by file. |
| A combined UI source patch failed because its event-handler context did not match. | Split the module, parser, dispatcher, attachment, and event edits into focused patches. |
