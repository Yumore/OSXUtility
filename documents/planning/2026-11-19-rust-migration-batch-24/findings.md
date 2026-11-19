# Findings & Decisions

## Requirements
- Continue the active Rust migration with egui + Material, system/light/dark themes, left-aligned navigation, and zh-CN/zh-TW/en localization.
- Preserve runtime/platform behavior and safety; do not remove legacy/upstream sources until full parity and reachability audits pass.
- No tests unless explicitly requested. Host, target, runtime, UI and device evidence must be reported separately.

## Research Findings
- Batch 23 is pushed and closed at `3c5d9b96`; `main` and `origin/main` matched with a clean worktree at the start of Batch 24.
- Current tracked source counts: Rust 726, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift 0, C# 0. Counts include upstream/packaged code and are not completion percentages.
- Batch 23 closed Pi `/thinking`/`/compact`, Cleaner default/name/path rule sorting, and Android developer-option guidance. Remaining known gaps include Cleaner size sorting, other Pi built-ins/full help, Windows CLI target compilation, platform-specific SQLite/MRU safety contracts, and legacy reachability/deletion review.
- Rust size-estimate results carry `name`, `path`, `kind`, file count and byte count. Python's estimate cache identity also includes glob pattern; check whether the Rust provider/result preserves enough identity before joining estimates to rule rows.
- Pi Material already presents aggregate usage and an expandable details view; compare pinned `/usage` semantics before adding an action.
- Pinned Pi `/usage` obtains usage stats, cumulative totals, and a snapshot, then renders message/token/cost/cache ratio and last cumulative input/output plus lane/leaf/active operation. Material already displays aggregate `ChatUsage` and has an explicit `request_usage_details()` path for the remaining fields; the migration candidate is only a command to open/trigger this existing view, with ephemeral sessions kept limited to their current summary.
- Android CLI's next exact `quickapp check` difference is privacy-sensitive: Python implicitly reads recent app-usage counts and exposes `hap://` component names, while Rust deliberately avoids usage reads by default and offers bounded counts only via explicit `android quickapp usage`. Python also prints raw device serials; Rust redacts them. No source change is appropriate without a separately authorized change to those privacy defaults.
- The Cleaner size-estimate join requires the complete `ccleaner_rule_identity` (name/path/kind/pattern), not normalized result paths alone. The worker is threading that identity through estimate results before connecting the size view to rule rows; stale results must be cleared on rule-set changes/cancellation.
- Batch 24 Pi implementation maps `/usage` to the existing usage foldout and `request_usage_details()` generation-checked request. The command is reserved from extension/resource collisions, accepts the upstream ignored arguments, preserves attachments, and reports no-summary/ephemeral limits. Current aggregate freshness remains event-driven; ephemeral cumulative details remain unavailable.
- Batch 24 Cleaner implementation now adds the missing size column and descending-default size sort with ascending/descending header toggles. It reuses the current estimate report by full rule identity, clears data and cancels/discards stale generations on rule-set changes, and retains cancelled partial estimates. No second scan or persisted-order mutation is introduced.
- Batch 24 Android lane made no source change: source review found default `quickapp check` would expose usage counts and raw handler identifiers; Rust's explicit `quickapp usage` and redacted device IDs preserve a stronger privacy boundary. This is a documented intentional divergence pending any explicit user request to relax it.
- Final verification: changed Rust files pass Rust 2021 formatting checks, `git diff --check` passes, and macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passes. Full-file formatting for `cleanup_ui.rs` still reports existing differences outside this batch's hunk. No tests, Windows/Linux target builds, desktop UI or runtime checks were run.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Keep all worker changes disjoint; root owns shared locale, docs, integration, review and delivery. | Avoid conflicts and preserve one consistent localized catalog. |
| Only join size results by an unambiguous stable rule identity. | Incorrect estimates could sort or misrepresent different cleanup rules. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
-
