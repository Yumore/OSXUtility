# Task Plan: Batch 128 Pi Extension Loader Diagnostics

## Goal
Expose Pi extension loader warnings and unsupported registrations in the Rust app during initial load, session fork, and resource reload while retaining the upstream guarded loader pipeline.

## Next Step
No remaining delivery action after the reviewed Batch 128 commit and authorized remote push succeed.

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
- [x] Document compile/format results
- **Status:** complete

### Phase 5: Delivery
- [x] Review outputs
- [x] Commit and push the reviewed batch
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Extend the pinned `rpi-cli` high-level API with injectable diagnostics and preserve existing entry points as no-op wrappers. | Avoid copying the guarded preflight/lease/action-bridge loader pipeline into the app and retain upstream API compatibility. |
| Bound and sanitize captured diagnostics before they enter app events; render them in the existing Material chat flow in Simplified Chinese, Traditional Chinese, and English. | Loader-provided text is external plugin output and may be large or contain terminal/control formatting. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
