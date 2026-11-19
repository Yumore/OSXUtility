# Task Plan: Rust Migration Batch 47 - Pi Provider Removal Target

## Goal

Match the Material adaptation of Pi provider removal by carrying `/provider remove <id>` into Provider Settings with the requested configured provider selected, while preserving the visible confirmation and preventing an unresolved target from selecting a different provider.

## Next Step

Run focused static checks, audit the new three-language message, then perform one locked offline macOS host check after confirming no Cargo task is already running.

## Current Phase

Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the pinned pi-rust provider command and Material behavior.
- [x] Identify the existing settings confirmation and provider-loading lifecycle.
- [x] Record unresolved targets and user-safety requirements.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Carry a remove target from chat command to the settings panel.
- [x] Defer selection until configured providers are loaded.
- [x] Preserve the existing explicit confirmation; never fall back to another provider on an unresolved target.
- **Status:** complete

### Phase 3: Implementation
- [x] Add target handoff and settings selection behavior.
- [x] Add localized feedback for an unavailable or ambiguous configured provider.
- [x] Update the Pi demand and migration logger.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and static localization/diff checks.
- [x] Check for existing Cargo work before one locked offline macOS app check.
- [x] Independently review routing, matching, unresolved targets, and confirmation behavior; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the reviewed issue as one local commit.
- [ ] Push under the user's standing authorization and verify remote state.
- [ ] Complete this plan and summarize current migration status and validation limits.
- **Status:** in_progress

## Key Questions

1. Does an unresolved target leave the provider settings page in a safe non-removal state? It must not select a different configured provider.

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Match exact provider IDs first, then a unique case-insensitive match. | Provider identity is the configured ID; user casing should not block selection. |
| Do not implement removal directly from the slash command. | The Material UI already has an explicit review and confirmation flow. |
| Leave unresolved or ambiguous targets unselected and show localized feedback. | Avoid silently targeting the first provider in the list. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Planning initializer and resolver default to `.planning/`, which conflicts with repository instructions. | 1 | Copied the skill's shipped templates directly into the required `documents/planning/` path and validated the explicit plan file. |
| Calling the validator with `--help` fell through to default resolution, which uses GNU-style `dirname --` unsupported by macOS BSD dirname. | 1 | Retried with the explicit task plan path; validation passed. |

## Notes

- Overall Rust migration remains an ongoing goal; this batch closes only one Pi command handoff gap.
