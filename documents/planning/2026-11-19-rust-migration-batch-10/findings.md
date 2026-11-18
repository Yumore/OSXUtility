# Findings & Decisions

## Requirements

- Continue whole-project migration to Rust and the existing egui + Material UI.
- Keep Simplified Chinese, Traditional Chinese, and English localization, with platform-specific behavior selected by build/runtime detection.
- Do not remove Swift/Python/C#/PowerShell/JS/TS sources before full parity and reachability review.
- Record changes in existing `documents/` demand, logger, and planning records.
- Do not run tests unless the user asks.

## Research Findings

- The POSIX malware scanner reads validated Kudu exclusions from the shared settings provider. A delegated source check found that the unified Material Kudu settings panel already edits the same `exclusions` array on POSIX, so this is not a valid gap and that lane has been reassigned to another POSIX feature audit.
- Pinned pi-rust double-Esc action defaults to `tree`, accepts `tree`/`fork`/`none`, and handles exact interrupt-key events while idle with empty editor text within 500 ms. The Rust UI setting and action handler now match exact unmodified Esc, count key-repeat/down events, and handle multiple key-downs in one egui frame. Egui provides no per-event timestamps; a UI stall could merge events whose real separation exceeded 500 ms. Independent review found no blocking issue; compilation remains pending.
- Python Cleaner Plus and Kudu JS/TS parity tasks must select a concrete behavior after checking existing Rust implementations and reachability; extension counts alone are not migration gaps.
- Cleaner Plus disk-space worker disconnection was a confirmed diagnostic gap: the Rust page already preserves task status and deletion invalidation but omitted the path-free Activity session diagnostic used for worker failures elsewhere. The Python Toolbox wrapper reports unhandled worker exceptions; this Rust branch now records a sampled fixed message without copying exception/path data.
- The Kudu settings panel already edits POSIX exclusions through the shared settings provider; do not treat that feature as pending.
- Upstream Kudu Privacy Traces spans Windows, macOS, Linux, and shell-history/registry domains. The confirmed new gap selected here is only the Windows subset that scans direct `.lnk` children in Windows Recent and Office Recent; no Rust target existed. The Rust implementation keeps these candidates opt-in and uses the existing session-bound cleaner. Jump Lists, pinned items, registry MRU, macOS/Linux recent/quarantine, and shell history remain outside this slice. Root review found the generic Material list displayed only the first 300 items while bulk selection skipped this opt-in category; localized per-target pagination now makes every candidate individually selectable. Review also verified that the existing receipt provider strips item paths before persistence when path logging is disabled.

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
