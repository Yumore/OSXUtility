# Task Plan: Rust Migration Batch 27 - Kudu Hardware Sensors in Material Monitoring

## Goal
Expose the already implemented Windows Kudu temperature and disk-health providers from the unified Material Monitoring page, keeping the reads asynchronous, localized, and limited to Windows builds.

## Next Step
Commit code and documentation separately, push under the standing authorization, and verify the final remote/worktree state. Continue the wider Rust migration afterward; Windows target and runtime/UI validation remain open.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Verify Batch 26 remote state and worktree.
- [x] Confirm the old Kudu monitor exposes WMI temperature/disk-health data and `app-unified` has no route to the provider.
- [x] Confirm the existing Windows provider calls are read-only and the unified Monitoring page already hosts platform-specific cards.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Put Windows-only sampling state in a dedicated panel and route it through the existing Material Monitoring page.
- [x] Keep each read off the UI thread and preserve three-language labels.
- **Status:** complete

### Phase 3: Implementation
- [x] Add asynchronous temperature polling at the upstream five-second success/15-second error cadence.
- [x] Load disk health asynchronously on page entry and provide a manual refresh action.
- [x] Show CPU/GPU temperatures and disk health in Material cards without triggering drivers or disk mutations.
- **Status:** complete

### Phase 4: Verification
- [x] Independently review the integration, UI states, localization, and threading.
- [x] Check changed-file Rust formatting, whitespace, plan validity, and locked offline host compilation; do not run tests unless requested.
- [x] Verify Windows target availability and report target/UI/runtime evidence separately.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing demand/logger and planning records.
- [ ] Commit code and documentation separately, push under the standing authorization, and verify remote head/worktree.
- **Status:** in_progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Use a separate Windows-only panel and reuse the existing provider rather than duplicate WMI queries in the generic snapshot sampler. | Keep platform behavior isolated and avoid slowing unrelated overview sampling. |
| Schedule repaint while work is pending and at the next temperature deadline. | Keep the async UI responsive even when general monitoring auto-refresh is disabled. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial source lookup used stale `apps/app-unified` paths. | Re-ran discovery under the repository's `runtimes/app-unified` source tree. |
| `rustup` is unavailable and Windows Rust target libraries are absent. | Checked target-library directories with `rustc`; recorded that Windows-only code cannot be target-compiled here. |
| Recursive `rustfmt --check` reported pre-existing module-order and formatting differences outside changed code. | Ran formatter checks on the changed panel, monitoring UI, and language files individually; manually reviewed the small `main.rs` wiring hunks. |
| An early patch context did not match the formatted panel. | Re-read the exact lines and applied the localized change with the correct context. |
| The first Git fetch used an SSH proxy that closed its local connection. | Retried with an invocation-scoped `GIT_SSH_COMMAND` disabling ProxyCommand/ProxyJump; fetch succeeded and confirmed `origin/main` remained at the verified baseline. |
