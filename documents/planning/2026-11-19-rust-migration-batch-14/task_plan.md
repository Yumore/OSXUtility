# Task Plan: Four-Way Rust Migration Batch 14

## Goal
Continue migrating first-party features into the Rust unified app while preserving the egui + Material UI, platform-aware behavior, and Simplified Chinese, Traditional Chinese, and English. Keep legacy sources until parity and reachability reviews pass.

## Next Step
Implement or verify four distinct gaps: Linux Zypper package search, Cleaner Plus system-drive scan parity, safe macOS quarantine database handling, and clickable links in Pi Material transcripts. Root owns shared language tables, demand/logger updates, independent review, final checks, commits, and push.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the active project-wide Rust migration objective and legacy cleanup gate.
- [x] Confirm Batch 13 is pushed and the worktree is clean at `5ffd90b1`.
- [x] Select disjoint workstreams based on documented gaps: Zypper, Cleaner system-drive scan behavior, Kudu macOS quarantine events, and Pi Markdown links.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign separate source ownership and keep shared translations, documentation, and final integration with root.
- [x] Preserve existing source/license records; do not remove Python, PowerShell, TypeScript, or upstream files.
- **Status:** complete

### Phase 3: Implementation
- [x] Linux package catalog search: add a separate Zypper search backend and display-only results; leave inventory/install/uninstall routing unchanged.
- [x] Cleaner Plus: align duplicate scan roots with Python's C: exclusion and the runtime Windows system-drive protection while preserving per-candidate deletion guards.
- [x] POSIX Privacy Traces: audit the upstream macOS quarantine-event SQLite workflow and current provider contract; no safe identity-anchored cancellable SQLite/VFS operation fits the current retained-directory-fd contract, so document the precise gap and do not add the path-racy subprocess.
- [x] Pi Material transcript: audit link metadata availability; the pinned renderer exposes only ANSI text without semantic spans, so document the required upstream API and keep links non-clickable until safe attribution is possible.
- [x] Keep legacy sources until full feature parity and reachability reviews pass.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review changed source and report any cross-platform behavior that cannot be checked on macOS.
- [x] Run `git diff --check` and a targeted `linux_search.rs` rustfmt check; inspect whole-file rustfmt findings and preserve unrelated pre-existing formatting drift.
- [x] Run one locked/offline macOS `app-unified` Cargo check after integration.
- [x] Update and validate the current migration plan.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing migration demand, Pi demand, and relevant logger/source audit.
- [x] Commit completed features separately and keep documentation in its own commit.
- [x] Push using standing authorization and verify remote head/worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Root owns shared localization, project documents, review, and delivery | Avoid collisions in common integration points while lanes work in independent feature files. |
| Quarantine-event work is conditional on a safe complete operation contract | SQLite secure-delete/WAL/locking behavior must not be approximated with a cosmetic candidate row. |
| Zypper search must not imply package inventory/install/uninstall support | Current Linux package-manager abstraction exposes broader operations and must not overstate capability. |
| Preserve legacy files | Full project parity and source reachability review remain incomplete. |

## Review Notes
- Independent source review found no issue in the changed hunks; cross-platform runtime behavior remains unverified without Windows/Linux hosts.
- Feature commits created: `f00e30a3` (Cleaner system-drive roots), `08d39b55` (Zypper search), and `baf7877f` (migration documentation and batch plan). They were pushed to `origin/main`; local and remote both resolved to `baf7877fe1f57182efe58813027591ff581dca49`, with a clean worktree.
- Batch 13 resolved multi-root duplicate groups but retained a documented mismatch: Python hides the Windows system drive from its drive selector; Rust still permits system-drive scanning while blocking trash actions.
- The Rust Linux package catalog currently searches APT, DNF, and Pacman; the existing demand explicitly leaves Zypper pending.
- The Pi demand records Markdown links as display-only; any new activation must validate schemes and remain a user click.
- macOS `LSQuarantineEvent` cleanup remains pending; require upstream behavior/source verification and safe SQLite mutation semantics before implementation.

## Errors Encountered
| Error | Resolution |
|-------|------------|
| The earlier external AntiDefender workspace path is unavailable in this checkout | Use current repository sources, tracked provenance records, and verified upstream references. |
