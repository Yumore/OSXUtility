# Task Plan: Rust Migration Batch 58 - Retire Redundant PowerShell Menu Launcher

## Goal
Remove the unused first-party PowerShell menu-launcher shim after verifying that its only behavior is already provided by the Rust GUI and that no active application or release path depends on the script.

## Next Step
Commit this reviewed slice and push it to origin/main; verify the remote and clean worktree.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the launcher only starts the Rust GUI binary.
- [x] Search product, release, test, checksum, and documentation references.
- [x] Record the reachability boundary and retirement scope in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Plan removal of the shim, checksum row, and stale static-test reference; update the current Windows status documentation.
- [x] Preserve the Rust GUI and build/maintenance compatibility wrappers outside this retirement scope.
- [x] Validate this plan at its explicit documents/planning path.
- **Status:** complete

### Phase 3: Implementation
- [x] Delete the redundant launcher and its checksum entry.
- [x] Remove the obsolete static-test reference and update current migration documentation.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Re-run the reference/reachability audit and check the release entry points.
- [x] Run diff/whitespace and planning validation; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Independently review the issue-scoped diff.
- [x] Create one issue-scoped local commit.
- [ ] Push to origin/main and verify remote and clean worktree.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Retire only `StartDefenderMaintenanceMenu.ps1`; retain build and legacy CLI adapters. | The menu script has no product/release call sites and simply starts the Rust GUI, while the other scripts still expose developer or compatibility contracts. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| The planning initializer truncated the requested slug to 40 characters, so the first copy used a nonexistent directory. | Used the exact PLAN_ID printed by the initializer and copied the native template files into `documents/planning/`; no project files were created by the failed copy. |
| The shell tool rejected an `rm -rf` cleanup command. | Avoided recursive deletion; temporary planning artifacts are outside the repository and will be cleaned with exact-file unlink/rmdir operations. |
