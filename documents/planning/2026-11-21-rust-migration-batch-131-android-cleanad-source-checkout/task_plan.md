# Task Plan: Batch 131 Android CleanAD Source Checkout

## Goal
Restore reproducible checkout metadata for the Android CleanAD gitlink so a fresh parent-repository clone can resolve the exact upstream source used by the Rust recipe catalog. Preserve the pinned commit and MIT license record. This repository-maintenance fix does not claim Android recipe parity.

## Next Step
Commit and push the scoped metadata fix, then verify the remote commit and worktree state.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the parent tree records `runtimes/android-cleanad` as a gitlink at `ed1cef11e955262caef20a4a90a7c7fe933f816c`.
- [x] Confirm `.gitmodules` is absent and `git submodule status` fails with “no submodule mapping found”.
- [x] Verify the nested checkout's upstream URL and pinned commit, plus its MIT license.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Restore a standard `.gitmodules` entry using the verified upstream HTTPS URL.
- [x] Preserve the gitlink pin and nested source; move only the local Git directory into standard parent submodule storage.
- [x] Record that 38 diagnostic-only recipes, 301 unsupported steps, and 0 executable recipe actions remain open.
- **Status:** complete

### Phase 3: Implementation
- [x] Add the missing parent repository submodule mapping.
- **Status:** complete

### Phase 4: Verification
- [x] Validate `.gitmodules` syntax and resolved path/URL.
- [x] Initialize the existing checkout and verify submodule status agrees with the pinned gitlink.
- [x] Check whitespace; no tests or device operations were run because no Rust runtime code changed.
- **Status:** complete

### Phase 5: Delivery
- [x] Update existing integration demand/logger and master progress records.
- [ ] Commit only this fix and push to the already-authorized remote.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use the current nested checkout's verified HTTPS origin and exact gitlink SHA. | A moving branch would make the parent recipe source non-reproducible. |
| Keep the existing checkout and source unchanged. | The defect is missing parent metadata; recipe behavior and the upstream pin are not part of this fix. The existing checkout is normalized with Git submodule tooling without changing source files. |
| Do not change recipe migration status. | Metadata repair does not execute or validate any Android recipe action. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| `git submodule status` reported no mapping for `runtimes/android-cleanad`. | Add the verified `.gitmodules` entry, absorb the existing Git directory, initialize the checkout, and validate the pinned status. |
