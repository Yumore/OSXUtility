# Progress Log

## Session: 2026-11-19

### Current Status
- **Phase:** 5 - Delivery
- **Started:** 2026-11-19

### Actions Taken
- Re-scoped Batch 35 from Machunt deep scan, already implemented in `ed636dcc`, to Windows Kudu registry MRU.
- Verified the pinned Kudu v3.8.0 contract: eight HKCU lists with exact name/type filters, selective direct leaf sublists, and order values deleted last. Excluded Jump Lists, ShellBags, UserAssist, Timeline, Recall, and clipboard history.
- Added a shared app-core provider/model and adapted the POSIX implementation without changing its descriptor-relative file identity checks.
- Added the Windows provider and wired the existing Material privacy-traces panel into Windows cleanup navigation.
- Added bounded registry snapshots, opaque IDs, explicit confirmation, backup-before-mutate, exact post-backup comparison, per-value revalidation, partial-failure handling, and post-delete snapshot verification.
- Added allow-listed `reg.exe export` backups to the existing recovery store, with per-user HKCU SHA-256 seals for privacy-trace exports. Recovery Centre import retains its administrator requirement.
- Added the Windows labels and descriptions in Simplified Chinese, Traditional Chinese, and English.
- No legacy source files were removed.

### Verification
| Check | Result |
|-------|--------|
| Locked offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` | Passed; existing dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. |
| Focused `rustfmt --check` for new app-core and Windows provider leaf files | Passed after formatting the new Windows snapshot buffer changes. |
| Static localization check for the 11 added keys | Passed; each key has three translations and matching placeholders. |
| `git diff --check` | Passed. |
| Automated tests | Not run; not requested. |
| Windows target compile | Not available: `x86_64-pc-windows-gnu` standard library is not installed. A macOS host attempt to compile the Windows adapter fails on expected Windows-only standard-library APIs and is not a valid Windows check. |
| Windows UI/runtime/registry operation | Not run. |

### Independent Review
- Reviewed the registry bounds, key allowlist, exact name/type checks, backup export scope, cleanup ordering, cancellation/process termination, per-user seal behavior, UI platform gates, and candidate result handling.
- Changed registry scan buffers to be reused across all direct subkeys in a group, avoiding repeated 1 MiB allocation for every value/key.
- Added post-delete list verification for groups that do not have ordering metadata, preventing a stale success result if new values appeared during cleanup.
- Review found no remaining in-scope issue. Windows-only behavior still needs a Windows target build and runtime verification.

### Errors
| Issue | Resolution |
|-------|------------|
| Windows GNU Rust target standard library is missing. | Kept Windows target compilation and runtime validation explicitly unverified; used only host Cargo and static checks. |
| Cargo `check` does not accept Gradle's `--no-parallel` flag. | Re-ran the locked offline check with Cargo's supported `--jobs 6` option. |
