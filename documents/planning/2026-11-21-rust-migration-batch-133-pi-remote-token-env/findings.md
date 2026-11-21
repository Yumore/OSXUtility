# Findings & Decisions

## Requirements
- Continue the user-authorized project-wide Rust migration with a small, verifiable parity slice.
- Preserve the egui + Material interface, existing Rust session boundaries, privacy constraints, and simplified/traditional Chinese plus English copy.

## Research Findings
- The master ledger item “Audit remaining CLI modes and settings overrides, RPC server lifecycle, and any unported connect paths” remains open, but most listed capabilities are intentionally unsupported or already integrated.
- `vendor/pi-rust/rpi-cli/src/app.rs:58-66` defines `resolve_connect_token`: the `--token` flag wins; otherwise `RPI_SERVER_TOKEN` is trimmed and used only when non-empty.
- `runtimes/app-unified/src/features/agent/agent_remote_ui.rs:331-333` currently builds the handshake token solely from the in-memory masked field (`Zeroizing::new(self.token.clone())`). No code under `runtimes/` references `RPI_SERVER_TOKEN`.
- The requirement/log record for the TCP remote client keeps address and token in panel memory only, masks the field, clears it on success/disconnect/leaving, and explicitly forbids writing tokens to configuration or logs. It does not exclude the environment fallback.
- Upstream `remote/client.rs` treats an empty token as a no-op authentication step, so an empty final result still supports unauthenticated endpoints.
- RPC server lifecycle is intentionally excluded: the pinned upstream provides only the client; the server is a separate `rpi-server` extension and uses plaintext TCP. Telemetry is also intentionally excluded because the pinned crate has no production callsites or configurable exporter.
- Batch 132 (`8e56c890`, provider display-name resolution) is already present on `origin/main`, despite the master ledger's stale “commit and push status: pending” note. The current branch and remote both resolve to `71d2d208`; the only pre-existing worktree modification is `.DS_Store`, which must remain untouched.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a pure resolver and test precedence without mutating process environment in tests. | Avoids test-wide environment races while still verifying exact upstream-equivalent semantics. |
| Preserve the raw panel token when it contains any non-whitespace character. | Maintains the existing manual token behavior; only the fallback adopts upstream trim/empty filtering. |
| Wrap the resolved value in `Zeroizing` at the boundary. | Keeps the existing handshake secret-handling guarantee for both sources. |
| Add a short localized hint instead of a source indicator. | Reveals that the environment is consulted without displaying any secret or changing the masked input. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `cargo test --locked --offline -p app-unified --bin osxutility-unified agent_remote_ui::tests` failed while compiling an existing test in `runtimes/app-unified/src/features/packages/linux_search.rs:245`: `search_with` expects `SearchManager` but receives `Manager`. | Confirmed the file is outside this batch's diff; recorded the pre-existing failure in the master progress ledger and left the unrelated test unchanged. Focused rustfmt, diff check, and normal locked offline Cargo check still pass. |

## Verification Limits
- Static source review, focused rustfmt, diff check, and locked offline macOS host Cargo check do not establish real RPC authentication, GUI behavior, Windows/Linux builds, or runtime secrecy beyond the reviewed code path.
- The newly added precedence tests were not executed because the unrelated pre-existing test-harness type error blocks the binary test target.
- No `rpi-server`, provider API, ADB device, or native extension operation is used in this batch.

## Resources
- `vendor/pi-rust/rpi-cli/src/app.rs`
- `vendor/pi-rust/rpi-cli/src/remote/client.rs`
- `runtimes/app-unified/src/features/agent/agent_remote_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/demands/2026-11-15-pi-rust-full-integration.md`
