# Task Plan: Rust migration Batch 87 pi tool output expansion

## Goal
Preserve pi-rust tool results in chat history and render them in the Rust egui Material UI with a global expand/collapse control.

## Next Step
Stage only the Batch 87 code, demand, logger, and planning records; commit and push the focused migration batch, then verify the remote tip.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned upstream behavior for tool output expansion
- [x] Trace persisted ToolResult messages and current Rust history mapping
- [x] Document findings in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define the history model and localized Material presentation
- [x] Confirm the pinned AgentEvent start/update/end contract
- [x] Document decisions with rationale
- **Status:** complete

### Phase 3: Implementation
- [x] Preserve tool name, content, error state, and stable identity in ChatMessage
- [x] Render compact and expanded tool output in the shared Material transcript
- [x] Add configurable app.tools.expand shortcut and localized /hotkeys text
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and compilation checks
- [x] Independently review history, live completion, expansion state, and localization
- [x] Document validation scope and limits
- **Status:** complete

### Phase 5: Delivery
- [ ] Commit the focused code and documentation change
- [ ] Push to origin/main and verify the remote commit
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep tool output expansion separate from the tools selector and model it as transcript display state. | Upstream app.tools.expand toggles tool output visibility and persists a display setting. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial plan patch did not match the generated template. | Read the generated files and reapplied the plan against their exact structure. |
| A later plan update expected a different phase heading than the generated template uses. | Re-read the plan and updated each file with the exact existing structure. |
| Initial cargo check could not import `ChatToolExecutionStatus` from `app_agent`. | Re-exported the new public chat types from `app-agent/src/lib.rs`; rerun the focused check. |
