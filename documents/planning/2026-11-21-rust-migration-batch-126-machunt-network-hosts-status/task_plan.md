# Task Plan: Rust Migration Batch 126 Machunt Network and Hosts Status

## Goal
Complete Machunt section 9 coverage reporting for Hosts mappings, configured DNS servers, and network proxy settings while preserving the existing read-only scan and findings.

## Next Step
Review only B126 files, commit the batch, push under the existing authorization, and verify remote synchronization.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare Machunt shell section 9 with Rust Hosts, DNS, and proxy collectors
- [x] Identify silent Hosts-file open/read/UTF-8/size coverage gaps
- [x] Confirm CLI text/HTML status rendering and JSON incomplete gate
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define CLEAR/REVIEW/INCOMPLETE precedence independently for each inventory
- [x] Preserve existing Hosts findings, score penalties, bounds, and DNS/proxy notes
- [x] Add three-language Material status and warning text
- **Status:** complete

### Phase 3: Implementation
- [x] Emit structured status from Hosts, DNS, and proxy collectors
- [x] Mark incomplete decoding and retain parseable partial inventory
- [x] Render statuses and warnings through localized Material UI
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run scoped Rust formatting and `git diff --check`
- [x] Run locked offline macOS host cargo check with six jobs
- [x] Independently review outcome precedence, legacy parity, and cfg boundaries
- [x] Record runtime, GUI, and non-macOS validation limits
- **Status:** complete

### Phase 5: Delivery
- [x] Update the migration demand document and planning log
- [ ] Review only task files and preserve unrelated worktree changes
- [ ] Commit the batch, push under existing authorization, and verify remote synchronization
- **Status:** pending

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Complete DNS/proxy output with rows is REVIEW; complete output without matching rows is CLEAR. | Section 9 presents these values for manual review and does not score them automatically. |
| Hosts mappings remain REVIEW findings with their existing four-point penalty; complete absence is CLEAR. | Preserve existing section semantics and do not duplicate findings or penalties. |
| Open/read/UTF-8/size/candidate-limit failures produce INCOMPLETE and retain parseable partial findings. | A partial result must not look like a clean scan. |
| Keep section 9 standalone-only behavior and the retained MIT Bash source. | This batch improves Rust parity without declaring the full script retired. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
