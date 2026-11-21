# Task Plan

## Goal
Restore readable Chinese text in the macOS app by installing a validated system CJK fallback font into egui's font families, without bundling fonts or changing localization.

## Current Phase
Phase 5 - Delivered

## Phases

### Phase 1: Diagnosis
- [x] Rule out mojibake in localization strings.
- [x] Prove egui 0.33.3 bundled faces have no CJK glyphs (`glyph_id('中') == 0` for all four).
- [x] Prove `app-unified` never calls `set_fonts`; `app-ui`'s cjk_font is Windows-only and unused by this crate.
- [x] Confirm bundled `myFonts` TTFs are Git LFS pointers, not real fonts.
- [x] Confirm the theme initializer does not overwrite fonts.
- **Status:** complete

### Phase 2: Design
- [x] Runtime system-font discovery, per-platform candidate lists.
- [x] Validate with `ab_glyph::FontArc` before `set_fonts` (epaint panics on parse failure).
- [x] Append as the last fallback in every family; keep Latin/emoji faces first.
- [x] Safe no-op when no font is usable.
- **Status:** complete

### Phase 3: Implementation
- [x] Add `features/platform/cjk_font.rs` and declare it in `main.rs`.
- [x] Call `cjk_font::install_cjk_fallback(context)` as the first statement of `UnifiedApp::new()`.
- [x] Add focused unit tests including a real-frame glyph-level assertion.
- [x] Fix the pre-existing test-only type error in `linux_search.rs:245` so the bin test target compiles.
- **Status:** complete

### Phase 4: Verification
- [x] Focused Rust 2021 rustfmt check and `git diff --check`.
- [x] `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`.
- [x] `cargo test --locked --offline --jobs 6 -p app-unified --bin osxutility-unified --no-run`.
- [x] Focused font unit tests (5 passed).
- [x] Debug binary 12s terminal launch: exit 124, zero panics.
- [x] Standalone egui layout check: 1 shared tofu texture -> 6 distinct CJK glyph textures.
- [x] Release LTO rebuild (25m 41s).
- [x] Release, packaged `.app`, and installed `.app` 12s launch verification: exit 124, zero panics; `codesign --verify --strict` passed on both bundles.
- **Status:** complete

### Phase 5: Delivery
- [x] Repackage `dist/OSXUtility-Unified.app` and replace `/Applications/OSXUtility.app` (old dist and installed bundles backed up under `outputs/`).
- [x] Update the master migration ledger, batch records, and workspace daily log.
- [x] Commit and push only this batch's files; leave the pre-existing `.DS_Store` modification untouched.
- **Status:** complete

## Next Step
None. Batch delivered.
