# Findings & Decisions

## Requirements

- The shared Kudu App Space UI exposes an explicit close-browser checkbox before selected cleanup.
- POSIX must honor that request rather than reject it or silently ignore it.
- Match Kudu's platform-specific process names exactly, limit signaling to the launching user, use a bounded graceful signal, and report process results.

## Research Findings

- Kudu v3.8.0 Darwin uses `/usr/bin/killall` on an exact allowlist including Safari, Chrome, Firefox, and Arc; Linux uses `/usr/bin/pkill -x` on an exact allowlist including Chrome, Firefox, Brave, and Edge.
- Both upstream implementations ignore per-name errors and bound each command at five seconds; neither escalates to SIGKILL.
- The shared result already provides `browser_processes_terminated` and `browser_process_termination_failures`.
- Workspace `sysinfo` 0.40.1 is already locked and can provide process IDs, names, start times, and user IDs on POSIX.

## Safety Decisions

- Signal only allowlisted exact names owned by `getuid()` (the launching user), even if the application runs with elevated effective privileges.
- Re-read each process before SIGTERM and require the same PID/start time/name/owner snapshot.
- Use SIGTERM and wait at most five seconds; do not force-kill remaining processes.

## Resources

- `scripts/kudu/upstream/src/main/platform/darwin/browser.ts`
- `scripts/kudu/upstream/src/main/platform/linux/browser.ts`
- `runtimes/app-platform-posix/src/features/cleanup/kudu_system_cleaner.rs`
- `runtimes/app-core/src/features/cleanup/kudu_system_cleaner.rs`
