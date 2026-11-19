# Task Plan: Rust Migration Batch 28 - Parallel Feature Parity

## Goal
Continue the project-wide Rust migration by auditing Pi Material, Android CLI, macOS Machunt, and Windows Kudu monitoring, implementing only verified safe feature gaps and preserving legacy sources.

## Next Step
Batch 28 is delivered; continue the project-wide Rust migration with the next verified feature gap.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the explicit full-project Rust migration goal, egui + Material UI, three required languages, and legacy cleanup gate.
- [x] Verify Batch 27 commits are pushed and local `main` matches `origin/main` with a clean worktree.
- [x] Define four disjoint source domains and require each lane to confirm exact behavior from local upstream/source evidence.
- [x] Preserve the requirement not to add or run tests unless requested.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign disjoint code ownership for Pi Material, Android CLI, macOS Machunt, and Windows Kudu monitoring; keep shared localization/docs with root.
- [x] Ask workers to avoid unsupported semantics and leave unsafe/unreachable gaps documented rather than adding dead code.
- **Status:** complete

### Phase 3: Implementation
- [x] Root adds the missing Kudu five-sample high-CPU alert using the existing provider and shared threshold function.
- [x] Implement other confirmed parity gaps in independently owned feature files; document lanes with no safe gap.
- [x] Integrate any required shared three-language labels and route changes without overlapping worker edits.
- [x] Keep Python/upstream sources until per-feature parity and reachability audits support cleanup.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review every changed hunk, feature reachability, safety boundary, and platform gate.
- [x] Run formatting/diff checks and locked offline host compilation; do not run tests unless requested.
- [x] Report unavailable Windows target/runtime/UI evidence separately.
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review staged source changes and commit them separately from the documentation.
- [x] Update the existing migration demand/logger and this planning record.
- [x] Commit source and documentation separately, push under standing authorization, and verify remote/worktree state.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Root owns shared localization, integration, review, planning, and delivery; workers own non-overlapping feature modules. | Keep multi-agent changes reviewable and prevent collisions in central routing/localization files. |
| Continue only where local source comparison demonstrates an exact gap with a safe existing Rust integration contract. | Avoid inventing semantics or creating unreachable placeholder implementations. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| First macOS host `cargo check` found `ReadDir` imported from `std::io`. | Corrected the new Machunt module to import `ReadDir` from `std::fs`; the repeated host check passed. |
| Full-file `rustfmt --check` for `security_ui.rs` reports existing import ordering and an untouched Defender label block. | Kept unrelated formatting unchanged and manually reviewed the new localized note helper/call site. |

## Delivery
- Source commit: `1a571d5a` (`feat(migration): continue parity across Pi Android Machunt Kudu`).
- Documentation commit: `e4c95a8a` (`docs(migration): record Rust batch 28 parity progress`).
- Both commits were pushed to `origin/main`; verification found matching local/remote revision with zero ahead/behind and a clean worktree. The overall project migration remains in progress.
