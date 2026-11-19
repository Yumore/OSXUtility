# Task Plan: Rust Migration Batch 53 - Pi Login Command

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Map pinned pi-rust `/login [provider]` into Material credential settings and the existing OAuth login flow without accepting secrets in the chat composer.

## Next Step

Complete the final review and delivery checks, then commit and push the slice.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Confirm upstream `/login` behavior at the pinned pi-rust revision.
- [x] Locate existing Material API-key and OAuth flows.
- [x] Record the secret-handling boundary and current reserved-command behavior in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define how no-argument, OAuth-provider, and API-provider cases map to Material UI.
- [x] Preserve the upstream provider ID matching behavior where the current UI supports it.
- [x] Document decisions and constraints before code changes.
- **Status:** complete

### Phase 3: Implementation

- [x] Route `/login [provider]` to the secure credential or OAuth UI path.
- [x] Add help, autocomplete, usage, busy, and result messages in all three languages.
- [x] Update the Pi demand and logger records.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run focused Rust 2021 formatting, localization inspection, `git diff --check`, and plan validation.
- [x] Run one locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review argument handling, secret exposure, provider selection, and OAuth behavior.
- **Status:** complete

### Phase 5: Delivery

- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Report the updated migration status and remaining gaps.
- **Status:** complete

## Key Questions

1. Does the Material Settings credential selector support targeting an existing provider ID without exposing or persisting a secret in chat state?
2. Can the current chat client start OAuth for a loaded provider while leaving URL opening and credential submission under user control?

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Never accept raw API keys as `/login` arguments. | Material already has a masked, zeroizing credential entry field; composer text can enter chat draft/history paths. |
| Route known OAuth provider IDs through the existing connect flow and API providers through Material credential settings. | Reuse the existing provider-specific implementations and keep secrets out of slash-command handling. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Documentation patch anchor did not match the Pi demand file's actual last line. | 1 | Read each document tail independently and applied the entry at its verified end. |
| Cargo check reported a new unreachable wildcard in exhaustive slice-argument matching. | 1 | Removed the redundant wildcard; the explicit zero-, one-, and multi-argument patterns cover all input lengths. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
