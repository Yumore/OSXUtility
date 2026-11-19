# Task Plan: Rust Migration Batch 54 - Pi Logout Command

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Map pinned pi-rust `/logout [provider]` into Material's existing saved-credential and OAuth disconnect paths.

## Next Step

Complete delivery checks, then commit and push the reviewed slice.

## Current Phase

Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery

- [x] Confirm upstream `/logout` behavior and pinned source revision.
- [x] Locate Material saved-credential removal and OAuth revoke flows.
- [x] Define provider matching, no-argument, and explicit-confirmation behavior.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Reuse Agent Settings for API credential removal and the existing OAuth revoke confirmation card.
- [x] Keep slash arguments out of notices and model/session content.
- [x] Record scope and limitations before implementation.
- **Status:** complete

### Phase 3: Implementation

- [x] Route `/logout` to credential settings and `/logout <provider>` to the matching removal path.
- [x] Add help, autocomplete, result/empty/busy messages in all three languages.
- [x] Update Pi integration demand and logger records.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run focused Rust 2021 formatting, localization inspection, `git diff --check`, and plan validation.
- [x] Run one locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review credential deletion, OAuth confirmation, and command queue handling.
- **Status:** complete

### Phase 5: Delivery

- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Report current migration progress and remaining gaps.
- **Status:** complete

## Key Questions

1. Does no-argument `/logout` make saved credentials easy to remove without deleting anything by itself?
2. Can provider-specific OAuth logout preserve the current explicit revoke confirmation?

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Bare `/logout` opens the existing credential settings without deleting a credential. | The terminal selector requires an explicit provider selection, and settings already exposes saved credential removal. |
| `/logout <provider-id>` removes a matching saved API credential; connected OAuth providers use the existing confirmation card. | Reuse current deletion and OAuth revoke behavior, with explicit confirmation for remote revocation. |
| Never echo provider command text in status notices. | Avoid replaying arbitrary composer input into UI notices or session content. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Initial source patch used a stale context anchor. | 1 | Split the patch and applied it against inspected current match arms. |
| Documentation patch used an incorrect absolute path. | 1 | Corrected the repository path and applied the intended update. |
| A follow-up settings patch did not match the formatted method body. | 1 | Re-read the current method and applied the change against the exact body. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
