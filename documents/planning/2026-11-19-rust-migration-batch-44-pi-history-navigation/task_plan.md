# Task Plan: Rust Migration Batch 44 - Pi History Navigation

## Goal
Map pi-rust `/history [older|newer|latest]` into Material transcript navigation using the already-loaded current-branch messages, without replacing messages, changing the branch, or discarding active transcript content.

## Current Phase
Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm upstream history directions and current Material transcript loading/rendering behavior.
- [x] Identify safe egui scroll state APIs and running-turn/attachment command routing.
- [x] Find the existing demand/logger entries to update.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep history navigation as a transcript scroll action, separate from `/tree` branch navigation.
- [x] Preserve all loaded messages and only move the transcript viewport.
- [x] Keep attachment-bearing and active-run message data intact.
- **Status:** complete

### Phase 3: Implementation
- [x] Parse `/history`, `/history older`, `/history newer`, and `/history latest`; localize invalid usage.
- [x] Move the transcript by one viewport for older/newer and to the bottom for latest.
- [x] Add help/autocomplete and three-language descriptions.
- **Status:** complete

### Phase 4: Verification & Review
- [x] Run focused formatting, localization/static checks, `git diff --check`, and planning validation.
- [x] Check for an existing Cargo task before a locked offline macOS host check.
- [x] Independently review viewport state, active-run streaming, tree/session navigation, and attachment paths; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing cross-platform and pi-rust demand/log records.
- [x] Create one issue-specific commit after review and push under standing user authorization.
- [x] Verify local/remote state and complete this plan.
- **Status:** complete

## Decisions
| Decision | Rationale |
|----------|-----------|
| Map `/history older|newer` to one transcript viewport and `/history latest` to the bottom. | Material already displays the full current branch in one scrollable transcript, so page-sized viewport navigation preserves the content while matching the upstream browsing intent. |
| Do not load or mutate branch entries for this command. | `/tree` owns branch changes; history navigation should not change stored messages or branch position. |
| Keep the navigation command local even during a run; only adjust ScrollArea state. | Scrolling does not alter the prompt, active stream, attachments, or saved transcript. |
