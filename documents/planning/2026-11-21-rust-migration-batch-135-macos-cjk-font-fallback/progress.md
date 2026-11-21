# Progress

## Current Status
- **Phase:** 5 - Delivered
- **Started:** 2026-11-21

## Actions Taken
- Diagnosed the Chinese "garbled text" as missing CJK glyphs in egui's default faces, not an encoding problem.
- Added `runtimes/app-unified/src/features/platform/cjk_font.rs` with per-platform system-font discovery and `ab_glyph` validation.
- Wired `install_cjk_fallback()` into `UnifiedApp::new()`; kept egui's Latin/emoji faces first.
- Added focused unit tests and repaired a pre-existing test-only type error that blocked the bin test target.
- Rebuilt Release with LTO, repackaged the app, and replaced the installed app.
- Created this batch's findings, plan, logger, and master-ledger records.

## Validation Results
| Check | Result |
|-------|--------|
| Localization strings | Valid UTF-8 Chinese; no mojibake. |
| egui 0.33.3 bundled faces | `glyph_id('中') == 0` for all 4 faces (Hack, Ubuntu-Light, NotoEmoji, emoji-icon). |
| `app-unified` font setup | No `set_fonts` call before this change; `app-ui` cjk_font is Windows-only and unused. |
| Bundled `myFonts` | All 16 TTFs are 133-byte Git LFS pointers; unusable. |
| egui layout, before | `"中文界面测试"`: 6 glyphs, 1 distinct texture (tofu), advance 14.4. |
| egui layout, after | Same text: 6 distinct glyph textures, advance 14.0. |
| Focused rustfmt / `git diff --check` | Pass. |
| Locked offline `cargo check` | Pass (existing dead-code and `block 0.1.6` warnings). |
| Locked offline `cargo test --no-run` | Pass after fixing the pre-existing `linux_search.rs:245` test-only type error. |
| Focused font unit tests | 5 passed, 0 failed (includes a real-frame glyph-level assertion). |
| Debug / Release / dist `.app` / installed `.app` 12s launch | All exit 124 (alive), zero panics. |
| `codesign --verify --strict` (dist + installed) | Pass. |
| Packaged `.app` | 139 MiB, x86_64, version 0.1.0, ad-hoc signed. |

## Delivery
- Rebuilt Release with locked offline LTO (25m 41s) and repackaged `dist/OSXUtility-Unified.app`. The previous dist bundle was moved to `outputs/OSXUtility.dist-pre-cjk-20261121.app` because the packager refuses to overwrite an existing output.
- The previously installed app was backed up to `outputs/OSXUtility.pre-cjk-20261121.app`; the fixed app is installed at `/Applications/OSXUtility.app` (main binary SHA changed from `8fa1e408…` to `b6e22f88…`).
- Delivered as `e2db653b` (`fix(ui): install system CJK fallback font for Chinese text`) and pushed to `origin/main`; local `HEAD` and `origin/main` match. The pre-existing `.DS_Store` modification remains unstaged.
