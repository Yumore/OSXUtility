# Task Plan: Whole-Project Rust Migration Batch 21

## Objective
Continue concrete Rust feature parity across Windows, macOS, and Linux while preserving the shared egui + Material UI, zh-CN/zh-TW/en localization, and the rule that legacy components stay until full parity and reachability have been independently established.

## Requirements
- Implement viable, bounded migration slices; do not repeat already completed Batch 15 localization work.
- Preserve identity revalidation, explicit confirmation, cancellation, backups/recovery, and partial-failure semantics for destructive operations.
- Keep UI text localized through the shared three-language catalog.
- Do not run tests unless explicitly requested. Separate formatting/static checks, host compile, cross-target compile, runtime, and UI validation.
- Do not remove legacy sources until end-to-end parity and reachability review passes.
- Update the demand/logger records and this plan. Commit code by feature, docs separately, then push under the user's standing authorization.

## Workstreams
1. Audit Windows registry MRU against grouped snapshot, revalidation, whole-list backup, subkey rules, and safe order-metadata cleanup; implement only if the existing backup/UI contracts can be preserved.
2. Audit macOS `LSQuarantineEvent` SQLite identity-anchored bounded operation; implement only if the existing API can safely anchor the database and its sidecars.
3. Verify canonical pi-rust JSONL session history, then port `/` extension-command autocomplete through the existing command dispatch route.
4. Root integration: shared localization, docs, independent code review, validation, commits, and push.

## Phases
### Phase 1: Requirements & Discovery
- [x] Fetch and verify `origin/main` before work.
- [x] Confirm Batch 20 is current and clean.
- [x] Record currently known API/safety gaps from Batch 20.
- [x] Re-read each selected upstream contract and current Rust integration before implementation.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define source-disjoint Windows MRU, macOS SQLite, pi-rust history/autocomplete, and root integration lanes.
- [x] Keep shared language, documentation, independent review, and delivery under root ownership.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement selected feature slices only where existing interfaces can preserve their full safety contract: registered native extension-command completion and dispatch.
- [x] Record Windows/Mac blockers without introducing unsafe partial cleanup; verify canonical pi-rust JSONL reuse and avoid adding a duplicate history store.
- [x] Add localized fixed UI copy through the shared language catalog.
- [x] Keep each workstream source-disjoint and retain legacy code.
- **Status:** complete

### Phase 4: Review & Validation
- [x] Independently review the command route, autocomplete triggers, attachments, unknown slash text, and delayed extension auto-send for omitted states and regressions.
- [x] Run targeted formatting and `git diff --check`.
- [x] Run the scoped locked/offline host Cargo check after confirming no build was already running.
- [x] State all target/runtime/UI coverage limits explicitly.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand/logger and this batch plan.
- [x] Commit the reviewed feature separately (`9d2ee420`).
- [x] Commit docs separately.
- [ ] Push authorized commits and verify remote/head/worktree state.
- **Status:** in_progress

## Decisions
- Do not include cleanup of Swift/C#/Python sources in this batch; Rust parity and reachability remain incomplete.
- Treat file counts as inventory only, not a migration percentage.
- The Batch 15 three-language fallback repair is already present in pushed history and remains closed.
- Keep this Pi slice limited to registered native extension commands; built-in `/help`, `/clear`, `/exit`, `/model`, `/context` and discovered skill/template dispatch are not yet mapped to Material actions.
