# Findings & Decisions

## Requirements

- Continue the project-wide migration in four bounded work lanes.
- Preserve behavior across Windows, macOS, and Linux, including the existing egui Material UI and localization conventions.
- Keep first-party non-Rust source cleanup gated until component parity and reachability checks are complete.
- Record implementation and validation in the existing `documents/` taxonomy.

## Research Findings

- The Defender maintenance PowerShell files are compatibility wrappers around `antidefender-cli.exe`; repository tests, README/hash manifests, and archived callers still reference them.
- The POSIX Kudu scanner already consumes the shared `app_core::kudu_config` contract. Upstream exclusions are case-insensitive absolute path-prefix or `*.ext` patterns.
- ClamAV's recursive-root call cannot express arbitrary Kudu exclusions. Linux has a bounded discovered-file stage that can receive filtered candidates; macOS records a partial warning when its recursive ClamAV scan is skipped.
- The workspace had macOS ISO packaging but no Linux desktop archive packager. The new Rust CLI accepts a supplied x86_64/AArch64 ELF, uses a fixed `/opt/osxutility` layout, and optionally bundles a validated active YARA-X resource set with notices and licenses.
- Cleaner Plus's generic upstream result-table context menu copies registry paths and reports success; filesystem open/reveal behavior is not applicable to registry keys.
- Existing migration remains incomplete: Kudu full-coverage remains false, POSIX exclusions have no editor, Linux binary-build/release orchestration is absent, and legacy language cleanup remains gated.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Reuse the upstream Kudu config file on POSIX | Avoid a second settings store or divergence from saved exclusions. |
| Disable recursive ClamAV when exclusions exist | Prevent scanning excluded files through an API that cannot express the exclusions. |
| Package Linux release resources in Rust | Add a native archive path without pretending this host can build or run a Linux binary. |
| Change the staged Unix archive to mode `0644` before publication | `tempfile` stages private files; a rename preserves their mode, so an unrevised archive would be unreadable to other users. |
| Keep PowerShell wrappers and legacy trees | Current references and the user's conditional cleanup requirement remain unresolved. |

## Issues Encountered

| Issue | Resolution |
|-------|------------|
| Prior plan pointer resolves to a completed stage | Added a new task-specific plan under `documents/planning/` and retained earlier records. |
| Linux packaging had no existing native artifact path | Added a Rust tar.gz packager; actual Linux binary creation/runtime remains unverified. |
| Packager staging file retained tempfile's private Unix permissions on rename | Changed the completed archive to mode `0644` before publishing it. |

## Resources

- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
- `documents/loggers/2026-11-08-rust-cross-platform-integration.md`
- `runtimes/app-linux-packager/src/main.rs`
- `runtimes/app-core/src/features/shared/kudu_config.rs`
- `scripts/kudu/upstream/src/main/services/file-utils.ts`
