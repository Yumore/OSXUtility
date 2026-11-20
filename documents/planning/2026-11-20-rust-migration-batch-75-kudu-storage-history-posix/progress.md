# Progress Log

## Session: 2026-11-20

### Current Status
- **Phase:** 2 - Planning & Structure
- **Started:** 2026-11-20

### Actions Taken
- Revalidated `main == origin/main` at `db91911359c838a76d5e294fe35e9cd32b00b997`; the new Batch 75 worktree changes are local and uncommitted.
- Read `scripts/kudu/upstream/AGENTS.md` and revalidated upstream v3.8.0 Storage History against the Rust core contract and Windows-only app wiring.
- Completed a read-only POSIX safety audit: current path scanners cannot satisfy same-device mount and directory-replacement checks; the current settings path is not itself a secure initialized store.

### Validation
- The initial discovery checkpoint used source inspection only. Later focused Rust checks are recorded below.

### Status checkpoint
- Confirmed tracked-language inventory: Rust 758, JavaScript/TypeScript 553, PowerShell-family 227, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include support/upstream code and are not a completion percentage.
- Current baseline remains `main == origin/main` at `db919113`; local Batch 75 changes are uncommitted.
- Found long-lived Gradle JVMs; a follow-up process check found no active Gradle launcher, Cargo check/build/test, or rustc process before the Cargo check below.
- Batch 75 remains incomplete: the volume helper is unintegrated, no POSIX provider or Unix UI wiring exists yet, and macOS/Linux behavior is unverified.
- Defined the daily-capture safety rule: because POSIX idle and power probes are not implemented, daily capture must not run automatically there until both conditions can be verified.
- Implemented canonical no-symlink input validation in `posix_volume.rs` and added the missing `CString` import. `rustfmt` completed and `cargo check --locked --offline --jobs 6 -p app-platform-posix` passed on the macOS host; the helper is still unused and emits expected dead-code warnings. This does not compile the Linux target or validate macOS runtime behavior.
- Re-ran rustfmt and `git diff --check`, then reran the locked offline POSIX crate check after using `statvfs.f_bavail` for user-available bytes. Both passed on `x86_64-apple-darwin`; the same seven dead-code warnings remain because no provider consumes the helper yet. No tests or UI/runtime verification were run.
- Independent review: the helper rejects noncanonical/symlinked roots and non-local or unknown Linux filesystems, and uses runtime Linux mount IDs. Persisted volume-key stability across remount/reboot is still unproven, and no fd-relative scanner/provider exists; do not count this as POSIX feature parity or commit the batch yet.
- Error log: the first macOS compile after attempting to use Darwin `fsid_t.val` failed because this `libc` release does not expose that field. Rather than hash opaque/padded bytes, the implementation reverted to the already-compiling `st_dev` + filesystem + source candidate key, and leaves cross-reboot stability explicitly unproven. The focused macOS crate check then passed with expected unused-helper warnings.
- Added `mount_id_for_fd` using Linux `statx(STATX_MNT_ID)` and macOS `fstatfs` mountpoint identity. The macOS side compiles; Linux target compilation is still outstanding.
- Error log: the first formatter invocation caught an unterminated Rust character literal in the scanner's separator normalization. Corrected the literal before rerunning formatting and compilation.
- Error log: the first crate check found `File::by_ref` ambiguous because both `Read` and `Write` are imported. Qualified the call as `Read::by_ref` and removed an unused import before retrying.
- Implemented the POSIX provider contract, bounded/checksummed index and detail storage, private descriptor-relative store writes, cancellation state, Kudu exclusions/alerts, snapshot actions, and a descriptor-relative no-follow scanner with per-directory mount identity checks. Daily capture reports unsupported and does not poll.
- After correcting the two logged compile issues, `rustfmt` and locked offline `cargo check -p app-platform-posix --jobs 6` passed on macOS. The provider is not yet wired into the unified app, and Linux target compilation/runtime behavior remains unverified.
- UI integration audit: the Storage History enum case, nav entry, render arm, App field/construction, and periodic poll/event forwarding are all Windows-gated. Existing cleanup busy helpers reference Windows-only panels, so Unix wiring must use the common cleanup/security busy state without pulling in Windows fields.
- Environment note: `rustup` is not installed in this shell, so `rustup target list --installed` could not determine Linux target availability. The macOS check remains the only completed target check so far.
- Wired the POSIX panel into the Unix Cleanup tab, provider construction, hidden-panel polling, and automation event forwarding. Rustfmt passed after the initial wiring; the unified-app crate check has not yet run.
- Error log: the first unified-app check found the new panel field initializer still gated to Windows, so the macOS struct initializer omitted it. Widened the initializer cfg to match the field and provider construction.
- Re-ran the locked offline unified-app check on macOS after fixing the initializer: `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing dead-code and `block 0.1.6` future-incompatibility warnings remain. This verifies macOS host type-checking only; it is not a release build, UI runtime check, or Linux verification.
- Error log: one findings-file patch used stale wording and was rejected without changing the file. Re-read the current lines and applied the new UI dispatcher finding against the existing text.

### Latest Status Checkpoint
- Reapplied the intended tracked trait, POSIX module, UI, localization, and Unix app wiring after restoring broad rustfmt noise to the original baseline. The earlier formatter run had touched unrelated tracked modules; those unrelated formatting changes were discarded.
- Tightened the provider review: compare/export/open now read index and snapshot details under one store lock; export uses a private atomic temporary file; snapshot detail must match the indexed summary; generated IDs include a process-local sequence and PID.
- Added regular-file mount-ID checks in addition to directory mount checks. Non-UTF-8 entry names now force a partial snapshot.
- Replaced provisional volume keys with persistent UUID resolution: macOS uses Core Foundation's persistent volume UUID resource property and fails closed if absent; Linux maps mount major/minor to exactly one `/dev/disk/by-uuid` block device and fails closed without it. Removed `tmpfs` and `ramfs` from the accepted Linux filesystem allowlist. Linux cloned UUID collision remains a documented limitation.
- Re-enabled Unix Storage History navigation, rendering, provider construction, operation exclusion, background polling, and automation event forwarding. POSIX daily capture is visibly unavailable in all three languages and its worker is suppressed; Windows keeps the default supported capability.
- Validation completed after the final app wiring: `rustfmt --edition 2021` on the two new POSIX storage files; `git diff --check`; `cargo check --locked --offline --jobs 6 -p app-platform-posix`; and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` all pass on `x86_64-apple-darwin`. Only existing dead-code and `block 0.1.6` future-compatibility warnings were emitted.
- Linux check attempt: `cargo check --locked --offline --jobs 6 --target x86_64-unknown-linux-gnu -p app-platform-posix` failed because the installed sysroot has no target `core`; `rustup`, Docker, and Podman are unavailable. No Linux compilation or runtime claim is made.
- No tests, release build, interactive UI validation, or device validation were run.
- Delivery remains pending independent final diff review, migration demand/logger updates, and a single reviewed commit/push.
- Follow-up review kept each new Rust source file to one struct/type and split the index, scan directory/outcome, mount info, Linux mount entry, and Core Foundation owner helpers into focused files.
- The first compile after that split found a nested module import path error and a missing `StorageSnapshotSummary` import. Both were fixed; the final locked offline POSIX and unified-app checks then passed on macOS.
- Final tracked-source inventory from `git ls-files`: 758 Rust, 553 JavaScript/TypeScript, 218 PowerShell-family, 3 Python, 4 shell, 1 CMD/BAT, and 0 Swift/C#. This includes upstream/support code and is not a migration percentage.
- Independent diff review found no unrelated tracked formatting changes. Linux target compilation remains the only verification blocker for this batch; the current environment lacks the Linux Rust standard library target.
