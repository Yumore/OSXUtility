# Findings: Batch 80 pi-rust Clipboard File Images

## Upstream contract

- Pinned pi-rust revision: `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT).
- `app.clipboard.pasteImage` reads native copied-file lists before bitmaps: macOS Finder aliases use `osascript`; Windows Explorer uses CF_HDROP. The list is joined with newlines and passed through image-path parsing.
- Pasted path text supports one path, quoted multiple paths, escaped whitespace, and newline-separated paths. It becomes attachments only when every candidate is a readable supported image; otherwise the original path text remains in the editor.
- Linux has no native file-list reader in this upstream path; clipboard text can still contain image file paths.

## Existing app constraints

- Batch 79 added `clipboard_paste.rs` and currently returns at most one image attachment. Batch 80 must adapt this result to multiple images without breaking ordinary-text fallback.
- `AgentChatPanel` permits 4 image attachments, 5 MiB encoded per image, and 16 MiB aggregate. The picker uses `app_agent::tools::detect_supported_image_mime_type` and `encode_base64`.
- `app-unified` already declares the workspace `windows` crate. Its feature list enables `Win32_UI_Shell`, but not `Win32_System_DataExchange`; enabling that existing feature is enough for OpenClipboard/GetClipboardData/CloseClipboard.
- All clipboard reads already run on a worker. Native clipboard access and file reads must stay there, and Windows must close the clipboard on every path after a successful open.

## Implementation notes

- Bound native list entries and reject overlarge files using metadata before reading. Convert accepted files to the existing `ChatAttachment` shape and apply current attachment count/byte limits when the result returns to the UI thread.
- Preserve the complete textual path list when one or more paths are not images, or when path parsing fails. Prefer the native file-list text or clipboard text returned by the worker; use egui-captured text only when the worker could not read text.
- The macOS command should invoke `/usr/bin/osascript` with a constant script and cap its output before parsing. Windows path decoding must preserve UTF-16 paths and avoid freeing clipboard-owned HDROP memory.

## Implementation and review

- Native path lists are capped at 64 entries; macOS output is capped at 256 KiB; Windows paths are capped at 32,768 UTF-16 units. Text path parsing is capped at four image candidates and 32 KiB per path.
- Path files are metadata-checked and read through a 5 MiB-limited reader. Existing picker and clipboard attachment paths now share this validation and MIME/base64 conversion. A complete batch is staged only if it fits the existing 4-image and 16 MiB aggregate caps; overflow preserves path text and raises the existing attachment warning.
- Windows clipboard access always closes after a successful `OpenClipboard`, and does not free the clipboard-owned HDROP handle. API signatures compiled using the locked `windows` 0.48 crate on the host. Full Windows target compilation remains unverified because the target standard library is absent.
- The locked offline macOS host Cargo check passed. Linux target compilation, runtime clipboard behavior, GUI interaction, and tests were not run.

## Validation

- To be recorded after implementation. Windows runtime behavior cannot be established from a macOS host check alone.
