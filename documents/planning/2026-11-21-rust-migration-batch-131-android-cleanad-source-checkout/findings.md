# Findings & Decisions

## Current Evidence
- Parent `HEAD` records `runtimes/android-cleanad` as gitlink `ed1cef11e955262caef20a4a90a7c7fe933f816c`.
- Before this batch, `.gitmodules` was absent. `git submodule status` failed with `fatal: no submodule mapping found in .gitmodules for path 'runtimes/android-cleanad'`.
- The checked-out nested repository reports `https://github.com/rddmwmddr/android-ad-cleaner.git` as `origin`, and its `HEAD` equals the parent gitlink.
- The pinned tree contains `LICENSE` with the MIT License notice; source, license, and gitlink SHA are not modified by this batch.
- `configs/android-cleanad/recipe-catalog.json` currently records 38 recipes. All are `diagnostic_only`, with 301 unsupported source steps and zero executable Rust actions. Restoring clone metadata does not close this migration gap.

## Change
- Added `.gitmodules` mapping `runtimes/android-cleanad` to the verified upstream HTTPS URL. The parent gitlink continues to pin `ed1cef11e955262caef20a4a90a7c7fe933f816c`. Absorbed the existing standalone `.git` directory into `.git/modules` and ran `git submodule update --init --checkout`; no nested source files changed.

## Verification Limits
- Validate parent metadata and current checkout identity. Do not run ADB, mutate a device, change nested source, or claim Rust recipe parity.
- The existing `release_package.rs` worktree edit predates this batch and remains excluded.
