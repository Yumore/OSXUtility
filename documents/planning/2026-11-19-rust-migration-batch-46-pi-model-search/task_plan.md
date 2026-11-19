# Task Plan: Rust Migration Batch 46 - Pi Model Search

## Goal
Match pinned pi-rust `/model` behavior by providing a searchable Material model selector and prefilling unmatched or ambiguous model queries, while keeping exact unique model-id switches session-scoped.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned selector search fields, query prefill behavior, and current model routing.
- [x] Identify a Material search control that preserves existing model-switch flow and keyboard focus.
- [x] Identify existing Pi demand/logger records to update.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep unique exact model ID/provider-ID matches as immediate session-scoped switches.
- [x] Open the searchable selector for unmatched or ambiguous queries with the typed query prefilled.
- [x] Search model name, provider, and ID without changing the persisted default.
- **Status:** complete

### Phase 3: Implementation
- [x] Add searchable selector state and localized search/no-result text.
- [x] Wire `/model` and the existing toolbar selector to the searchable popup.
- [x] Update help/autocomplete description and existing migration records.
- **Status:** complete

### Phase 4: Verification & Review
- [x] Run focused formatting, localization/static checks, `git diff --check`, and planning validation.
- [x] Run a locked offline macOS host Cargo check after checking for existing Cargo jobs.
- [x] Independently review direct-switch ambiguity, query prefill, filtering, popup lifecycle, and default-model persistence; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing Pi demand/log records.
- [x] Create one issue-specific commit after review and push under standing user authorization.
- [x] Verify local/remote state and complete this plan.
- **Status:** complete

## Decisions
| Decision | Rationale |
|----------|-----------|
| Keep exact unique ID matches immediate and use search for unmatched or ambiguous queries. | This preserves Material's fast command behavior while matching pi-rust's query-prefilled selector fallback. |
| Filter only the current authenticated session catalog by model name, provider, or ID. | The selector must not widen the catalog or change default-model settings. |
