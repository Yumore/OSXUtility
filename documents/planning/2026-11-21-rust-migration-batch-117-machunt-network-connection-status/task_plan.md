# Rust Migration Batch 117: Machunt Network Connection Status

## Goal

Represent Machunt section 8 listener and established-connection inventory coverage as CLEAR or INCOMPLETE without classifying ordinary open sockets as suspicious or changing the existing text inventory.

## Next Step

Batch 117 is complete; continue with the next verified Rust migration gap.

## Current Phase

Phase 4: Testing & Verification

## Phases

### Phase 1: Requirements & Discovery

- [x] Compare listener and established TCP query behavior with the retained source.
- [x] Confirm the CLI status renderer and standalone-only call path.
- [x] Identify output caps, privilege visibility limits, and silent parse states.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Treat successful, recognized complete inventories as CLEAR and query/parse/visibility limits as INCOMPLETE.
- [x] Keep normal sockets informational; do not create findings solely because rows exist.
- [x] Preserve current row filtering, display bounds, and text details.
- **Status:** complete

### Phase 3: Implementation

- [x] Add structured status for listening and established TCP inventories.
- [x] Preserve partial rows and mark incomplete collection accurately.
- [x] Record planning and migration-ledger updates.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run scoped Rustfmt, `git diff --check`, and planning validation.
- [x] Run locked offline macOS host Cargo check after confirming no build is active.
- [x] Independently review non-root, no-row, malformed, failed, and capped output paths.
- [x] Record validation results and checks not performed.
- **Status:** complete

### Phase 5: Delivery

- [x] Commit only Batch 117 source and documentation, push, and verify synchronization.
- [x] Preserve unrelated workspace modifications.
- **Status:** complete

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| A successful, recognized inventory is CLEAR even when it contains sockets. | Listening/established sockets are informational and the source does not classify them as threats. |
| Non-root visibility, command failure, invalid UTF-8, unrecognized output, and row caps are INCOMPLETE. | The full inventory cannot be claimed when coverage or display is limited. |
| Preserve partial rows from nonzero command output. | Available inventory remains useful even when the query is incomplete. |

## Review

- A successful recognized inventory is CLEAR whether or not ordinary sockets exist; no socket alone is classified as suspicious.
- Non-root visibility, command failure, invalid UTF-8, unrecognized headers, and row/character display caps are INCOMPLETE; partial rows from failed output remain visible.
- Root-only filtering of four standard system listeners remains intact; filtered rows do not produce a false empty-inventory summary.
- Timeouts, per-stream output caps, row count/length bounds, and text note bounds remain unchanged.
- Tests, actual `lsof` queries, GUI, and Windows/Linux target/runtime validation were not performed.

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
