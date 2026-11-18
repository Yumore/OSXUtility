# Findings: POSIX Kudu settings editor

## Current state

- `KuduSettingsPanel` already reads, validates, edits, and asynchronously saves exclusions using the shared provider API.
- The panel, its app state, navigation entry, and page renderer are Windows-only.
- `PosixKuduSettingsStore` reads the upstream Kudu config with no-follow and file-identity checks but rejects writes.
- The shared config updater preserves nested settings and encrypted Cloud values, but also removes the legacy root `stats` key. POSIX writes should preserve unrelated root fields by applying only the resulting `settings` object to the original root.
- Upstream `SettingsPage.tsx` validates exclusions as absolute Windows/UNC/Unix paths or `*.ext`, rejects `..`, trims input, and prevents duplicates. Rust's shared validation adds control-character and length checks.

## Decisions

- Reuse the existing Material settings panel on POSIX instead of duplicating the exclusions UI.
- Keep the registry-backup mode selector Windows-only while exposing shared cleanup settings and exclusions on POSIX.
- POSIX provider updates use a process-local mutex and a same-directory temporary file, `0600` mode, `O_NOFOLLOW`, file sync, atomic rename, and directory sync.
- Preserve root fields and nested settings other than the requested setting; retain the upstream shared `config.json` path.
- Keep Windows-only context-menu, activation, and other integrations unchanged.
