# Task Plan: Four-Way Rust Migration Batch 13

## Goal
Continue migrating reachable first-party functionality into the unified Rust app. Keep the egui + Material UI, platform-specific capability detection, and zh-CN/zh-TW/en behavior. Preserve legacy sources until parity and reachability reviews pass.

## Next Step
Batch 13 is complete. Continue the project migration in a subsequent batch using the remaining documented legacy-source and platform parity gaps.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Carry forward the active project-level migration objective and legacy-source cleanup gate.
- [x] Confirm the pushed baseline is `2c5fea6f` with a clean worktree.
- [x] Select four disjoint migration lanes: POSIX Privacy Traces, Windows Privacy Traces, Cleaner Plus Python parity, and pi-rust editor parity.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign each lane narrow source boundaries and keep shared UI translations, shell wiring, and project documents with root.
- [x] Preserve the upstream Kudu v3.8.0/MIT and pinned pi-rust provenance in existing demand records.
- **Status:** complete

### Phase 3: Implementation
- [x] POSIX lane: migrate home-contained custom `HISTFILE` scanning through retained directory descriptors and the existing no-follow/file-identity checks; leave SQLite quarantine cleanup pending because it requires a richer operation model.
- [x] Windows lane: verified Recent/Office Recent direct `.lnk` scans, unselected candidates, explicit confirmation, identity checks, and recycle-bin cleanup through the existing Kudu system-cleaner/App Space flow. No duplicate provider was added.
- [x] Cleaner Plus lane: migrate Python More Clean's multi-root duplicate scan into Rust, including cross-root groups and per-candidate revalidation. Zero-byte files are excluded and the shared 30-second deadline is checked during large directory walks.
- [x] pi-rust lane: confirm yank-pop/character-jump parity and migrate the missing pinned-upstream `@file` autocomplete interaction into the Material Agent chat, including bounded background scanning, scoped recursion, keyboard selection and selected-row scrolling.
- [x] Keep Python/TypeScript/PowerShell upstream and compatibility sources until the complete migration and reachability gate is met.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Independently review the four lane diffs for missing scenarios, regressions, and scope creep; added selected-row auto-scroll and documented the Windows system-drive behavior difference.
- [x] Run targeted format and diff checks; no tests were run.
- [x] Run locked/offline macOS host Cargo check after integration; no Windows/Linux target build was run.
- [x] Record cross-platform and UI behavior that could not be verified on the macOS host.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the existing Rust migration demand, Pi demand, Cleaner/POSIX logger, and the ongoing legacy-source audit/logger.
- [x] Commit each completed feature slice separately and commit the batch notes after review.
- [x] Push under standing authorization and verify `HEAD` equals `origin/main` with a clean worktree.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Root owns shared language tables, UI routing, migration records, final review, and delivery | Avoid collisions in common integration points while agents work on separate provider/feature files. |
| A lane may report a verified no-op if the claimed gap is already implemented or unsafe within existing contracts | Keeps behavior accurate and avoids speculative feature changes. |
| No legacy source deletion in this batch | Full feature parity and external reachability review remain incomplete. |

## Review Notes
- The prior demand text contained inconsistent claims about Windows Privacy Traces; current Rust source confirms the Recent/Office Recent direct `.lnk` path is already integrated. Root will correct the later stale pending statement.
- The POSIX provider exposes only opaque IDs, caps candidates, and revalidates inode identity before mutation; new behavior must preserve that contract.
- The only installed Rust target previously observed was `x86_64-apple-darwin`; recheck before cross-platform validation.
- The multi-root scan uses one shared 200,000-entry/30-second budget and rejects zero-byte files; Windows system-drive paths remain scannable but cannot be moved to trash, unlike Python's hidden C-drive selector.
- Agent `@file` completion only runs in an explicitly trusted workspace, skips symlinks and sensitive names, and bounds results; it does not read file contents. A single filesystem call may delay cancellation, and the path check has a narrow local TOCTOU window.
- Final `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on the macOS host; existing Android integration/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests or GUI/platform runtime checks were performed.

## Errors Encountered
| Error | Resolution |
|-------|------------|
| A prior agent task name could not be reused | Started the Cleaner Plus lane with a unique task name. |
| Agent concurrency limit initially delayed the fourth child | Started the pi-rust editor lane when the POSIX lane completed. |
| Four feature/document commits were created and pushed: `ac03216c`, `5c0d92ed`, `83b17d00`, `b54a74a2` | `origin/main` advanced to `b54a74a2278f0811157a4224b66105966bd18018`; clean worktree confirmed. |
