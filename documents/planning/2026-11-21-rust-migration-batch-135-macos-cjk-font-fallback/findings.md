# Findings & Decisions

## Requirement
Fix garbled/unreadable Chinese text in the macOS GUI of the freshly built Release app.

## Reproduction & Evidence
- The user reported "界面乱码" after Batch 134 fixed the launch crash; no screenshot was supplied.
- `screencapture -x` fails on this host with `could not create image from display`, so visual confirmation was not possible. Diagnosis is static and glyph-level.
- Localization strings are valid UTF-8 Chinese (e.g. `runtimes/app-unified/src/features/platform/language.rs:928` and the rest of the `text()` table). There is no mojibake in source.
- egui 0.33.3 ships four bundled faces: `Hack-Regular.ttf`, `Ubuntu-Light.ttf`, `NotoEmoji-Regular.ttf`, `emoji-icon-font.ttf`. Parsing each with `ab_glyph 0.2.32` gives `glyph_id('中') == 0` for all four, i.e. no CJK coverage.
- `runtimes/app-unified/src/main.rs` `run_application()` -> `UnifiedApp::new(&egui_ctx)` never called `Context::set_fonts`. A repository-wide search found no `set_fonts` in `app-unified`.
- `runtimes/app-ui/src/features/shared/cjk_font.rs` does install fonts, but it is a separate crate that `app-unified` does not depend on, and its `load_system_font()` is Windows-only (`%WINDIR%/Fonts`, `msyh.ttc`, `simhei.ttf`, ...). It cannot help the macOS app.
- Bundled project fonts are unusable: all 16 `runtimes/myFonts/MapleMono/MapleMono-NF-CN-*.ttf` files are 133-byte Git LFS pointers (`version https://git-lfs.github.com/spec/v1`, `size 20649812`), as is `scripts/fetchGithubHosts/upstream/assets/zcool-cryyt.ttf` (132 bytes). No real font bytes exist in the working tree.
- A standalone egui layout check on this host: with egui defaults, `"中文界面测试"` produced 6 glyphs sharing **1** distinct glyph texture (`advance_width 14.4`, tofu); after appending a system CJK face, the same text produced **6 distinct** textures (`advance_width 14.0`).

## Root Cause
The app renders Simplified/Traditional Chinese labels with egui's Latin/emoji-only default faces. Every missing CJK glyph falls back to the single "tofu" box, perceived as garbled text. This is a font-coverage gap, not an encoding bug.

## Decision
- Add `runtimes/app-unified/src/features/platform/cjk_font.rs`, called as the first statement of `UnifiedApp::new()`.
- Discover **system** fonts at runtime (never bundle or require the LFS-managed `myFonts` library). Paths are per-platform `#[cfg]` lists: macOS (7), Windows (6), Linux (5).
- Before use, validate each candidate with `ab_glyph::FontArc::try_from_vec` (the same parser family epaint uses) and require non-zero glyph ids for both `中` and `文`; cap file size at 128 MiB. epaint panics on parse failure in `FontsImpl::new`, so pre-validation is mandatory. An unusable candidate is skipped; if none works, egui defaults are left untouched and startup continues.
- Insert the validated face as `Arc<FontData>` (egui 0.33 `font_data` value type) and append it **last** in every `FontDefinitions::families` entry. Latin text and emoji keep egui's original faces; the CJK face only supplies missing glyphs.
- `app_material::apply_theme_preference()` only calls `set_theme`/`set_visuals`, so it does not overwrite the installed fonts.
- Include a focused `#[cfg(test)]` suite: invalid-data rejection, family ordering, first-frame font parsing, and a glyph-level assertion that Chinese characters get distinct glyph textures when a system font exists.

## Out of Scope
- Do not restore `runtimes/myFonts` LFS objects, add font files to the bundle, or change the Windows-only font settings panel in `app-ui` (that crate is not part of `app-unified`).
- Do not change localization strings, theme, or UI layout.
- The share-card PNG renderer (`cleanup/kudu_history_share_card.rs`) creates its own `FontDefinitions::default()` and uses `Ubuntu-Light` via `ab_glyph`; all of its rendered strings are English, so it needs no CJK font.

## Incidental Fix
`runtimes/app-unified/src/features/packages/linux_search.rs:245` had a pre-existing test-only type error (`Manager::Dpkg/Rpm/Pacman` passed to `search_with`, which now takes `SearchManager`). It blocked `cargo test` compilation for the whole bin target. The test loop now uses `SearchManager::Apt/Dnf/Pacman`, matching the shell stub's three branches. Production code is unchanged.

## Verification Limits
- No screenshot/GUI visual confirmation on this host (`screencapture` unavailable). Evidence is glyph-level: distinct glyph textures and per-glyph advance widths from egui's own layout engine.
- Windows and Linux candidate lists were not built or run on those targets; only the macOS path was exercised.
- No real user interaction, Finder extension, archive-open, notarization, or redistribution checks.
