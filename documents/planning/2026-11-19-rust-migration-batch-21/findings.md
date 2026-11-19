# Findings & Decisions

## Current baseline
- Batch 20 is current on `main` and `origin/main` at `3e259267593ec7541691de64d1ed39c69b83ec1f`; the worktree was clean after `git fetch origin`.
- Batch 15's no-default-download-roots prompt already uses `download_organizer_no_download_roots` and its three translations; that repair is committed in `713a81cf` and the batch was closed/pushed at `81d7d97b`.
- Current tracked source inventory after the Batch 21 feature commit: 726 `.rs`; 553 JS/TS (`.js/.jsx/.mjs/.cjs/.ts/.tsx`); 229 PowerShell (`.ps1/.psm1/.psd1/.ps1xml`); 3 `.py`; 4 shell; 1 batch; 0 Swift; 0 C#. Counts are inventory only, include vendored/packaging sources, and are not a migration percentage.

## Batch 20 carry-forward gaps
- Windows registry MRU requires a dedicated grouped snapshot/action; generic registry value deletion does not revalidate scanned type/data, back up the whole list, process only eligible subkeys, or preserve order metadata on partial failure.
- macOS `LSQuarantineEvent` clearing requires descriptor/identity anchoring for the SQLite database and sidecars, bounded/cancellable work, secure deletion, WAL checkpoint reporting, and race-free replacement detection. Path-based subprocess editing is not acceptable.
- pi-rust durable SQLite/canonical JSONL history and its UI contract remain incomplete; reuse upstream session storage/lifecycle where possible and do not create a divergent store.
- pi-rust `/` autocomplete cannot be added independently while prompt submit and extension-command dispatch remain separate channels.

## Workstream outcomes
- Windows MRU remains blocked by the present architecture: the generic registry action lacks grouped snapshots and order-metadata partial-failure behavior; `create_cleaner_backup` and the HKLM backup seal require elevation, while the current Privacy Traces panel only owns the POSIX provider. A safe design needs a non-elevated, verifiable HKCU backup route, exact typed raw-value/subkey/order snapshots, post-backup revalidation, a grouped clear action, partial results, Windows UI routing, and localized labels. Do not silently narrow the feature to administrator-only behavior.
- macOS quarantine clearing remains blocked: upstream scans a database path and later reopens that path through SQLite; `-nofollow` rejects symlinks but cannot prevent a regular-file replacement between identity validation and SQLite open. WAL/SHM identity is not captured. Rust's POSIX provider has no SQLite action, affected-row, or checkpoint-partial-result contract. A safe implementation needs a custom SQLite VFS constrained to the retained parent directory fd and `openat`/`O_NOFOLLOW` for main DB and sidecars, plus bounded/cancellable transactions and explicit checkpoint outcomes.
- Pi JSONL session storage is already canonical: the Material session list uses `JsonlSessionRepo`, and the session directory is passed into upstream's session pipeline. The upstream `durable-sqlite` feature is optional and its journal frames are separate from `SessionStorage`/canonical JSONL. Do not enable it as a parallel or replacement transcript store without defining authority, migration, fork/rebind, crash recovery/replay, and retention semantics.
- Batch 21 therefore switches its concrete Pi slice to `/` extension-command autocomplete with paired dispatch through the already available `invoke_extension_command` route; unknown slash input must remain an ordinary prompt, not be misrouted as an extension call.
- Feature commit: `9d2ee420` adds prefix suggestions for registered native extension commands, keyboard navigation/Tab completion, exact command dispatch, and three-language labels. It does not claim builtin pi-rust slash commands or discovered skill/template commands are migrated.

## Verification
- Targeted Rust 2021 `rustfmt --check` on `agent_chat_ui.rs` and `extension_command_autocomplete.rs` passed; `git diff --check` passed.
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on the macOS host. Existing Android integration/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain.
- No tests were run. No GUI, extension runtime, Windows/Linux target, or platform behavior validation was performed.
