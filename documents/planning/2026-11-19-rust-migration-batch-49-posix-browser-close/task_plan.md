# Task Plan: Rust Migration Batch 49 - POSIX Browser Close

## Goal

Honor the App Space user's explicit close-browser selection on macOS/Linux before recycling selected Kudu system-cleaner candidates, matching Kudu's exact process-name policy and reporting per-process results.

## Next Step

Continue the documented Kudu, pi-rust, and legacy-source migration gaps in the next batch.

## Current Phase

Complete

## Phases

### Phase 1: Requirements & Discovery
- [x] Compare Kudu Darwin/Linux browser names and termination behavior.
- [x] Inspect the shared provider result fields and POSIX process APIs.
- [x] Require explicit opt-in, current-user ownership, exact process names, and a bounded graceful termination attempt.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Use `sysinfo` process snapshots and SIGTERM; do not force-kill after timeout.
- [x] Verify PID/start-time/name/owner again before signaling to reduce PID-reuse and cross-user risk.
- [x] Return closed-process and failure details through the existing execution result.
- **Status:** complete

### Phase 3: Implementation
- [x] Add macOS/Linux exact browser process names and bounded termination handling.
- [x] Include per-process outcomes in the existing Kudu cleanup result.
- [x] Add the shared `sysinfo` dependency to the POSIX provider.
- [x] Update the migration demand and logger.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust 2021 formatting, `git diff --check`, and planning validation.
- [x] Check for existing Cargo work, then run one locked offline macOS host check.
- [x] Independently review opt-in, owner/name/PID validation, timeout, and no-force-kill behavior; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Complete the plan and report remaining platform-validation limits.
- **Status:** complete

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Signal only exact allowlisted browser process names owned by the launching user. | Avoid substring matches and avoid terminating other users' sessions when the app runs elevated. |
| Send SIGTERM and wait up to five seconds without escalating to SIGKILL. | Matches Kudu's graceful terminate request and bounded command timeout without adding forced process termination. |
| Recheck PID, start time, exact name, and user before signaling. | Reduce accidental action against a reused PID or changed process. |

## Notes

- Upstream Kudu v3.8.0 uses `/usr/bin/pkill -x` on Linux and `/usr/bin/killall` with exact names on macOS; both ignore per-name failures and do not escalate to SIGKILL.
- This slice covers the opt-in App Space checkbox only. It does not close browser helpers whose process names are not in Kudu's allowlist.
