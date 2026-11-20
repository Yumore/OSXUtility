# Task Plan: Batch 102 Machunt CLI report summary parity

## Goal
Add Machunt Bash v2 severity summaries and next-step guidance to the Rust standalone CLI text and HTML reports without changing Material exporters or misrepresenting incomplete counts.

## Next Step
Commit and push only the reviewed Batch 102 files; keep the pre-existing release packaging change out of the commit.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare Bash v2's summary/footer with Rust CLI text, HTML, and JSON
- [x] Identify count-completeness and truncation signals available in `Report`
- [x] Record source evidence and boundaries in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Keep presentation additions in CLI-specific adapters
- [x] Label severity counts as mapped findings and preserve other/truncated signals
- [x] Keep the shared Material exporters unchanged
- **Status:** complete

### Phase 3: Implementation
- [x] Add severity counts and next-step guidance to text reports
- [x] Add matching severity summary and guidance to HTML reports
- [x] Preserve the Bash v2 JSON keys and finding shape
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust formatting and `git diff --check`
- [x] Run locked offline macOS host Cargo check
- [x] Do not run tests unless explicitly requested
- [x] Independently review count completeness and unchanged Material exporters
- **Status:** complete

### Phase 5: Delivery
- [x] Commit one local Batch 102 commit and push it to the requested remote
- [x] Keep `machunt.sh` until remaining full report-content parity is verified
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep CLI presentation changes out of `export.rs`. | The Material UI uses the shared exporter, and this slice should not change it. |
| Label counts from `Report::findings` as mapped counts and preserve other/truncated values. | Rust cannot derive severity for hidden findings; displayed counts must not imply full totals. |
| Keep the existing CLI JSON adapter unchanged. | It already provides Bash v2 counts and refuses incomplete reports. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial plan patch used the full-template wording instead of the initializer's shorter skeleton. | Re-read the selected plan and apply a narrower patch; no source files changed. |
| Initial findings patch used the full-template prose instead of the initializer's compact skeleton. | Re-read the selected findings file and patch its actual headings; no source files changed. |
