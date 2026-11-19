# Task Plan: Rust Migration Batch 41 - Pi Material Tools

## Goal
Map pinned pi-rust `/tools` behavior into the existing egui + Material chat so users can inspect and toggle built-in tools for the active session without changing global defaults or bypassing approvals.

## Next Step
Continue with the next uncompleted Rust migration and pi-rust parity gap.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent: continue the full Rust migration and close the next verified pi-rust Material command gap.
- [x] Identify constraints: three-language Material UI, session-scoped tool selection, preserve approval checks and extension tools, do not run tests, retain legacy/upstream sources.
- [x] Document the Batch 15 localization correction and pinned upstream `/tools` behavior in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Trace chat command/event routing and tool wrapper/session capabilities.
- [x] Verify app-created sessions do not seal exact resources and expose all registered tools through `harness.get_tools()`.
- [x] Define the selector interaction, state synchronization, and error/empty states.
- [x] Record the implementation approach; update demand/log after implementation.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement `/tools` parsing, help/autocomplete, session state access, and Material UI.
- [x] Add Simplified Chinese, Traditional Chinese, and English strings.
- [x] Preserve extension tools and existing approval behavior.
- [x] Route a pure `/tools` command from the active-turn queue controls without consuming attached files.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, localization/static audits, `git diff --check`, and plan validation.
- [x] Check that no build is already active, then run the locked offline macOS host Cargo check.
- [x] Independently review the diff; do not add or run tests unless explicitly requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing demand and logger plus this planning record.
- [x] Commit only Batch 41 changes and push under standing authorization.
- [x] Verify remote/worktree state; keep the full migration goal active.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Batch 15 localization repair is already present and pushed; do not repeat it. | Current source and the completed Batch 15/21 records confirm `download_organizer_no_download_roots` is used with all three translations. |
| The selector exposes the five pinned pi-rust CLI built-ins only: `read`, `bash`, `edit`, `write`, and `docs`. | `BUILTIN_TOOL_NAMES` in the pinned `rpi-cli/src/session.rs` defines this exact set; other app and extension tool names must remain untouched. |
| Use `AgentLane::{get_active_tools,set_active_tools}` through the existing worker channel. | The pinned harness API provides live session-level mutation without rebuilding tool definitions or removing approval wrappers. |
| Load registered and active names; edit only the five built-ins and submit the complete active list. | `harness.get_tools()` exposes the full registry, including app and extension tools; an empty active list can be expanded safely to all registered names. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial plan edit used a template context different from the generated task file; no files changed. | Read the initialized file and reapply against its actual structure. |
