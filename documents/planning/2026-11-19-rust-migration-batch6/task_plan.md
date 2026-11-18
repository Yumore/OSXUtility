# Task Plan: Rust Migration Batch 6 (2026-11-19)

## Goal
Advance the project-wide Rust migration by implementing confirmed Cleaner Plus and Kudu parity gaps, auditing first-party PowerShell reachability, and correcting stale migration-ledger claims.

## Next Step
Stage only the reviewed batch files, create one local commit, push under the user's existing authorization, and verify the remote ref and worktree.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Resume the active full-migration goal from the pushed batch5 state
- [x] Inspect the current migration ledger and repository state
- [x] Record this batch's source domains and validation constraints
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define four non-overlapping lanes: Cleaner Plus worker diagnostics, Windows Kudu YARA include semantics, first-party PowerShell reachability, and coordinator pi-rust API/ledger review
- [x] Create this batch plan under `documents/planning/`
- [x] Preserve upstream/vendor sources and existing cleanup gates
- **Status:** complete

### Phase 3: Implementation
- [x] Confirm current rule-table resizing and replace the stale migration note with current-source evidence
- [x] Add bounded, path-free diagnostics for current Cleaner Plus scan/cleanup worker disconnects
- [x] Disable ambient include resolution for Kudu's flat concatenated YARA bundle
- [x] Record the PowerShell reachability audit's evidence-backed no-gap result
- [x] Reconcile stale POSIX exclusion and pi-rust extension-loader ledger claims
- [x] Update the master migration, demand, logger, and batch records
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review all changes and confirm no unrelated user edits are included
- [x] Run targeted Rust formatting and diff checks; record that no Cargo compilation or runtime validation was run
- [x] Record target/runtime limits; do not run tests unless the user requests them
- **Status:** complete

### Phase 5: Delivery
- [ ] Stage only reviewed batch files
- [ ] Create one local commit and push under the user's existing authorization
- [ ] Verify the remote ref and clean worktree
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Verify TableBuilder column resizing against the retained upstream interaction contract before editing | The master ledger can become stale; trust current source and package evidence over an old gap note. |
| Keep Cleaner Plus and Kudu upstream files read-only | They are source material and carry independent provenance; migrate behavior in Rust and retain them until parity/reachability evidence closes. |
| Treat no-gap audit outcomes as complete lane results | Avoid speculative behavior or API changes when current Rust already covers the contract. |
| Do not run tests without an explicit request | Follow the repository's global instruction; use static review and allowed compilation checks only. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Python patch script had an unterminated string due to apostrophe quoting | Reapplied the plan edits with a structured patch. |
| Exploratory `rg` expression used an invalid repetition quantifier | Re-ran the lookup with simpler literal terms. |
| Exploratory zsh glob assumed a registry source checkout that was not present | Located the pinned pi-rust git checkout directly under Cargo's git checkouts. |
| Activity task handle lookup used the wrong source path | Located `activity_task_handle.rs` under `features/automation/` and used the adjacent estimate-panel call sites as the contract reference. |
| Planning validation script was not executable directly | Re-ran it through `bash` with the batch plan path supplied explicitly. |
