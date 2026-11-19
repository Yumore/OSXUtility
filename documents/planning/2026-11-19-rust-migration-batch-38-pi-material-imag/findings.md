# Findings & Decisions

## Requirements
- Display image attachments in the Rust Material local and remote chat transcript; the current UI only reports attachment count or byte size.
- Preserve the existing supported image set (PNG, JPEG, GIF, WebP, BMP), attachment persistence, and user-visible safety limits.
- Do not log image bytes or decode arbitrarily large/dimensioned images; keep UI responsive and bound retained texture memory.
- Keep new labels in Simplified Chinese, Traditional Chinese, and English.
- Do not add or run tests unless explicitly requested; focused static checks and Cargo compilation are permitted.

## Research Findings
- The existing Pi integration demand says local transcript messages display only image counts and no thumbnails; remote assistant image blocks are currently reduced to byte counts.
- The pinned `rpi-tui::AssistantMessage` renders non-empty assistant image blocks with its inline `Image` component, so text-only Material placeholders omit a visible upstream capability.
- The remote transcript retains at most 16 MiB of image source bytes across all assistant entries; image blocks observed during streaming are represented by byte counts only and final image bytes are retained only after the assistant turn completes.
- User attachments are stored as `rpi_ai::types::ImageContent` with MIME type and base64 data. Existing composer validation accepts up to four images, 5 MiB each and 16 MiB total, and recognizes PNG, JPEG, GIF, WebP, and BMP.
- The workspace `image` crate is pinned to 0.24.9 with only the PNG decoder enabled; `image::io::Reader` offers explicit decode limits. No existing egui image loader or shared agent image-preview cache was found.
- Remote transcript conversion receives assistant image bytes but currently stores only their length in `RemoteContentBlock::Image`; the pinned TUI defines these blocks as raw image bytes.
- `ImageContent.data` is a base64 string backed by `Arc<str>` and includes its MIME type. Local previews therefore require bounded base64 decoding before the image decoder runs.
- The image decoder's `Reader::limits` supports strict width/height caps plus a bounded allocation budget; decoding can run in a single bounded background worker while egui retains only scaled thumbnails.
- `image` 0.25.10 is already a direct `app-unified` dependency under the existing `image_capture` alias and is locked through pinned `rpi-tools`, with BMP/GIF/JPEG/PNG/WebP features active. Reuse this alias for previews and its existing embedded-image consumers; the workspace `image` 0.24.9 dependency remains unchanged for other consumers.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a dedicated Material preview module that accepts either local base64 payloads or raw remote image bytes. | Both transcript routes then share the same decoder limits, placeholder behavior, and texture cache. |
| Decode only visible images on a single bounded background worker per transcript, cap per-image and total remote source bytes plus dimensions, set a bounded best-effort allocation budget, scale to at most 512×384, and retain at most 16 textures. | Prevents large transcripts or decompression-heavy images from causing unbounded work or GPU memory retention on the UI thread. |
| Display the first frame for animated formats; use a localized fallback for invalid, unsupported, or oversized remote images. | Provides a static preview without introducing animation timers or unbounded frame decoding. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The workspace's `image` dependency is older and enables PNG only. | Reuse the already declared `image_capture` alias to the locked 0.25.10 package, whose decoder features are unified with pi-rust. |

## Resources
- `documents/demands/2026-11-15-pi-rust-full-integration.md` (current image support and missing-preview gap).
- `documents/loggers/2026-11-15-pi-rust-integration.md` (image attachment limits and current transcript behavior).
- Pinned pi-rust `rpi-ai::types::ImageContent` at commit `668d7d7b570954715f7781bf22e005ad83d51b2e`.
