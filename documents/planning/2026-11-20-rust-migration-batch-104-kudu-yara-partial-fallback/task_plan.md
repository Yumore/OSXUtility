# Task Plan: Batch 104 Kudu YARA partial rule fallback

## Goal
Make Rust Kudu rule updates retain and activate individually valid platform rules when some sources fail compilation, matching upstream fallback behavior while preserving bundle integrity, private staging, cancellation, and last-known-good cache semantics on both POSIX and Windows.

## Next Step
Commit and push the reviewed Batch 104 files, excluding the pre-existing release packaging edit.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare pinned Kudu per-file fallback with Rust bundle validation and update entrypoints
- [x] Trace platform-specific compile, manifest, activation, and rollback semantics
- [x] Record safety and integrity constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a bounded source-count and per-file diagnostic summary with at most 32 entries and 512 UTF-8 bytes per diagnostic line
- [x] Choose a shared app-core selector while keeping YARA compilation inside POSIX and the signed Windows worker
- [x] Preserve full source bundles and SHA-256 validation; do not activate on zero valid rules
- **Status:** complete

### Phase 3: Implementation
- [x] Implement bulk-then-per-file validation and final merged compilation through the shared selector
- [x] Stage Windows source files individually in the private workspace and preserve the strict count protocol
- [x] Persist POSIX partial metadata and propagate partial results/diagnostics through the Material panel
- [x] Preserve a last-known-good cache if no usable rules remain or final compilation fails
- [x] Mark partial scan coverage and include bounded invalid-file diagnostics
- [x] Verify worker path, protocol, and cache compatibility edge cases before formatting/build checks
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run rustfmt, `git diff --check`, and locked offline macOS host Cargo check
- [x] Independently review digest verification, platform filtering, diagnostic bounds, cache activation, cancellation, and status propagation
- **Status:** complete

### Phase 5: Delivery
- [x] Update migration demand and planning record
- [ ] Commit only Batch 104 changes and push to the previously requested remote
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Verify the original full bundle digest before filtering or compiler fallback. | The advertised upstream digest covers all source contents and must not be redefined by partial compilation. |
| Never activate an empty compiled rule set; preserve the current cache on zero valid sources or final merge failure. | A partial update must not erase the last-known-good detection coverage. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
