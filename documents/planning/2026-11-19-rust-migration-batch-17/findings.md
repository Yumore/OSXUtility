# Findings & Decisions

## Requirements
- Continue the active whole-project Rust migration, preserving egui + Material UI, cross-platform behavior, zh-CN/zh-TW/en localization, and the legacy-source cleanup gate.
- Do not add or run tests unless explicitly requested; keep host compilation distinct from target/runtime validation.

## Research Findings
- `main` and `origin/main` both point to `f24fb2660d6b799409ed7ec8fe419aff246fe581`; the worktree was clean before this plan.
- Batch 16 audited Windows privacy MRUs, macOS quarantine SQLite, Pi durable SQLite, and Pi loader diagnostics; those gaps remain open with blockers documented in the prior plan and demand records.
- Current tracked source counts by explicit suffix group are Rust `.rs` 724, JS/TS `.js/.mjs/.cjs/.jsx/.ts/.tsx/.mts/.cts` 553, PowerShell `.ps1/.psm1/.psd1/.ps1xml/.pssc` 229, Python 3, shell `.sh/.bash` 4, cmd/batch 1, Swift 0, C# 0. Counts are not feature-completion percentages and differ from older notes using narrower suffix groups.
- The pinned `rpi-cli` TUI dispatches `EventTag::EditorChange` from its editor-state update path only if handlers are registered. The Material composer does not currently dispatch this hook.
- Cleaner Plus `CleanPage` path cells expose copy/open/reveal actions at `scripts/cCleanerPlus/upstream/main.py:11198-11217`; the Rust rule manager did not have a corresponding menu.
- Pinned Kudu v3.8.0 (`f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT) calls `publisherTrust` for signature scanning and skips YARA only at `Full` trust; app-core already contains the same exact-component vendor trust policy.
- Android fixed source is MIT commit `ed1cef11e955262caef20a4a90a7c7fe933f816c`; upstream `tool/run.py::dispatch` handles help based on the first argument, while Rust previously rejected trailing help arguments.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Root owns shared localization and Pi Material hook integration. | Keeps shared UI text and app-agent/UI event plumbing out of overlapping child edits. |
| Children own distinct Cleaner Plus, POSIX Kudu, and Android CLI feature slices. | Allows the requested parallel migration while avoiding same-file edits. |
| Preserve old and upstream source until per-feature parity and reachability checks pass. | Full project parity is not established. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `resolve-plan-dir.sh` returned no path because this repository stores plans under `documents/planning/`. | Read the completed Batch 16 plan via `documents/planning/.active_plan` and use explicit project planning paths. |

## Resources
-
