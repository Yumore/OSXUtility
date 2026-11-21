# 2026-11-21 macOS CJK font fallback

## Symptom
After Batch 134 fixed the launch crash, the app's Chinese UI text appeared garbled/unreadable. `screencapture -x` failed on this host (`could not create image from display`), so diagnosis was glyph-level rather than visual.

## Root Cause
`app-unified` renders Simplified/Traditional Chinese labels from `features/platform/language.rs` using egui 0.33.3's bundled default faces. All four bundled faces (`Hack-Regular.ttf`, `Ubuntu-Light.ttf`, `NotoEmoji-Regular.ttf`, `emoji-icon-font.ttf`) return `glyph_id('中') == 0`, so every CJK character falls back to the single tofu box. `main.rs` never called `Context::set_fonts`. The only font installer in the repo (`app-ui/src/features/shared/cjk_font.rs`) is Windows-only (`%WINDIR%/Fonts`, `msyh.ttc`, ...) and `app-unified` does not depend on that crate. The project's `runtimes/myFonts/MapleMono/*.ttf` files are 133-byte Git LFS pointers, so they cannot supply glyphs either.

## Fix
- New `runtimes/app-unified/src/features/platform/cjk_font.rs`: discover system CJK fonts at runtime per platform (macOS 7, Windows 6, Linux 5 candidates), validate each with `ab_glyph::FontArc::try_from_vec` plus non-zero glyph ids for `中` and `文`, cap size at 128 MiB, then insert the first usable one and append it as the last fallback in every `FontDefinitions` family. No usable font => leave egui defaults untouched, no panic.
- `UnifiedApp::new()` calls `cjk_font::install_cjk_fallback(context)` before any UI state is built. `app_material::apply_theme_preference()` only sets theme/visuals and does not overwrite fonts.
- The share-card PNG renderer (`cleanup/kudu_history_share_card.rs`) was reviewed and left unchanged: all of its text is English, so `Ubuntu-Light` is sufficient there.
- Incidental: `packages/linux_search.rs:245` had a pre-existing test-only type error (`Manager` vs `SearchManager`) that blocked `cargo test` for the whole bin; the test loop now uses `SearchManager::Apt/Dnf/Pacman`, matching its shell stub. No production code changed.

## Verification
- A standalone egui program using the same `FontDefinitions` change produced 6 distinct glyph textures for `"中文界面测试"` (advance 14.0), versus 1 shared tofu texture (advance 14.4) with egui defaults.
- Focused rustfmt, `git diff --check`, locked offline `cargo check`, locked offline `cargo test --no-run`, focused font unit tests, and a 12-second debug binary launch (exit 124, zero panics) all passed.
- Release rebuild, packaging, and `/Applications` replacement are recorded in the batch progress file.

## Limits
No GUI screenshot was possible on this host; no Windows/Linux target builds, GUI interaction, Finder extension, archive-open, notarization, or redistribution checks. The packager's 72 missing Cargo license warnings (`LOCAL PREVIEW ONLY`) remain.
