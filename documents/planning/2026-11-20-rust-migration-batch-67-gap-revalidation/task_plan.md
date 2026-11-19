# Task Plan: Rust Migration Batch 67 - Android PHK110 Source Evidence

## Goal
Complete the pinned-source mapping for the OnePlus PHK110 Android 15 `搜索提示词` recipe step in Rust metadata while preserving its diagnostic-only status and all device/runtime safety gates.

## Full Objective
Continue the project-wide migration to Rust with the unified egui + Material UI and platform parity. This batch is one evidence-mapping slice and cannot establish project-wide completion or authorize Android mutations.

## Current Phase
Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Recheck current branch, remote, and existing worktree changes.
- [x] Verify the Android upstream checkout is clean and pinned to `ed1cef11e955262caef20a4a90a7c7fe933f816c`, matching the embedded catalog revision.
- [x] Confirm the catalog remains 38 diagnostic-only recipes, 301 partial-evidence steps, and zero executable Rust actions.
- [x] Select the single `oneplus-PHK110-android15` / `搜索提示词` source step as the next static mapping slice.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Trace the recipe wrapper, shared settings navigation, page-identity polling, and exact-toggle helper in the pinned source.
- [x] Separate source-derived branches/diagnostics from unverified device identity, control binding, protection snapshot, rollback, and write verification.
- [x] Keep the recipe diagnostic-only, `executionStatus=unsupported`, and `actions=[]`.
- **Status:** complete

### Phase 3: Implementation
- [x] Record the source-defined short-circuit branches and failure/readback behavior for the selected step.
- [x] Remove only the static branch/diagnostic mapping gaps proven by the pinned source.
- [x] Preserve all device/runtime mutation gates and all catalog execution status fields.
- **Status:** complete

### Phase 4: Static Verification & Independent Review
- [x] Parse the catalog and assert all 38 recipes remain diagnostic-only, all 301 steps remain unsupported, actions remain empty, and the selected evidence remains partial.
- [x] Attempt the read-only `android recipe-coverage --recipe oneplus-PHK110-android15` report without ADB. The host build failed before CLI startup because the Windows-only crate uses `std::os::windows`; the Windows target standard library is not installed here.
- [x] Independently review the diff for weakened execution status, missing evidence, and unrelated edits; `git diff --check` passed.
- [x] Do not run tests, GUI, ADB, or device mutations.
- **Status:** complete with CLI report unavailable on this host

### Phase 5: Delivery
- [x] Update the Android source mapping demand and Rust migration logger with exact scope and validation limits.
- [x] Create one issue-scoped local commit after review.
- [x] Push under the existing user authorization and verify `HEAD == origin/main`.
- **Status:** complete

## Decisions
| Decision | Reason |
|---|---|
| Record only facts proven by the clean, pinned source checkout. | Source provenance is fixed and the checkout matches the catalog revision. |
| Keep page title/owner, row binding, protection snapshot, rollback, and runtime mutation gates open. | Static source code does not prove current OEM UI behavior or device write safety. |
| Do not use this step to enable recipe execution. | The complete recipe remains unmapped and the runner requires full recipe/action coverage. |

## Validation Limits
- No Android device was connected or queried.
- No tests, GUI, ADB, or device changes were run. The coverage CLI could not start on the macOS host because its dependency graph compiles a Windows-only crate; no Windows target standard library is installed.
- This is one static evidence improvement; all 38 recipes remain non-executable until their complete requirements are met.
