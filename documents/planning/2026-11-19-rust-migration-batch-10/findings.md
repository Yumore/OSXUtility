# Findings & Decisions

## Requirements

- Continue whole-project migration to Rust and the existing egui + Material UI.
- Keep Simplified Chinese, Traditional Chinese, and English localization, with platform-specific behavior selected by build/runtime detection.
- Do not remove Swift/Python/C#/PowerShell/JS/TS sources before full parity and reachability review.
- Record changes in existing `documents/` demand, logger, and planning records.
- Do not run tests unless the user asks.

## Research Findings

- The POSIX malware scanner reads validated Kudu exclusions from the shared settings provider. A delegated source check found that the unified Material Kudu settings panel already edits the same `exclusions` array on POSIX, so this is not a valid gap and that lane has been reassigned to another POSIX feature audit.
- pi-rust double-Esc action preference and handler are currently uncommitted in three agent UI/localization files and require independent review and compilation.
- Python Cleaner Plus and Kudu JS/TS parity tasks must select a concrete behavior after checking existing Rust implementations and reachability; extension counts alone are not migration gaps.
- Cleaner Plus disk-space worker disconnection was a confirmed diagnostic gap: the Rust page already preserves task status and deletion invalidation but omitted the path-free Activity session diagnostic used for worker failures elsewhere. The Python Toolbox wrapper reports unhandled worker exceptions; this Rust branch now records a sampled fixed message without copying exception/path data.
- The Kudu settings panel already edits POSIX exclusions through the shared settings provider; do not treat that feature as pending.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Keep Kudu POSIX exclusion UI on the existing shared provider | The current Material panel and POSIX scanner already use the same validated `exclusions` setting. |
| Require each worker to implement at most one confirmed behavior gap | Keep each lane bounded and reviewable. |
| Preserve legacy source trees | The user's cleanup gate requires complete migration first. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Active planning pointer named the just-completed POSIX scan batch | Created this new batch plan under the required `documents/planning/` root and switched the pointer. |

## Resources

- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/demands/2026-11-15-pi-rust-full-integration.md`
- `documents/planning/2026-11-13-rust-migration/`
- `scripts/cCleanerPlus/upstream/main.py`
- `scripts/kudu/upstream/`
