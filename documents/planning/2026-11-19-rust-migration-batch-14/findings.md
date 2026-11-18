# Findings & Decisions

## Confirmed Starting State
- Batch 13 has been delivered and pushed. `HEAD` and `origin/main` were both `5ffd90b1c904c585eaaee4d7bc29fb90552e8c6b`, with a clean worktree.
- Current source counts at the end of Batch 13: Swift 0, C# 0, Python 3, PowerShell-family 220, JS/TS-family 553, Rust 724, shell 4, cmd/batch 1. These are file counts, not migration percentages.
- The migration demand's Linux package row covers APT, DNF, and Pacman search and explicitly identifies Zypper as pending. The implementation uses openSUSE's documented Zypper CLI; Zypper results are search-only so the separate installed-package manager routing is not misrepresented.
- Cleaner Plus Python More Clean duplicate mode has no preselected drive, hides `C:\\` (hard-coded prefix), and walks with `DEFAULT_EXCLUDES` (`C:\\Windows\\WinSxS`, `C:\\Windows\\Installer`, `C:\\Program Files`, `C:\\Program Files (x86)`). Rust now rejects C: and runtime Windows system-drive scan roots, filters them in the UI, and starts with no Windows duplicate roots; non-Windows defaults remain.
- The pinned pi-rust `rpi-tui::Markdown` renderer produces transcript lines for egui; links currently display text and URL without click activation.
- POSIX Kudu `LSQuarantineEvent` storage is SQLite. The existing privacy trace provider currently supports truncation and deletion through file-descriptor-relative operations, not SQL mutation.

## Scope Boundaries
- Zypper lane owns Linux package manager detection/search files; root owns any shared UI translations and the demand entry.
- Cleaner lane owns duplicate-root selection/validation; root owns shared language strings and integration if needed.
- POSIX lane owns the existing POSIX privacy trace provider. Conditional implementation requires verifying the pinned upstream behavior and preserving safe database, WAL, and file-identity semantics.
- Pi lane owns the Markdown renderer and narrowly scoped UI integration; links must be explicit user activations restricted to HTTP(S).
- Root owns migration records, final review, validation, commits, and push.

## POSIX Quarantine Audit
- The pinned local Kudu source uses `sqlite3 -readonly -nofollow` for a bounded row count and `sqlite3 -bail -nofollow` for `PRAGMA secure_delete=ON; DELETE FROM LSQuarantineEvent; PRAGMA wal_checkpoint(TRUNCATE);`, with a 2-second timeout and before/after file identity checks. A busy checkpoint is reported as skipped; the database is never removed.
- The current Rust provider only performs fd-relative truncate/unlink operations using a retained directory descriptor. Running SQLite by pathname would weaken that boundary; pre/post identity checks do not prevent a same-schema file replacement during the child process. The provider also lacks SQL-row count, WAL status, bounded child process and cancellation semantics.
- This batch will not copy the pathname-based child-process implementation until an identity-anchored SQLite/VFS and target macOS `-nofollow` contract is established. No source change was made in this lane.

## Implemented Slices
- Zypper search uses a separate search-manager abstraction, bounded output and result parsing, and a noninteractive/no-refresh invocation. It does not enable package install, uninstall, or inventory routing.
- Cleaner duplicate scan roots now reject hard-coded C: parity roots and the detected Windows system drive; the UI filters both restored and picker-selected roots and returns localized feedback. Existing per-candidate trash protection remains active.
