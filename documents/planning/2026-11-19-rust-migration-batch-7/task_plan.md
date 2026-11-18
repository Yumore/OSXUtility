# Task Plan: Rust Migration Batch 7 (2026-11-19)

## Goal
Continue the project-wide Rust migration by verifying high-priority gaps and implementing confirmed cross-platform feature-parity slices, while keeping pi-rust session persistence and legacy cleanup behind their correctness gates.

## Next Step
Continue the project-wide feature inventory with the remaining Kudu stages, Cleaner Plus workflows, pi-rust CLI/RPC/diagnostic parity, and three-platform verification.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the active full-migration goal without narrowing its completion criteria
- [x] Recheck current branch/remote and read the active migration plan/findings
- [x] Identify concrete open areas from the current migration ledger
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define four non-overlapping lanes: Cleaner Plus residual workflow audit, Kudu stage parity audit, build/release script reachability audit, and coordinator migration implementation/review
- [x] Create this batch plan under the required `documents/planning/` root
- [x] Confirm a user-visible startup preference mismatch from the Cleaner Plus call-chain audit
- **Status:** complete

### Phase 3: Implementation
- [x] Make Windows `--startup` honor the persisted tray and start-hidden preferences
- [x] Show provider-derived Kudu scan roots and per-root limits in the shared Security panel on Windows/macOS/Linux
- [x] Complete the pi-rust SQLite/JSONL integration review and record its current API contract
- [x] Record all confirmed no-gap results and current-source corrections, including Kudu route/stage status
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review changes and preserve unrelated sources
- [x] Run targeted formatting and diff checks; keep builds/tests skipped because they were not requested
- [x] Record target, runtime, and platform limits
- **Status:** complete

### Phase 5: Delivery
- [x] Stage only this batch's reviewed files and create a local commit
- [x] Push under the user's existing authorization and verify remote state
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the full migration as the objective; use bounded slices only as execution units | The remaining first-party features, upstream parity, and platform verification still exceed one turn. |
| Treat the old POSIX Kudu UI-not-integrated note as stale until source review shows otherwise | Current `main.rs` constructs and routes `posix_kudu_malware_panel` on Linux/macOS. |
| Do not attach SQLite storage or dual-write a subset of events before the canonical JSONL/recovery/retention contract is explicit | At pinned pi-rust commit `668d7d7`, `Session::set_durable_writer` only installs an explicit capability; normal appends still use `SessionStorage`, and durable append methods are opt-in. |
| Reuse the three completed child agents for independent source-only audits | The earlier user request authorized four parallel migration lanes; root owns the fourth lane under the available concurrency limit. |
| Fix Cleaner Plus `--startup` semantics at the argument contract | The Windows login registration is user-reachable; preserving both preferences avoids a concrete runtime regression without changing startup enrollment. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Active-plan resolver returned no path because project policy stores plans under `documents/planning/`, outside its default `.planning/` search | Read `documents/planning/.active_plan` and the referenced plan directly; kept all new planning files under the required `documents/planning/` root. |
