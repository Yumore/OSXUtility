# Findings & Decisions

## Requirements
- Continue the user-authorized Rust migration with egui + Material UI and simplified Chinese, traditional Chinese, and English.
- Keep platform safety contracts and preserve legacy/upstream code until parity and reachability are complete.
- Do not run tests unless requested; separate host compile evidence from target, runtime and UI validation.

## Research Findings
- Batch 25 is pushed at `a2d99b51`; local and remote `main` matched with a clean worktree at the start of Batch 26.
- Current tracked source inventory remains Rust 726, JS/TS-family 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift 0, C# 0. Counts include upstream/packaged source and are not a completion percentage.
- Batch 25 added Pi `/copy`; its Cleaner and Windows/macOS safety audits did not find a safe code change. Other Pi built-ins and product workflows remain open.
- Pi `/name` is backed by `ChatClient::set_session_name`, so the existing 128-character/control-character validation and async `SessionNameChanged` result path remain authoritative. Empty names, ephemeral sessions, saving state and attachments are handled by the Material router.
- Cleaner Plus SchedulePage actions already have a Rust Material route. The legacy sidebar orientation setting remains omitted to preserve the user's left-aligned navigation request.
- Windows CPU temperature provider now rejects zero sensor readings, matching upstream. A source search found no `KuduPerformanceMonitorProvider` route in `app-unified`; this is a provider parity fix only, and the Kudu monitoring UI remains unmigrated to Material.
- Linux Kudu firewall status collection is used by the upstream HealthReport/cloud-agent flow. The repository has no shared equivalent report/schema or aggregator; adding only a POSIX provider would create unreachable code and require a separate privacy decision for rule excerpts, so this behavior remains deferred.
- Final Batch 26 verification: Rust formatting and diff checks pass, and macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passes. Windows target standard library is not installed; the Windows-only provider code was not target-compiled. No tests, Windows/Linux runtime, desktop UI, or firewall checks were run.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use one implementation per source-disjoint lane and keep common localization owned by root. | Avoid merge conflicts and inconsistent language keys. |
| Preserve explicit confirmation and privacy defaults even when the legacy implementation is weaker. | Product parity must not weaken data safety. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Batch 25 evidence: `documents/planning/2026-11-19-rust-migration-batch-25/`.
