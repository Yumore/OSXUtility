# Progress Log

## Session: 2026-11-19

### Current Status
- **Phase:** complete
- **Started:** 2026-11-19

### Actions Taken
- Verified Batch 17 commits are pushed and the worktree is clean at `7b9997b5407b7daf80b5bb75c6bf212976a4ce0f`.
- Started four source-disjoint Batch 18 lanes for Windows MRUs, macOS quarantine SQLite, Pi durable session storage, and Pi extension loader diagnostics.
- Confirmed the upstream Pi public preparation API uses `NullDiagnostics` and hides most `PreparedExtensions` fields; the lower-level loader supports a sink but bypassing preparation may violate required app lifecycle guarantees.
- MRU, quarantine SQLite, and durable history reviews found no safe direct reuse path; their missing snapshot/VFS/canonical-history contracts are recorded in `findings.md`.
- POSIX custom HISTFILE, XBEL/KDE, and Finder recent-list feature sets otherwise match upstream. Supporting in-home symlink parents would require fd-anchored resolution, so it remains unchanged pending that primitive.
- Android CLI `adapt` now prints bounded local help and succeeds for no args/`-h`/`--help`, matching upstream without advertising device actions; committed as `044579ce`.
- Fixed the original Overview loading request: while the initial application inventory is pending and no prior list exists, the visible overview now shows a spinner and the existing localized scan label instead of a false zero count. A refresh with prior results retains the current count.
- Windows Kudu scanner phases 2–7 were source-compared; no safe unimplemented stage was found, so that lane has no source change.
- Cleaner Plus Large Files skip tooltip commit `3409c683` was independently checked against Rust `should_skip_large_file`, the Windows NTFS scanner, and upstream Python constants. `.sys` is always skipped; the checkbox controls the listed dump and VM image names/extensions. The three language strings match those rules.

### Validation
- Targeted Rust 2021 `rustfmt --check` passed for Android CLI, Overview UI, and Cleaner Plus Large Files UI; `git diff --check` passed.
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS host with existing Android integration/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings.
- A combined `cargo check --locked --offline --jobs 6 -p app-unified -p app-cli` failed while compiling existing `app-platform-windows` on macOS: Windows-only APIs were visible on the host and `kudu_recovery.rs` had a duplicate `unprotect_legacy_body` definition. This was outside the three changed Rust files and was not modified here.
- No tests, runtime scans, registry writes, quarantine DB access, or session mutations have been run. No Windows/Linux target build or desktop UI runtime validation was performed.

### Pending
- No Batch 18 work remains. Continue the active project-wide migration in Batch 19.

### Delivery
- Committed Batch 18 code and documentation separately; pushed all four commits.
- Verified `HEAD == origin/main == 1781524eedc563f14fb69b361cf15f2f20307270`; worktree was clean.
