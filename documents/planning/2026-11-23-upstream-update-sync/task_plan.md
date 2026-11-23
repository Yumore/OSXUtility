# Task Plan: Audit and Port Upstream Updates

## Goal
Inventory maintained upstream sources pinned or vendored in the repository, compare them with authoritative release state, port applicable updates through the existing Rust architecture, and record versions, licenses, and validation limits.

## Current Status
The upstream inventory and disposition are complete. pi-rust and the Mole installer pin are synchronized. Rust compile checks and independent review pass; the task changes are committed and pushed to the configured remote.

## Phases

### Phase 1: Requirements & Discovery — complete
- [x] Interpret the request as a repository-wide upstream update inventory plus applicable Rust ports.
- [x] Create task records under `documents/planning/2026-11-23-upstream-update-sync/`.
- [x] Inventory submodules, Cargo pins, source manifests, rolling downloads, and third-party notices; confirm starting branch/worktree.
**Status:** complete
### Phase 2: Planning & Structure — complete
- [x] Verify official current release state for maintained feature sources.
- [x] Classify updates as synced, already present, no changed data, runtime-managed, or deferred for migration/safety parity.
**Status:** complete
### Phase 3: Implementation — complete for applicable updates
- [x] Upgrade all 11 pi-rust dependencies and the vendored `rpi-cli` snapshot to v0.27.1; preserve the local diagnostics injection adapter.
- [x] Pin Mole new-install flow to v1.74.0 without replacing existing user installations or invoking cleanup.
- [x] Update Cargo lock, license notices, upstream mapping, and task log.
- [x] Record outstanding Kudu macOS firewall and Android CleanAD mapping gaps without importing non-Rust source or enabling device writes.
**Status:** complete
### Phase 4: Testing & Verification — complete
- [x] Run offline Rust compile checks for `app-agent` and `app-unified`.
- [x] Validate the locked dependency graph, formatting, vendored-source delta, and final worktree diff.
- [x] Independently review all modified code, source pins, licensing, and unchanged safety boundaries.
**Status:** complete
### Phase 5: Delivery — complete
- [x] Commit only this task's reviewed changes.
- [x] Push the resulting commit under the user's prior explicit push authorization.
- [x] Verify local and remote revision state and report remaining upstream gaps.
**Status:** complete

## Decisions
| Decision | Rationale |
|----------|-----------|
| Do not replace Rust feature implementations with upstream Python, TypeScript, shell, or PowerShell applications. | Their schemas, safety gates, platform contracts, and user flows differ from the Rust host.
| Keep Android CleanAD recipes non-executable until each new source step has Rust page/control, protection, backup/rollback, and device validation coverage. | The current catalog is diagnostic-only and the new release has not been mapped step-by-step.
| Sync the Mole fixed release only for new installations. | The current integration intentionally recognizes an installed executable and does not silently replace it.
| Preserve all upstream licenses, attributions, immutable source commits, and the app-specific diagnostics wrapper. | The synced code is distributed as a modified MIT-licensed upstream integration.

## Errors Encountered
| Error | Resolution |
|-------|-----------|
| Direct multi-repository `git ls-remote` requests hung; GitHub API open requests were unavailable. | Verified official GitHub release and commit pages; fetched pi-rust by immutable SHA for source comparison. |
| Initial planning note patch used stale text and the first pi-rust demand-header replacement did not match. | Re-read the current files and used exact, line-scoped updates; no partial edits were written by the failed patch. |
