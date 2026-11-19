# Task Plan: Rust Migration Batch 33 - Pi Material Help Commands

Use this file as the durable roadmap for Batch 33 and keep phase markers current.

## Goal

Replace the Pi Material chat's `/help` unavailable notice with a localized help card that lists mapped Material slash commands and the active session's extension, skill, and prompt-template commands. Keep the UI explicit about this being the set exposed in the app.

## Next Step

Finish the demand/logger records, commit and push the reviewed help integration, then continue the next migration slice.

## Current Phase

Phase 5

## Phases

### Phase 1: Requirements & Discovery

- [x] Confirm `/help` and `/?` currently return an unavailable notice.
- [x] Trace the existing command parser, autocomplete, session resources, and Markdown card renderer.
- [x] Preserve the user's full-project Rust migration and Pi integration goals.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Limit the list to actions mapped in the Material app and resources available to the active session.
- [x] Bound dynamic command-name rendering and reuse existing translated descriptions where available.
- [x] Keep help read-only; do not invoke a command or alter a session.
- **Status:** complete

### Phase 3: Implementation

- [x] Build a localized help card for mapped built-ins, extensions, skills, and prompt templates.
- [x] Add `/help` autocomplete and make the help notice informational.
- [x] Keep unsupported Pi CLI commands clearly out of the supported list.
- **Status:** complete

### Phase 4: Verification

- [x] Run focused Rust formatting/localization/static checks and locked offline macOS host Cargo check; do not run tests.
- [x] Review dynamic name handling, command scope, and existing session behavior.
- [x] Separate host compile evidence from GUI/runtime validation.
- **Status:** complete

### Phase 5: Delivery

- [x] Update the existing Pi integration demand/logger records.
- [ ] Commit, push under standing authorization, and verify remote/worktree state.
- [ ] Continue the Rust migration; overall work remains incomplete.
- **Status:** in_progress

## Decisions

| Decision | Rationale |
|----------|-----------|
| Help lists commands mapped by this Material UI plus resources available to the active chat. | The upstream CLI has additional commands that are not yet exposed in the app; help must not imply they are available. |
| Render dynamic command names as bounded code labels without plugin-provided descriptions. | Keep the help card readable and avoid rendering untrusted metadata as Markdown. |
| Reuse existing Material Markdown and localization infrastructure. | Avoid a separate help window or new rendering dependency. |
