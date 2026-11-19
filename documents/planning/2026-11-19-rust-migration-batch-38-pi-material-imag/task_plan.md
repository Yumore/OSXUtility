# Task Plan: Rust Migration Batch 38 - Pi Material Image Previews

## Goal
Render bounded image previews in Pi Material local and remote chat transcripts for the same supported image attachments already accepted and persisted by pi-rust.

## Next Step
Commit and push this bounded slice, then continue the project-wide migration without claiming completion.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm that Material currently reports image counts/byte sizes but does not render previews.
- [x] Record supported MIME types, input byte/count caps, source payload formats, and the legacy image-preview expectation.
- [x] Document decode and rendering safety constraints in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Reuse the already declared `image_capture` alias to `image` 0.25.10 and its unified format features; keep the workspace 0.24.9 dependency intact.
- [x] Decode only visible previews through one background worker per transcript, with a bounded queue, strict dimension limits, a bounded best-effort allocation budget, and capped texture cache.
- [x] Show the first decoded frame for GIFs; keep placeholders for unsupported, corrupt, or over-limit remote images.
- **Status:** complete

### Phase 3: Implementation
- [x] Add the bounded background image decoder and Material texture cache.
- [x] Render local attachments and remote assistant image blocks without changing session persistence or streaming behavior.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, static localization, whitespace, and locked offline macOS host compilation checks.
- [x] Independently review decode limits, cache lifetime, visibility/stream behavior, MIME coverage, and memory bounds.
- [x] Do not add or run tests unless explicitly requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing Pi integration demand/logger records and this progress log.
- [x] Commit and push under standing authorization; verify remote and worktree.
- [x] Record that the project-wide migration remains active and this bounded batch is not the overall completion.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse the existing `image_capture` alias to `image` 0.25.10 for previews and embedded app icons. | `app-unified` already depends on the same image package through this alias; adding a second alias in the same package is rejected by Cargo. |
| Keep remote assistant image source data under a 16 MiB total transcript budget and retain it only after assistant completion. | The remote transcript can contain many messages and blocks; a per-image cap alone would not bound retained raw source memory. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Cargo rejected adding a second direct alias to the same `image` package. | Reused existing `image_capture` dependency and kept the workspace `image` 0.24.9 dependency intact. |
| First typed compile found mutable-closure and moved-key ownership issues. | Made the local transcript closure mutable and cloned the small pointer-key metadata before storing both map entries. |
