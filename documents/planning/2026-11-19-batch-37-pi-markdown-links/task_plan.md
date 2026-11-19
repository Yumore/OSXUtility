# Task Plan: Rust Migration Batch 37 - Pi Material Markdown Links

## Goal
Add explicit, clickable navigation for safe web links rendered in Pi Material chat transcripts while preserving the pinned pi-rust Markdown display and Material theme.

## Next Step
Continue the project-wide Rust migration with the next audited parity gap; this Markdown link slice is complete, and the overall migration remains in progress.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the current UI renders link labels and destinations but has no click action.
- [x] Verify the pinned pi-rust renderer's link display contract and current external URL-opening patterns.
- [x] Record URL validation, bounds, localization, and no-tests constraints.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep the pinned `rpi-tui::Markdown` output and add a bounded list of explicit Material hyperlinks below messages that contain safe links.
- [x] Permit only parsed HTTP(S) URLs with a host and no embedded credentials; limit link count, destination length, and display label length.
- [x] Localize the links section label in Simplified Chinese, Traditional Chinese, and English.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement bounded CommonMark link extraction and Material hyperlink rendering.
- [x] Update all chat, command, extension, and remote chat renderer call sites.
- [x] Add three-language UI text and pin the direct parser dependency to the existing locked version.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused rustfmt, three-language localization, `git diff --check`, and locked offline macOS host Cargo check.
- [x] Independently review URL validation, link bounds, duplicate links, Markdown link formats, streaming completion, and all call sites.
- [x] Do not run tests unless explicitly requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing Pi integration demand/logger records and this batch's progress log.
- [x] Commit, push under standing authorization, and verify remote/worktree.
- [x] Continue project-wide migration; do not claim complete.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Preserve `rpi-tui::Markdown` as the transcript renderer and show links in a separate row. | The pinned renderer exposes rendered ANSI lines but not semantic link spans; a separate row avoids inferring targets from presentation text. |
| Parse CommonMark link events with pinned `pulldown-cmark` 0.12.2 and open only bounded HTTP(S) destinations without credentials. | This keeps Markdown structure authoritative while limiting content size, link count, URL length, and display-label length. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
