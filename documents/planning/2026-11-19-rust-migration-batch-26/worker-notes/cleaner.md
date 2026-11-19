# Cleaner Plus parity lane

## Scope reviewed

Compared the retained Python `SchedulePage` handlers at `scripts/cCleanerPlus/upstream/main.py:9703-9730, 9787-9819, 9863-9950` with `runtimes/app-unified/src/features/automation/scheduled_cleanup_ui.rs`.

## Result

The current Rust Material page already supports the daily/weekly/hourly/minute/logon schedules, intervals and weekdays, selected cleanup features, standard uninstall configuration, create/update, legacy conversion, refresh, run-now, delete and existing log viewing. The source exposes corresponding Rust actions and schedule constructors in `scheduled_cleanup_ui.rs:24-43, 560-624, 752-772, 894-911, 963-984, 1139-1178`.

The older horizontal-navigation preference remains intentionally absent because the user requires navigation aligned on the left. Existing demand history records that Cleaner settings and the main schedule flow were compared previously. No safe additional source-proven Cleaner Plus code gap was found in this bounded lane; no Rust source or locale changed.

## Validation and limits

This was a static source/interface review only. No tests, build, Windows target, UI or Task Scheduler operation was run. Python, PowerShell and upstream sources remain retained because other workflows and whole-repository reachability audits are incomplete.
