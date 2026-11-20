# Task Plan: Batch 129 Pi Extension Approval Revocation

## Goal
When a native extension approval is revoked, active Material sessions stop routing future extension callbacks through that extension at a safe session boundary, while preserving the upstream pinned-loader lifecycle and never unloading code while callbacks may still be running.

## Next Step
Finish the delivery checks, then commit and push the reviewed batch.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent
- [x] Identify constraints
- [x] Document in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define approach
- [x] Create project structure
- **Status:** complete

### Phase 3: Implementation
- [x] Execute the plan
- [x] Write to files before executing
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Verify requirements met
- [x] Document test results
- **Status:** complete

### Phase 5: Delivery
- [ ] Review outputs
- [ ] Deliver to user
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Preserve upstream high-level reload and pinned library ownership. | Dynamic native callbacks must not outlive their loaded library; arbitrary unload is unsafe. |
| Notify active chats only after a persisted approval entry is removed. | Prevent repeated no-op reloads while still reconciling stale approvals after a binary update. |
| Revoke through the existing high-level resource reload; on failure invalidate the old snapshot and bridge and end the chat worker. | Keeps callback routing fail-closed without unloading native code still held by an in-flight callback. |
| Keep the pre-existing `release_package.rs` user edit unstaged and untouched. | It predates this batch and is unrelated. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Planning initializer created a blank template in the target directory. | Replaced its contents with this task's plan/findings/progress and validated the plan format. |
