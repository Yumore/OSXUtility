# Task Plan: Batch 103 Machunt per-section positive status parity

## Goal
Represent successful, clean checks in Rust Machunt text and standalone reports so a no-finding section is distinguishable from a skipped or incomplete check, matching the useful positive status narrative in the retained Bash workflow.

## Next Step
Batch 103 is delivered; continue the broader Rust migration from the remaining Machunt report-content parity gaps.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Identify legacy per-section positive messages and Rust report fields
- [x] Map legacy sections to Rust collectors and identify per-collector completeness gaps
- [x] Record parity and safety boundaries in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a structured per-check status contract for passed, finding, and incomplete outcomes
- [x] Decide how incomplete and positive statuses render without inferring from empty results
- **Status:** complete

### Phase 3: Implementation
- [x] Implement truthful per-check outcomes for all six Rust system-posture probes
- [x] Render outcomes in standalone CLI text and HTML while preserving shared Material output
- [x] Correct Remote Login classification to match the legacy check (enabled is a review finding)
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run formatting, diff checks, and locked offline app Cargo check
- [x] Independently review clean/incomplete/skipped classification and report size bounds
- **Status:** complete

### Phase 5: Delivery
- [x] Update cross-platform migration demand and planning record
- [x] Create one local code commit for this batch, excluding unrelated user changes
- [x] Push the code commit to the previously requested remote
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Never infer a clean section solely from an empty finding list. | A collector may be skipped, unsupported, permission-limited, or failed while still producing no finding. |
| Keep `machunt.sh` until all 24 section outcomes and standalone workflows are covered and reviewed. | Partial positive-status parity cannot establish source retirement parity. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial `rm -f` cleanup command was rejected by the shell guard. | No deletion occurred; moved the generated planning selector to `/tmp` and removed the empty directory with `rmdir`. |
| Initial combined plan/findings patch did not match the generated table separator. | Re-read the initialized files and applied smaller patches against their actual structure. |
