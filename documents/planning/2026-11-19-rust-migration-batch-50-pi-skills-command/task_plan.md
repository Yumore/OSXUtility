# Task Plan: Rust Migration Batch 50 - Pi Skills Command

## Goal

Map pinned pi-rust `/skills` into the existing egui Material Agent: open the current session's skill resource list with no argument and invoke an exact current-session skill with optional instructions when named.

## Current Phase

Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Inspect the pinned upstream `/skills` contract and existing Material resource/invocation paths.
- [x] Confirm exact-name matching, argument handling, and busy-session behavior.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Record the scoped feature slice and verification limits.
- [x] Keep the implementation within the current Agent chat command pipeline and localization table.
- **Status:** complete

### Phase 3: Implementation
- [x] Map bare `/skills` to the existing skill resource disclosure.
- [x] Map `/skills <name> [instructions]` to the existing native skill invocation and report unknown names in all three languages.
- [x] Add the built-in to Material help and autocomplete.
- [x] Update demand and logger records.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust 2021 formatting, localization-key checks, `git diff --check`, and planning validation.
- [x] Run one locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review invocation guards and exact resource lookup.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Complete the plan and report remaining migration gaps.
- **Status:** complete

## Decisions

| Decision | Rationale |
|----------|-----------|
| Bare `/skills` opens the existing context/resource section. | It displays the same current-session skill registry and invokes entries through the existing Material workflow. |
| Named invocation resolves exact skill names from the current session's loaded resources. | This matches the pinned pi-rust behavior and avoids inventing aliases or trusting user-supplied instructions as a resource name. |
| Reuse `ChatSlashCommand::Skill` dispatch and its existing turn guard. | Keeps skill execution on the existing approved provider path. |
