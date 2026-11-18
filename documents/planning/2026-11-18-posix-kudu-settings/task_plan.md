# Task Plan: POSIX Kudu settings editor

## Objective

Expose the existing Rust Kudu settings panel on macOS and Linux, and let it safely update the same upstream `config.json` used by Kudu. This closes the POSIX exclusions-editor gap without creating another settings store.

## Steps

1. Inspect existing settings UI, provider contract, upstream setting semantics, and POSIX path behavior.
2. Add serialized, bounded, atomic POSIX config updates that preserve unrelated root fields and Kudu settings.
3. Wire the shared egui/Material Kudu settings page to the POSIX provider and expose a localized navigation entry.
4. Update the existing migration demand/log records and independently review the diff.
5. Run non-test validation, create one local commit, push under the user's prior authorization, and verify the remote state.

## Constraints

- Keep the upstream config path/schema and existing validation.
- Do not delete legacy-language sources.
- Do not add or run tests unless requested.
- Keep project planning artifacts only under `documents/planning/`.
