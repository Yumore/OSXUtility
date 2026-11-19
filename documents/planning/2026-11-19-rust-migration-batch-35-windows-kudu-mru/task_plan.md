# Task Plan: Rust Migration Batch 35 - Windows Kudu Registry MRU

## Goal
Port the verified Windows Kudu registry Most Recently Used scan into the Rust implementation while preserving hive/view coverage, safe handling of registry state, and cross-platform behavior.

## Next Step
Finish delivery by committing the reviewed Batch 35 changes, pushing the branch, and verifying the remote state. Then continue from the next audited parity gap; the full-project migration remains incomplete.

## Current Phase
Phase 4

## Phases

### Phase 1: Requirements & Discovery
- [x] Continue the project-wide first-party migration; do not treat this parity slice as project completion.
- [x] Check whether the proposed Machunt deep scan is still missing.
- [x] Verify the legacy Windows Kudu MRU contract and exact inputs/outputs.
- [x] Trace current Rust Windows registry scanning, report merging, UI state, and locale strings.
- [x] Record user and repository constraints in findings.md.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a platform-neutral candidate/provider contract shared by the POSIX and Windows implementations.
- [x] Preserve opaque IDs and private snapshots; bound each registry group and the total scan.
- [x] Design backup-before-mutate, exact post-backup snapshot comparison, and non-admin HKCU backup with the existing admin-only recovery import.
- [x] Preserve MRU ordering values on partial failure and report results per list without exposing paths or values.
- [x] Define Windows tab wiring and three-language labels.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the verified registry MRU scan in Rust without invoking first-party PowerShell/C# code.
- [x] Integrate results with the existing Windows cleanup UI flow.
- [x] Localize all added UI and report text in Simplified Chinese, Traditional Chinese, and English.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting/localization checks, `git diff --check`, and a locked offline host Cargo check; do not run tests.
- [x] Independently review bounds, process cleanup, concurrent registry changes, platform gates, and stale-result behavior; add post-delete snapshot verification for lists without order metadata.
- [x] State clearly that Windows target compilation and GUI/runtime behavior were not verified.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing cross-platform demand/logger records and this batch's progress log.
- [ ] Commit and push under standing authorization; verify the remote and worktree.
- [ ] Select a new audited parity slice; full-project migration remains incomplete.
- **Status:** pending

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Do not duplicate the Machunt deep scan: it is already present in `ed636dcc`. | The current `main` already contains the localized opt-in and bounded Rust unified-log implementation. |
| Keep Windows recent-file shortcuts out of this batch. | They are already reachable through the Rust App Space route; this slice adds only the eight registry MRU lists. |
| Reuse the existing backup directory and Recovery Centre format; add a per-user HKCU seal only for validated HKCU privacy-trace backups. | Normal users can create verified backups and clean only their own HKCU lists. Recovery Centre keeps its existing administrator requirement for registry import. The seal protects against accidental or mismatched file changes, not a compromised same-user account. |
| Re-read the full list snapshot after backup, compare it with the scan snapshot, then revalidate each deletion and delete ordering metadata last. | Prevents stale UI selections or concurrent edits from clearing values that were not reviewed. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial Batch 35 candidate (`Machunt --deep`) was already implemented and pushed. | Reused this planning directory and redirected the batch to the next known Windows parity gap; no duplicate code was written. |
| `rustup target list --installed` failed because `rustup` is not installed on PATH. | Check available Cargo/Rust binaries without repeating this command; report Windows target validation limits if the target is unavailable. |
