# Android CLI parity lane

## Scope
Compare `runtimes/android-cleanad/tool/run.py` with `runtimes/app-cli` and migrate one additional bounded, source-proven behavior; skip the prior empty-device and finalize reminder slices.

## Findings
- No additional small behavior was migrated because the next concrete parity gap would make device-usage data implicit in Rust's default read-only check.
- Upstream `runtimes/android-cleanad/tool/run.py:698-728` defaults `quickapp` to `check`, calls `quickapps(..., with_usage=True)` for that action, prints recent activity counts at lines 712-715, and prints raw `hap://` handler component names at lines 716-727.
- Rust `runtimes/app-cli/src/features/android/android_cleaner_cli.rs:3386-3430` explicitly says `quickapp check` does not read usage stats, reports only fixed-policy handler recognition, and suppresses raw package names. The separate `quickapp usage --serial` action at lines 3346-3384 already offers bounded, in-memory allowlist counts when explicitly requested.
- Reverting the default would change the Rust privacy contract by reading recent app-usage events during an ordinary check; printing Python's handler names would also undo Rust's fixed-list output boundary. `run.py:514-519` additionally prints raw ADB serials and detailed identity in `devices`, whereas Rust `run_devices` redacts serials at `android_cleaner_cli.rs:803-824`; that is not a safe parity change either.
- Minimal safe scheme: keep `quickapp check` and `devices` privacy-reduced, and direct users who want recent counts to the existing explicit `android quickapp usage --serial <SERIAL>` action. If default parity is required later, first define an explicit opt-in and its no-observation semantics; do not silently make usage collection implicit.

## Changes and validation
- No Android CLI source changes in this lane; batches 22 and 23 remain outside this slice.
- Updated only this assigned worker note. No build, tests, or commit performed.
- `git diff --check` produced no whitespace errors for tracked changes. Source formatting was not otherwise changed.
- Suggested verification if behavior changes later: check default `quickapp check` does not invoke usage inspection; separately verify explicit `quickapp usage` reports bounded counts/unknown values and keeps its existing exit behavior.
