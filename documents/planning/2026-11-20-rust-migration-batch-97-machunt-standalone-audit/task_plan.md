# Task Plan: Batch 97 Machunt standalone workflow audit

## Goal
Identify one verified, bounded Machunt standalone `--deep` or text/JSON/HTML workflow gap that can be migrated to Rust, tracing script callers and package inclusion while excluding already-migrated app audit/export and DNS/network/IOC areas.

## Next Step
No further audit work; the identified CLI workflow gap was implemented and reviewed in Batch 98.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Understand user intent and exclusions
- [x] Locate Machunt shell source and Rust feature tree
- [x] Map `--deep`, text, JSON, HTML behavior and report call sites
- [x] Trace standalone callers and package paths
- [x] Verify MIT notice/provenance
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Compare only uncovered standalone behavior against existing Rust implementations
- [x] Select one smallest actionable slice with evidence
- **Status:** complete

### Phase 3: Implementation
- [x] Read-only audit only; no product changes requested
- **Status:** complete

### Phase 4: Testing & Verification
- [x] No build/test/code validation requested or run
- [x] Validate audit plan format
- **Status:** complete

### Phase 5: Delivery
- [x] Report one verified gap, a bounded next slice, caller/package route, and license evidence
- **Status:** complete
- [x] Batch 98 added the opt-in Rust standalone CLI identified by this audit and documented its JSON compatibility mapping and limitations
- **Follow-up status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Exclude Rust app audit/export parity and Machunt DNS/network/IOC slices | Explicit scope from parent task; avoid repeating prior batches. |
| Compare standalone script workflow independently from app integration | App integration deliberately skips some shell sections and does not prove standalone CLI parity. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
