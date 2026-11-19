# Task Plan: Rust Migration Batch 51 - Pi Theme Command

## Goal

Map pinned pi-rust `/theme` to the app's user-requested Material theme preferences: open a selector without an argument or apply `system`, `light`, or `dark` directly.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Inspect pinned upstream theme command and the app's current theme preference lifecycle.
- [x] Confirm command routing reaches persisted global preferences safely.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Scope the mapping to the required System/Light/Dark Material themes.
- [x] Record that pi-rust-specific monochrome and custom terminal palettes do not map to the unified Material theme.
- **Status:** complete

### Phase 3: Implementation
- [x] Add `/theme [system|light|dark]` to parsing, help, and autocomplete.
- [x] Apply direct choices to persisted preferences and provide a Material selector for bare `/theme`.
- [x] Report unknown values in all three supported languages.
- [x] Update demand and logger records.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust 2021 formatting, localization checks, `git diff --check`, and plan validation.
- [x] Run one locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review preference persistence, theme update propagation, and command routing.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Complete the plan and report remaining Pi/Kudu/legacy migration gaps.
- **Status:** complete

## Decisions

| Decision | Rationale |
|----------|-----------|
| Use the global Material preference choices `system`, `light`, and `dark`. | These are the three theme modes explicitly required for the unified app. |
| Bare `/theme` opens an egui selector; direct values set the same preference. | This preserves the upstream command's selector/direct-choice shape while using the app's persisted theme source of truth. |
| Do not add pi-rust terminal-only monochrome/custom palettes. | They do not correspond to the unified Material theme modes. |
