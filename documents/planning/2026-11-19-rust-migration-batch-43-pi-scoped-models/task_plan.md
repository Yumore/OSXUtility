# Task Plan: Rust Migration Batch 43 - Pi Scoped Models

## Goal
Map pi-rust `/scoped-models` and Ctrl+P model cycling into the existing egui + Material agent chat, persist the configured scope through pi-rust settings, and preserve active-session and model-catalog boundaries.

## Current Phase
Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned pi-rust selector, persistence, filtering, and cycle behavior.
- [x] Map existing Material model/session APIs and safe keyboard focus conditions.
- [x] Identify localization and existing demand/logger entries to update.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep the selector state in a dedicated Material component.
- [x] Reuse pi-rust `scoped_models` settings and existing chat model switching API.
- [x] Preserve attachments and active-turn restrictions.
- **Status:** complete

### Phase 3: Implementation
- [x] Add `/scoped-models` selection, save, cancel, and clear-scope behavior.
- [x] Add focused Ctrl+P cycling over scoped models with active-model fallback and wraparound.
- [x] Add autocomplete/help and Simplified Chinese, Traditional Chinese, and English messages.
- **Status:** complete

### Phase 4: Verification & Review
- [x] Run focused formatting, localization/static checks, `git diff --check`, and planning validation.
- [x] Check for an existing Cargo task before running the locked offline macOS host check.
- [x] Independently review changed hunks and do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing pi-rust demand and logger.
- [ ] Create one issue-specific commit after review and push under standing user authorization.
- [ ] Verify local/remote state and update this plan.
- **Status:** in_progress

## Decisions
| Decision | Rationale |
|----------|-----------|
| Persist through pi-rust `settings.scoped_models`; an empty selection maps to `None`. | Matches pinned upstream behavior and preserves compatibility with existing `settings.json`. |
| Handle Ctrl+P only while the composer is focused and the chat can switch models. | Avoid stealing shortcuts from other UI fields or changing an in-flight request. |
| Keep the active model available during cycling even when it is outside a non-empty scope. | Matches upstream cycle behavior and avoids a cycle dead-end after manual model selection. |
