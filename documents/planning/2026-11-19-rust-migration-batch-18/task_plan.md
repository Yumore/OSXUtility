# Task Plan: Rust Migration Batch 18 - High-Risk Parity Boundaries

## Goal
Continue the active project-wide Rust migration by resolving source-proven gaps in Windows Kudu registry MRUs, macOS quarantine SQLite, and pi-rust durable history/loader diagnostics. Preserve explicit user confirmation, identity revalidation, canonical JSONL history, extension approval/resource leases, unified egui + Material UI, and the legacy cleanup gate.

## Next Step
Continue source-proven feature parity in Batch 19. The project-wide Rust migration goal remains active.

## Current Phase
Phase 5: Delivery (complete)

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Batch 17 was pushed and the worktree starts clean at `7b9997b5407b7daf80b5bb75c6bf212976a4ce0f`.
- [x] Carry forward the four unresolved high-risk gaps from Batch 16.
- [x] Preserve the whole-project Rust migration goal as active.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Store the plan and findings under `documents/planning/2026-11-19-rust-migration-batch-18/`.
- [x] Assign source-disjoint lanes for Windows MRU, macOS SQLite, Pi durable history, and root-owned Pi loader diagnostics.
- [x] Record each lane's exact contract, entry point, and safe implementation boundary.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement supported bounded slices: local-only Android `adapt` help (`044579ce`), Overview initial inventory loading state (`99cef303`), and a three-language Cleaner Plus large-file skip explanation (`3409c683`).
- [x] Leave unsupported full-feature slices documented without deleting legacy or upstream sources.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review each source diff and runtime path; do not add or run tests unless explicitly requested.
- [x] Run targeted Rust formatting, `git diff --check`, and the locked/offline macOS `app-unified` host Cargo check.
- [x] Record that the combined `app-unified` + `app-cli` check fails in existing `app-platform-windows` code when Windows-only sources are compiled on macOS; this does not validate Windows targets.
- [x] Report host compile separately from target builds and runtime/UI validation.
- **Status:** complete

### Phase 5: Delivery (complete)
- [x] Update existing demand/logger docs and keep tracked source counts explicitly scoped.
- [ ] Commit documentation separately, push under standing authorization, and verify remote head/worktree.
- **Status:** pending

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Windows MRU mutation requires an immutable exact registry snapshot, explicit confirmation, and backup before writes. | Existing file quarantine identities cannot authorize registry deletion. |
| macOS quarantine requires descriptor-anchored SQLite access across DB/WAL/SHM/journal and an explicit partial checkpoint result. | A path-only SQLite subprocess can race the scan-time identity and cannot report safe partial completion. |
| Pi JSONL remains canonical until durable SQLite defines identity, lineage, migration, replay, export, and retention together. | A disconnected durable journal would create a second history. |
| Do not replace pi-rust extension preparation with an app loader until discovery, approval, and resource-lease behavior can be preserved. | The current public prepare API owns those lifecycle guarantees. |
| Do not remove legacy or upstream sources in this batch without per-feature parity and reachability review. | The overall migration is incomplete. |

## Errors Encountered
| Error | Resolution |
|-------|------------|

## Delivery
- Code commits: `044579ce`, `99cef303`, `3409c683`.
- Documentation and plan commit: `1781524e`.
- Pushed to `origin/main`; verified `HEAD == origin/main == 1781524eedc563f14fb69b361cf15f2f20307270` and a clean worktree.
