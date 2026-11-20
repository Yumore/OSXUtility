# Findings & Decisions

## Verified Current State

- The active `scripts/InvokeDefenderMaintenance.ps1` contains no Defender implementation. It validates legacy parameter names, converts parameters to Rust CLI arguments, invokes the repository-root `antidefender-cli.exe`, and returns its process exit code.
- `runtimes/app-cli/src/main.rs` parses case-insensitive legacy mode names and the PowerShell-style `-Name=value` / `-Name value` arguments. Its `Mode` enum and dispatcher include every mode exposed by the wrapper's `ValidateSet`.
- `scripts/BuildRust.ps1` delegates build orchestration to Rust `build-orchestrator`; `scripts/BuildDefenderExe.ps1` and the release finalizer deploy the Rust GUI and CLI directly.
- Current source references to the shim were the SHA-256 manifest, the static hygiene script, dated/active user documentation, and archive/legacy records. No Rust app or active release path invokes it.
- The wrapper is described in `documents/demands/2026-11-08-antidefender-source-readme.md` as the supported way to call maintenance modes, so removal requires updating its examples to direct CLI calls.

## Risks & Limits

- Removing the `.ps1` path changes the command filename for external scripts. The supported workflow remains available through `antidefender-cli.exe` with the same mode parameters.
- The Windows binary cannot be executed or built on this macOS host; parity evidence is source-level mode/parameter tracing only.
- Archived PowerShell engine implementations and build bootstrap scripts are outside this cleanup slice and remain in the repository.

## Decisions

- Use the Rust executable directly in current instructions; do not add another non-Rust alias.
- Preserve historic records as history, while correcting current user-facing examples and claims.
- Do not run tests or a Windows build unless the user requests verification; use static checks and source tracing.

## Completed Review Evidence

- Compared the former 19-mode surface with `Mode::parse` and the `run()` dispatcher in `runtimes/app-cli/src/main.rs`; all 19 have parse mappings and dispatch branches.
- Updated every current command example in the AntiDefender source guide to `antidefender-cli.exe` and removed the wrapper's checksum row and stale active-test path.
- Remaining literal wrapper references are explanatory/history text or archived scripts. The archived `scripts/archive/DefenderMaintenanceRelease.ps1` still contains an old invocation path, but it is not part of active build or release flow.
- Current source inventory is Rust 758, JS/TS 553, PowerShell-family 227, Python 3, shell 4, CMD/BAT 1, Swift 0, and C# 0. This count does not measure feature parity.
