# Task Plan: Four-Way Rust Migration Batch 12

## Goal
Continue the project-wide migration through four concrete feature-parity lanes while retaining legacy sources until parity and reachability reviews pass.

## Next Step
Commit each reviewed feature slice separately, push under the standing authorization, and verify remote equality.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the active project-level Rust migration objective and cleanup gate
- [x] Select four reachable feature gaps from the previous batch and current inventory
- [x] Record cross-lane edit boundaries and root-owned delivery work
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign Pi TUI `work` layout, Cleaner Plus logs/export, POSIX Privacy Traces, and Win11 Debloat upstream parity review
- [x] Keep shared translation and project documents under root ownership to avoid edit conflicts
- **Status:** complete

### Phase 3: Implementation
- [x] Complete the Pi layout and Cleaner Activity slices; implement reachable POSIX privacy-trace cleanup; audit Win11 Debloat parity and record why no edit was needed
- [x] Keep legacy Python/PowerShell/TypeScript sources intact
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review all completed diffs and repair the compile issue found in the POSIX panel
- [x] Run targeted format/diff checks and the locked offline macOS Cargo check; no tests
- [x] Record platform and runtime validation limits and known upstream gaps
- **Status:** complete

### Phase 5: Delivery
- [x] Update the pi-rust demand/logger and add the Cleaner/POSIX batch logger under `documents/`
- [x] Commit each completed feature separately, then commit batch delivery notes
- [ ] Push under standing authorization and verify remote equality
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Implement complete cross-layer slices where evidence already established a gap | Avoid repeating audit-only lanes when the missing UI/provider/export boundary is known. |
| Keep translation-table and shared-document edits with root | Multiple UI lanes use the same translation module; centralized integration avoids conflicts. |
| Preserve all legacy sources during this batch | The user's cleanup condition requires full parity and reachability review first. |

## Review Notes
- The POSIX trace slice covers standard shell/REPL history, Linux GTK/KDE recent lists, and macOS Recent Items lists. macOS quarantine-event database cleanup and user-defined `HISTFILE` support remain explicit upstream parity gaps for a later slice.
- The host only has the `x86_64-apple-darwin` Rust target installed; this batch did not compile or run Windows/Linux targets.

## Errors Encountered
| Error | Resolution |
|-------|------------|
