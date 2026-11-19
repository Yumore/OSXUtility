# Findings & Decisions

## Requirements
- Continue the requested Rust migration and Pi Material integration in the existing egui + Material chat UI.
- Preserve the pinned pi-rust renderer's text, themes, wrapping, and Markdown formatting. A click must be an explicit user action.
- Only open validated HTTP(S) destinations; reject custom schemes, missing hosts, embedded usernames/passwords, and oversized values.
- Localize new UI text in Simplified Chinese, Traditional Chinese, and English.
- AGENTS.md prohibits adding/running tests unless explicitly requested. Focused formatting/static checks and Cargo compilation are allowed.

## Research Findings
- The pinned upstream is `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e`, Cargo version 0.24.0, MIT; the repository's existing demand document records the MIT/NOTICE and pin.
- `runtimes/app-unified/src/features/agent/markdown_view.rs` holds the original Markdown source and renders it with pinned `rpi-tui::Markdown`. The renderer returns ANSI-styled terminal lines; the UI currently places each rendered line in a plain `egui::Label`.
- The pinned `rpi-tui::Markdown` renderer handles `pulldown-cmark` Link events by drawing the label and, for non-autolinks, appending ` (URL)`. It does not return semantic link spans, so inline hit targets are not available through the public renderer API.
- `Cargo.lock` already pins `pulldown-cmark` 0.12.2 through rpi-tui. If the app parses link events directly, make this already-locked parser a direct workspace dependency rather than infer links with a regex.
- `app-unified` already depends on `url`; other UI code uses `ui.hyperlink_to` or `context.open_url` for explicit browser navigation.
- The existing Pi integration demand identifies this exact gap: Markdown links show text and URL but do not activate on click.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Preserve upstream-rendered message text and add a compact, localized row of clickable links for the parsed destinations. | The pinned renderer does not expose link spans; this avoids reimplementing Markdown formatting or unreliable ANSI/line matching. |
| Parse links with pulldown-cmark and allow only HTTP(S) URLs without credentials. | Uses CommonMark event structure and prevents unsafe custom URL schemes from being opened from model/extension-provided Markdown. |
| Bound links per message, raw URL length, and visible label length; retain first-seen order and deduplicate by normalized URL. | Keeps untrusted message content from producing unbounded widgets while preserving useful destinations. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Pinned TUI renderer exposes formatted terminal lines rather than semantic link spans. | Keep its rendering intact and add separate Material hyperlink widgets from parsed source events. |

## Resources
- `documents/demands/2026-11-15-pi-rust-full-integration.md` (existing Pi integration contract and open Markdown-link gap).
- `documents/loggers/2026-11-15-pi-rust-integration.md` (current Material Markdown renderer behavior).
- `/Users/nathaniel/.cargo/git/checkouts/pi-rust-ba8012a5f17fe953/668d7d7/crates/rpi-tui/src/markdown.rs` (pinned MIT renderer implementation).
- `Cargo.lock` (`pulldown-cmark` 0.12.2, already locked).
