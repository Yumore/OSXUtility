# Task Plan: Rust Migration Batch 123 Machunt Running Process Status

## Goal
Add explicit CLEAR, REVIEW, or INCOMPLETE coverage status for Machunt section 7 running-process signature checks, preserving its current process filters, findings, and score penalties.

## Next Step
Continue the Rust migration by selecting the next Machunt coverage gap from the Batch 118 standalone CLI audit.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Select the next collector listed without `CheckStatus` in the Batch 118 coverage map
- [x] Compare Machunt section 7 process filters, signature categories, and suspicious-path rules with Rust
- [x] Record command, parsing, signature, scan-time, finding-cap, and app-integration behavior
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR/REVIEW/INCOMPLETE precedence and privacy-safe summaries
- [x] Preserve existing findings, process filters, and scoring
- [x] Add localized Material status and incomplete-note mappings in three languages
- **Status:** complete

### Phase 3: Implementation
- [x] Add status emission to the running-process collector
- [x] Preserve usable process rows when output or signature coverage is incomplete
- [x] Add a Material status row and localized notes
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and diff checks
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Independently review collector semantics, scoring, status precedence, and UI cfg boundaries
- [x] Record live process scan, GUI, and non-macOS validations not run
- **Status:** complete

### Phase 5: Delivery
- [x] Update the migration demand document and planning log
- [x] Review only task files and preserve unrelated worktree changes
- [x] Commit the batch, push under existing authorization, and verify remote synchronization
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the Rust section standalone-only and preserve its current absolute-path, existing-file, and system-path filters. | Machunt section 7 uses the same filters and app integration already delegates this check to native host workflows. |
| Treat command, decode, row-parsing, signature, and configured-limit gaps as INCOMPLETE while retaining findings already collected. | Partial process visibility must not be represented as a complete clean scan. |
| Treat any existing suspicious-process finding as REVIEW when no coverage gap occurred; otherwise report CLEAR. | This matches section 7's review-oriented findings without changing scores. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
