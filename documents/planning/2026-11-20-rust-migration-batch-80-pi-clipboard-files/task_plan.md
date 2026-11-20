# Task Plan: Rust Migration Batch 80 - pi-rust Clipboard File Images

## Goal
Complete pi-rust `app.clipboard.pasteImage` file-list and pasted-image-path behavior in the egui Material composer for macOS and Windows, retaining Linux text-path support and the app's attachment limits.

## Next Step
Continue the project-wide Rust feature-parity audit; clipboard file-list behavior is now mapped in Material.

## Current Phase
Phase 3

## Phases

### Phase 1: Requirements & Discovery
- [x] Trace pinned pi-rust clipboard path, bitmap, and pasted-path precedence.
- [x] Inspect existing app clipboard, attachment validation, platform dependencies, and attachment limits.
- [x] Record platform and parser findings in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a bounded result shape for multiple image files while preserving raw-path text fallback.
- [x] Reuse app image MIME detection, base64 encoding, PNG preview/submission, and attachment caps.
- **Status:** complete

### Phase 3: Implementation
- [x] Read Finder aliases on macOS and CF_HDROP lists on Windows on the existing worker thread.
- [x] Attach pasted paths only when every candidate is a supported image; otherwise preserve clipboard text.
- [x] Enforce path-count, file-size, image-count, per-image, and aggregate limits.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, `git diff --check`, planning validation, and locked offline Cargo check for available macOS target.
- [x] Independently review clipboard resource cleanup, path parsing, fallback text, and cross-platform cfgs; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit only Batch 80 code and documentation.
- [x] Push under existing user authorization and verify remote/worktree state.
- **Status:** complete

Implementation commit: `60da6965` (`feat: support pi clipboard file images`), pushed to `origin/main` and confirmed after a fresh fetch.

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use the already-declared `windows` crate and enable its `Win32_System_DataExchange` feature for CF_HDROP access. | Avoid a new native dependency; `Win32_UI_Shell` is already enabled and the workspace lock already contains the crate. |
| Treat a pasted list atomically for image parsing: attach only when every path resolves to a readable supported image. | Matches pi-rust and prevents silently dropping non-image path text. |
| Bound path count and file bytes before reading; retain the Material 4-image, 5 MiB each, and 16 MiB aggregate caps. | Clipboard contents are external input and native file lists can contain many or large files. |
| When a valid image list exceeds current attachment capacity, preserve the complete source path text and reject the image batch as a whole. | Avoid partial attachment while keeping a user-visible fallback and the existing attachment warning. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| First macOS Cargo check rejected mapping `fn(&Path)` directly over `&PathBuf`. | Wrapped the call in a closure so normal deref coercion applies; the macOS Cargo check then passed. |
| Windows target Cargo check could not find `core`/`std`. | Confirmed the target standard library is absent; compiled the exact `windows` 0.48 clipboard API shape in an offline host probe and recorded the full-target limitation. |
