# Findings & Decisions

## Requirements

- Check `/var/root/.ssh/authorized_keys` and `$HOME/.ssh/authorized_keys` separately.
- Only inspect files readable by the effective user, matching the Bash `-r` predicate.
- Count nonempty, non-comment lines and retain one medium finding and 4-point penalty per path with entries.
- Keep file content and file paths out of findings; cap reads at 1 MiB and avoid blocking on special files.

## Research Findings

- The Rust collector currently treats unavailable HOME and every `faccessat` failure as a clean absence.
- It retains only the existing 1 MiB read bound and marks read/open/metadata/non-file failures truncated, but does not report malformed UTF-8.
- The standalone CLI already renders structured status checks, while the app-facing export formats do not include the `check_statuses` field.
- When HOME resolves to `/var/root`, the source and Rust collector intentionally visit the same path twice; preserve this behavior for compatibility.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Treat a path with `NotFound` as clear, but treat other metadata/access failures as incomplete. | Do not turn permission and I/O errors into an absent key file. |
| Mark the user-home scope incomplete if HOME is missing/empty while still scanning the root path. | Preserve available evidence without claiming full section coverage. |
| Count readable partial content and keep existing score penalties even if decoding or reading is incomplete. | Preserve actionable evidence and current scoring semantics. |
| Keep names and key lines out of notes/status summaries. | Match the current count-only product behavior. |

## Validation Limits

- No tests or live authorized_keys scans are planned unless requested.
- The locked offline Cargo check covers only the local macOS host build; it does not validate GUI behavior or Windows/Linux builds/runs.
