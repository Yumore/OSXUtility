# Findings & Decisions

## Requirements
- Continue project-wide Rust migration; Batch 64 covers Machunt section 17 and does not declare full parity.
- Track LaunchAgent/LaunchDaemon plist paths in `/Library/LaunchAgents`, `/Library/LaunchDaemons`, and `$HOME/Library/LaunchAgents`, plus names of the current user's login items.
- Preserve the compatible `$HOME/.machunt_baseline.txt` representation and source behavior: first audit creates a baseline; later scans report additions and removals; explicit acceptance replaces it.
- Keep reads/traversal and AppleScript output bounded, reject symlink baseline files, and do not update from incomplete inventory.
- Localize messages in Simplified Chinese, Traditional Chinese and English. Keep current snapshot only in the transient UI report; persist only the accepted baseline.
- Do not add or run tests unless explicitly requested.

## Research Findings
- Machunt source uses `find` on three launchd directories, records `.plist` paths, adds `System Events` login-item names, sorts unique lines, and writes `$HOME/.machunt_baseline.txt` automatically on first run.
- Subsequent source runs report additions and removals, then print instructions to replace or remove the baseline.
- Rust `startup_macos::scan_for_machunt` is bounded but omits hidden/disabled plist files and does not recursively match the source's `find`; it is not an exact baseline inventory. `background_items::scan` uses `sfltool dumpbtm`, which is broader than the source's login-item names; direct bounded `osascript` is needed for source parity.
- The Machunt UI runs a single background scan and reports only counts to automation history; report notes/findings are transient.
- Existing code-signature and security scanners rely on fixed command paths and time/output limits.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use a dedicated bounded recursive path walk rather than the startup scanner. | Preserve the baseline source's recursive `.plist` path set, including hidden/disabled files, without following child symlinks. |
| Query login-item names through fixed `/usr/bin/osascript` arguments with timeout and output cap. | Match the source's System Events login-item source without shell invocation. |
| Keep incomplete snapshots read-only and explicitly report the gap. | Avoid replacing a complete baseline with a partial scan. |
| Write accepted snapshots atomically with owner-only permissions and no symlink following. | Protect persistence state from partial writes and path substitution. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`, section 17
- `runtimes/app-unified/src/features/automation/startup_macos.rs`
- `runtimes/app-unified/src/main.rs`, Machunt scan completion path
