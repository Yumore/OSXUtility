# Task Plan: Whole-Project Rust Migration Batch 22

## Objective
Continue the full Rust migration from the verified Batch 21 mainline. Preserve the unified egui + Material UI, Windows/macOS/Linux behavior, zh-CN/zh-TW/en localization, and the feature-parity/reachability gate before removing first-party legacy code.

## Requirements
- Make source-proven user-facing parity changes; audit-only findings do not count as feature migration.
- Do not duplicate behavior already present in the current Rust code.
- Preserve existing authorization, persistence, session, cancellation, and recovery contracts.
- Do not run tests unless explicitly requested. Distinguish targeted formatting, host compilation, target compilation, runtime and UI evidence.
- Keep legacy first-party sources until all referenced behavior has parity and reachability evidence.
- Root owns localization, demand/logger/planning docs, independent review, commits, and authorized push.

## Workstreams
1. pi-rust Material Agent slash command completion: map built-in and resource commands only where exact upstream dispatch semantics and existing Material actions can be preserved.
2. Cleaner Plus Python Settings page: compare against Rust preferences/settings and migrate a missing bounded behavior only when the existing Rust UI supports a faithful integration; otherwise record the broader gap.
3. Android Python CLI parity: compare `scripts/android/run.py` with the Rust CLI and migrate one bounded, source-proven missing behavior.
4. Root integration: three-language strings, independent review, validation, separate feature/docs commits, push, and delivery evidence.

## Phases
### Phase 1: Requirements & Discovery
- [x] Fetch and verify the Batch 21 remote head and clean worktree.
- [x] Confirm the exact upstream behavior and current Rust reachability for each selected slice.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign source-disjoint lanes and keep shared localization/docs with root.
- [x] Retain old sources and do not run tests/builds from parallel lanes.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement bounded source-proven behavior in each lane where safe; keep the Cleaner Settings audit gap documented because it needs a broader navigation design.
- [x] Localize new fixed UI text in the shared three-language catalog.
- [x] Do not add duplicate Pi or settings storage.
- **Status:** complete

### Phase 4: Review & Validation
- [x] Independently review all diffs and affected routes for regressions; reserve unmapped pinned built-ins so they do not fall through to model prompts or same-named resources.
- [x] Run targeted formatting, localization-key checks, and `git diff --check`.
- [x] Run one scoped locked/offline host Cargo check after checking no build is running.
- [x] Record cross-target/runtime/UI limitations.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing demand/logger documents and this plan.
- [ ] Commit reviewed features separately and docs separately.
- [x] Commit reviewed features separately and docs separately.
- [x] Push under standing authorization and verify `HEAD == origin/main` with a clean worktree.
- **Status:** complete

## Decisions
- Batch 21's Windows Registry MRU and macOS quarantine SQLite safety blockers remain open; Batch 22 chooses independent actionable slices.
- Inventory counts are not feature completion percentages.
- Do not delete first-party Python, PowerShell, JS/TS, or upstream source in this batch.
