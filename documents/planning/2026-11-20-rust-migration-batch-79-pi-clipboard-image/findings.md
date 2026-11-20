# Findings & Decisions

## Requirements
- Continue the user's request to migrate the whole project to Rust; this batch targets one pi-rust clipboard interaction.

## Research Findings
- Pinned upstream `app.clipboard.pasteImage` first attaches clipboard file paths or a clipboard bitmap to the next prompt; when no image is present, Ctrl+V preserves clipboard text paste behavior. Upstream also avoids reading a remote SSH host's clipboard for text and has a Windows-specific text-paste fallback.
- Upstream's native defaults are platform-specific: Ctrl+V on macOS/Linux and Ctrl+V plus Alt+V on Windows. Custom `settings.keybindings` follows the same string/array/null/empty-array convention already mapped for other chat shortcuts.
- If the shortcut finds no image, upstream reads clipboard text (except remote SSH text fallback) and pastes it into the composer; Windows also flushes its console paste helper first. Pasted file paths may be converted to attached images or inserted as text.
- The app already exposes screenshot clipboard image loading via `runtimes/app-unified/src/features/screenshots/screenshots.rs` and UI via `screenshots_ui.rs`; the composer stages `ChatAttachment` images under per-file/total size and slot limits. The safe conversion path and platform coverage still need inspection.
- Upstream defaults `app.clipboard.pasteImage` to Ctrl+V on macOS/Linux and Ctrl+V plus Alt+V on Windows. The Material composer already supports four images, 5 MiB per image, and 16 MiB aggregate; screenshot clipboard decoding rejects empty/over-35M-pixel images. `app-unified` directly depends on both `arboard` and `image_capture`, so a background clipboard reader can use existing platform dependencies.
- Screenshot PNG encoding already uses `image_capture::codecs::png::PngEncoder` and RGBA8. The new paste path can encode clipboard pixels off the UI thread and stage the result as an ordinary composer attachment, without submitting the prompt.
- The chat and screenshot panels already use `std::thread` plus `mpsc::Receiver` to read clipboard/capture data off the UI thread. The composer relies on egui for native `Event::Paste` text insertion; the safest initial mapping should observe the configured image shortcut without consuming the native text paste, then attach a returned bitmap asynchronously.
- One parity edge remains under design: upstream custom image shortcuts also read text as fallback when no image exists. Keeping native Ctrl+V text paste is straightforward; preserving text fallback for arbitrary custom key overrides may require an injected `Event::Paste` targeted at the focused composer.
- `ChatKeyBindings` currently consumes matched key events by removing them from `InputState.events`; `PromptEditor` does not handle paste itself, so egui's `Event::Paste` remains the native insertion path. A shortcut handler that owns text fallback must remove the platform paste event on the trigger frame and inject a new paste event only after the background clipboard read confirms there was no image.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Never send a pasted image without explicit user prompt submission | Clipboard paste should only stage an attachment in the Material composer. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Pinned upstream: <https://github.com/bigfish1913/pi-rust>, Cargo.lock revision `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT; license/notice recorded by the integration demand).
## Upstream behavior

- Pinned pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` binds `app.clipboard.pasteImage` to Ctrl+V on non-Windows, and Ctrl+V plus Alt+V on Windows.
- Bitmap paste queues an image for the next prompt. If no bitmap exists, the TUI falls back to clipboard text except in a non-Windows SSH session. Pasted text is also checked for image file paths before insertion.
- macOS Finder and Windows Explorer copied-file lists use native clipboard APIs, then image files are attached; non-image paths remain text.
- Image dimensions are capped by upstream at 16,384 per side. The Material chat has stricter attachment count and encoded-byte caps that must be honored.

## Existing app integration points

- `AgentChatPanel` already stores image attachments, enforces 4 images / 5 MiB each / 16 MiB total, and has a picker path that previews and submits them.
- `ChatKeyBindings` loads configurable app bindings and removes consumed key events before editor input. The new key must be localized in `/hotkeys` output.
- The app directly depends on `arboard` and `image_capture`; screenshot code already demonstrates clipboard access and PNG encoding. Clipboard reads that may block should run off the UI thread.
- Full Finder/Explorer clipboard file-list parity needs native APIs beyond the bitmap reader; this remains a separate part of the integration unless existing platform abstraction provides it.

## Batch implementation decisions

- Reused `screenshots::load_clipboard_image()` for the existing nonblocking-worker clipboard read and dimension/pixel validation, then encoded the RGBA frame as PNG and enforced the chat's encoded-byte and aggregate attachment limits.
- On a configured paste-image shortcut, captured egui's paste text before it reaches the editor. If no bitmap is found, clipboard text is inserted at the current editor selection; the chat cannot send or queue until the asynchronous result arrives.
- The shortcut only intercepts paste in an image-capable model with the composer focused and blocking overlays closed. Unsupported models keep native text paste behavior. Existing select/cycle/thinking handlers run first and win conflicts when their own eligibility conditions are met.
- Finder aliases and Explorer CF_HDROP formats, plus text containing image paths, are not supported yet. No claim of complete clipboard parity is made.

## Validation and review

- Focused Rust 2021 `rustfmt`, `git diff --check`, planning validator, and locked offline macOS host `cargo check --jobs 6 --target x86_64-apple-darwin -p app-unified --bin osxutility-unified` passed.
- The Cargo check retained pre-existing Android/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility warning. Tests, GUI/runtime interaction, and Windows/Linux target or runtime validation were not performed.
- Independent review checked override semantics, platform defaults, event consumption and text fallback, editor selection, attachment caps, unsupported model behavior, streamed responses, and session changes. No issue was found in the implemented scope.
