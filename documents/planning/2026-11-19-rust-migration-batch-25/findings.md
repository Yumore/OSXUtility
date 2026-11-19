# Findings & Decisions

## Requirements
- Continue the user-authorized full migration to Rust, preserving unified egui + Material UI and the existing three-language catalog.
- Keep platform-specific identity and data safety contracts; source-language parity alone does not justify a weaker default.
- Do not delete legacy/upstream sources until full behavior parity and reachability audits pass.
- Do not run tests unless explicitly requested; report compile, target, runtime and UI evidence separately.

## Research Findings
- Batch 24 is pushed at `fc3234da`; the remote and local `main` matched and the worktree was clean at handoff.
- Current tracked source inventory: Rust 726, JS/TS-family 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift 0, C# 0. Counts include upstream and packaged code and are not a migration completion percentage.
- Known open areas include additional pi-rust built-ins/help, Cleaner Plus source workflows, Windows registry MRU, macOS quarantine SQLite, and whole-repository legacy reachability.
- Pi `/copy` maps safely to the latest nonempty Material assistant message and existing `egui::Context::copy_text`; it cannot verify an OS clipboard write, so its notice reports that the request was sent.
- Cleaner Plus BigFilePage scan controls already match the unified Material page. Its default permanent-delete preference is intentionally not copied because Rust requires an explicit exact phrase; its horizontal/vertical sidebar setting conflicts with the user's left-navigation requirement.
- Windows MRU remains blocked by current admin-only backup/restore APIs, missing live group-identity validation, and missing group-level order/partial-result semantics. Jump Lists are excluded by pinned Kudu source because those stores include pinned items.
- macOS quarantine remains blocked because the current POSIX trace provider has no descriptor-anchored SQLite VFS for the main DB and sidecars and no distinct affected-row/checkpoint result contract. A path-based `sqlite3` reopen retains a replacement race even with `-nofollow`.
- Final Batch 25 check: the three changed Rust files pass Rust 2021 formatting checks, `git diff --check` passes, and locked/offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passes. No tests, Windows/Linux targets, desktop UI, clipboard, registry, or database operations were run.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Let an audit conclude with no code change when Windows/Mac safety contracts are not established. | Avoid unsafe registry or SQLite mutation paths. |
| Root owns the shared locale catalog and final changes. | Preserve consistency and avoid concurrent edits to common files. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- Batch 24 planning and evidence: `documents/planning/2026-11-19-rust-migration-batch-24/`.
