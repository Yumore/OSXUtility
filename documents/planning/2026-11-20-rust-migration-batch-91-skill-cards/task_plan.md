# Task Plan: Rust migration Batch 91 skill invocation cards

## Goal
Give `read` calls targeting a `SKILL.md` file the pi-rust skill-card behavior in the Rust Material chat UI.

## Next Step
Commit the focused implementation and planning record, push it to `origin/main`, and verify the remote tip.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Identify the pinned upstream skill-card behavior and path matching
- [x] Preserve the Material card and existing per-session expansion setting
- [x] Keep ordinary file reads on the existing tool-card path
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Add a bounded, case-insensitive `SKILL.md` path classifier
- [x] Mark skill read results as Markdown and avoid showing raw args/path in the collapsed card
- **Status:** complete

### Phase 3: Implementation
- [x] Carry the skill name in live and historical chat tool executions
- [x] Render a localized skill title and expanded Markdown content
- [x] Add Simplified Chinese, Traditional Chinese, and English strings
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and macOS host compile checks
- [x] Independently review path edge cases and ordinary read regression
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit and push the focused implementation and planning record
- [ ] Verify local and remote branch tips
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Classify only `read` calls whose final path segment is `SKILL.md`, ignoring case and normalizing Windows separators. | Mirrors the pinned pi-rust helper without changing ordinary `read` cards. |
| Reuse the existing Material card and global per-session expansion preference. | Preserves the app's Material design and current interaction model. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
