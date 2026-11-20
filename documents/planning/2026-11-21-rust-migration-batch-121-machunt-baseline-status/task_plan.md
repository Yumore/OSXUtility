# Task Plan: Rust Migration Batch 121 Machunt Baseline Status

## Goal
Expose complete, changed, and incomplete outcomes for Machunt section 17 baseline scans through the existing Rust report, Material UI, and standalone CLI while preserving current baseline persistence behavior.

## Next Step
Continue the project-wide migration with the next unresolved feature-parity gap; Batch 121 is delivered.

## Current Phase
Phase 4: Testing & Verification

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare shell and Rust baseline creation, change detection, and incomplete paths
- [x] Trace baseline status through report merge, Material actions, CLI, privacy/redaction, and macOS-only type boundaries
- [x] Record requirements and safety boundaries in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR, REVIEW, and INCOMPLETE baseline semantics
- [x] Preserve baseline file behavior, informational removals, and existing score behavior
- [x] Confirm shared status model, tri-language UI path, and non-macOS compile guards
- **Status:** complete

### Phase 3: Implementation
- [x] Add baseline status to all scan outcomes and keep status access behind macOS cfgs
- [x] Display localized baseline status in Material and existing CLI text/HTML
- [x] Keep current baseline snapshot and accept-current action behavior intact, including status refresh after accept
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and diff checks
- [x] Build locked offline macOS Release binaries and assemble/verify the local `.app`
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Independently review outcome precedence, baseline persistence, scoring, and UI localization
- [x] Record tests, UI, filesystem, and non-macOS validations not run
- **Status:** complete

### Phase 5: Delivery
- [x] Update migration demand document and batch planning log
- [x] Review the final diff while preserving unrelated worktree changes
- [x] Create one local commit, push under existing authorization, and verify synchronization
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reuse `CheckStatus` for the persistence baseline and keep status reads/writes behind `#[cfg(target_os = "macos")]`. | The Machunt native collector and status fields are macOS-only, while the Material and shared app implementations compile for other targets. |
| Mark baseline additions as REVIEW, removal-only comparisons as CLEAR, and incomplete inventories/I/O or capped findings as INCOMPLETE. | This matches the legacy section 17 alert/removal behavior and prevents partial coverage from looking clean. |
| Keep the existing score penalty and findings when a user accepts the current snapshot; retain REVIEW for prior additions and INCOMPLETE after truncation. | Updating the comparison point must not erase scan-time evidence or hide capped results. |
| Build the local `.app` to a dated output path. | Existing ignored `dist/` bundles remain intact while the requested host Release artifact is available for review. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
