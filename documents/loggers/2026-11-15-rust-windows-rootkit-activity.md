# Windows Rootkit Audit Activity integration

- Wired the existing asynchronous, read-only Windows Rootkit Heuristic Audit to the shared Activity TaskEvent stream.
- Activity now records the task title, fixed scan stage, typed success/partial/failure status, elapsed time, and a localized summary of check and finding counts.
- The provider has no incremental progress or cancellation API. Activity summaries omit finding names, paths, descriptions, and provider diagnostics; detailed output remains in the Security feature page.
- Added Simplified Chinese, Traditional Chinese, and English copy for the Activity title, stage, running message, and terminal summary.
- Validation: four-key locale and placeholder audit, targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. Existing Android dead-code and `block 0.1.6` future-incompatibility warnings remain. Windows target wiring and runtime behavior were not verified. No tests or rootkit scan were run.
