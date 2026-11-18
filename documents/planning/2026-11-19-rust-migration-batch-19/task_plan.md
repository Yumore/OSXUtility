# Task Plan: Rust Migration Batch 19 - Cross-Platform Feature Parity

## Goal
Continue the user-requested project-wide migration to Rust. Find and implement source-proven, bounded feature gaps in distinct platform and product areas while preserving safe identity checks, user confirmation, egui + Material UI, runtime platform detection, and zh-CN/zh-TW/en support.

## Next Step
Continue the project-wide parity audit in the next batch; unresolved platform and feature contracts remain in `findings.md`.

## Current Phase
Phase 5: Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Batch 18 is pushed and the worktree starts clean at `1781524eedc563f14fb69b361cf15f2f20307270`.
- [x] Carry forward unresolved parity and security boundaries without treating them as migrated.
- [x] Keep the whole-project Rust migration goal active.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Store the plan and findings under `documents/planning/2026-11-19-rust-migration-batch-19/`.
- [x] Assign and record source-disjoint lanes for Windows, macOS, pi-rust, and root-owned work.
- [x] Choose source-proven slices for Windows shortcut targets, Machunt effective access, and Android Xiaomi input diagnostics; record pi-rust slash command dispatch as blocked on the shared send/command routing boundary.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement supported bounded feature slices; keep unsupported or high-risk contracts documented.
- [x] Do not remove legacy or upstream code unless a per-feature parity and reachability review proves it unused.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review each source diff and runtime path.
- [x] Run targeted formatting, `git diff --check`, and the locked/offline macOS app-unified host Cargo check; do not add or run tests unless requested.
- [x] Report host compile separately from target builds and runtime/UI validation.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing demand/logger documents and count tracked source extensions explicitly.
- [x] Commit each feature and documentation separately, push under standing authorization, and verify remote head/worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Prefer source-proven parity gaps with existing Rust provider and UI contracts. | Keeps the next increment reviewable and prevents speculative rewrites. |
| Retain legacy sources until full feature parity and reachability are demonstrated. | The project-wide migration is still active. |
| Avoid concurrent edits to the same Rust source files across lanes. | Keeps shared-worktree integration and commits auditable. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
