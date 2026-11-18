# Task Plan: Rust Migration Batch 16 - Privacy and Pi Runtime

## Goal
Continue Rust feature parity by addressing documented Windows/macOS Kudu Privacy Traces and pi-rust runtime persistence/host integration gaps; preserve safe operation boundaries and all legacy sources.

## Next Step
Use the audit findings to define safe follow-up contracts: an identity-anchored macOS SQLite VFS/result API, a session-scoped canonical Pi durable backend, an injectable Pi extension diagnostics sink, and a confirmed/revalidated Windows registry cleanup provider. Preserve Jump Lists because upstream excludes them to protect pinned entries.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the whole-project Rust migration goal and do not clean legacy files before parity/reachability gates.
- [x] Confirm Batch 15 is pushed and clean at `77a32a65`.
- [x] Choose documented, source-disjoint gaps: Windows registry traces, macOS quarantine SQLite, Pi durable SQLite, and Pi host/extension integration.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign separate ownership for Windows, POSIX, and Pi storage code; root handles shared localization/docs and a distinct Pi UI integration file.
- [x] Require safety contract and pinned upstream source review before modifying trace databases or user data.
- [x] Do not add/run tests; validate source work by diff, formatting review, and host cargo check when Rust files change.
- **Status:** complete

### Phase 3: Implementation
- [x] Windows Kudu Privacy Traces audit: confirm exact upstream MRU scope and required mutation safeguards; no implementation because neither current file cleanup nor registry-cleaner contracts provide value snapshot revalidation plus explicit confirmation in the existing Privacy Traces flow. Upstream explicitly excludes Jump Lists to preserve pinned entries.
- [x] macOS quarantine traces audit: no implementation because SQLite would need a descriptor-anchored VFS for the main DB and sidecars, bounded/cancellable execution, and a distinct result for rows deleted with a busy WAL checkpoint.
- [x] Pi durable SQLite audit: no implementation because the optional backend stores journal frames without defining canonical session history, JSONL migration/export, fork/rebind, recovery, or retention semantics.
- [x] Pi extension diagnostics/host audit: confirm Material capability summaries and `UiComponent` integration exist; startup loader warnings remain discarded by the pinned upstream `NullDiagnostics` sink, which exposes no host injection point to this app.
- [x] Preserve Windows/macOS/Pi upstream files; no source feature was safe to implement in this audit batch.
- **Status:** complete (audit batch; the four feature gaps remain open)

### Phase 4: Testing & Verification
- [x] Independently review provider, loader, session, and UI entry points plus each lane's contract.
- [x] Run `git diff --check` and the planning-file validator. No Rust source changed, so no Cargo check was repeated in this documentation-only closeout.
- [x] Do not run tests unless explicitly asked.
- **Status:** complete (source behavior itself was not exercised)

### Phase 5: Delivery
- [x] Update existing migration demand/logger and batch plan with exact status and validation limits.
- [x] Commit the documentation update and push under standing authorization.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Close Batch 16 as an audit-only batch with four migration gaps explicitly retained. | Current contracts cannot safely implement these features without identity, session, or diagnostics API changes. |
| Do not migrate Windows Jump Lists as whole files. | Pinned Kudu explicitly excludes AutomaticDestinations and CustomDestinations because the lists also contain pinned items. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Planning initializer generated a temporary `.planning/` directory. | Moved the named plan into `documents/planning/` and removed the temporary generated location to comply with repository instructions. |
