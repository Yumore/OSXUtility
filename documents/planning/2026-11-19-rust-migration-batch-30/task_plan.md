# Task Plan: Rust Migration Batch 30 - Reachable Feature Parity

## Goal
Continue the full-project Rust migration by identifying and implementing exact, safely reachable parity gaps in pi-rust Material commands, Windows Kudu process inspection, Cleaner Plus legacy workflows, and Android CLI behavior. Preserve egui + Material, platform gating, three-language UI, and legacy sources until the migration/reachability review permits cleanup.

## Next Step
Continue the next parity pass on documented open areas: pi-rust durable/canonical session history and remaining built-ins, Kudu Windows MRU/monitoring, macOS quarantine SQLite, Android CLI target builds, and a broader legacy reachability inventory.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Batch 29 is pushed and the worktree is clean.
- [x] Select exact, unimplemented feature candidates in all four lanes.
- [x] Preserve the user's ongoing full Rust migration goal and UI/localization constraints.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign Pi, Windows Kudu, and Cleaner Plus to disjoint implementation areas; root owns Android and shared localization/review/delivery.
- [x] Reject isolated providers or UI placeholders that are not reachable from shipped entry points.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement safe, bounded parity gaps with platform gates and zh-CN/zh-TW/en strings.
- [x] Keep old-language and upstream source files until parity and reachability checks pass.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review every changed hunk and compatibility/safety boundary.
- [x] Run focused formatting/static checks and applicable locked/offline host build checks; do not run tests.
- [x] Separate target builds, real runtime behavior, device/UI behavior, and source-level checks in the report.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing demand/logger and this planning record.
- [x] Commit each cohesive issue once, push under standing authorization, and verify the remote/worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Prefer small end-to-end feature slices through an existing Rust route/provider over importing upstream implementation in isolation. | Full migration requires shipped reachability and observable behavior. |
| Destructive platform actions require current identity checks, confirmation, and recoverable failure behavior. | Preserve user data and avoid claiming parity from unverified destructive paths. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
