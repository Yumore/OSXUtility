# Findings & Decisions

## Requirements
- Inventory upstream repositories and current update status, then port applicable updates into the existing Rust implementation rather than treating vendored upstream code as the application implementation.
- Preserve source provenance, pinned commits, licenses, local safety protections, and platform-specific behavior while syncing changes.
- Do not perform system security/cleanup/upgrade actions as part of source synchronization.

## Research Findings
- Task start was on `main` at `4dfe9b97`; the source worktree was clean. The only untracked files are this task's `documents/planning/2026-11-23-upstream-update-sync/` records.
- The only Git submodule is `runtimes/android-cleanad`, pinned to `ed1cef11e955262caef20a4a90a7c7fe933f816c` from `rddmwmddr/android-ad-cleaner`.
- Cargo pins the pi-rust workspace at `668d7d7b570954715f7781bf22e005ad83d51b2e` across its direct dependencies; its notice records a local diagnostics API addition in the vendored `rpi-cli` path.
- Source snapshots currently pin Kudu `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` (v3.8.0), with supplemental Kudu v3.12 rule data at `6f3a659fc831e501814e9f1bf40c4f100c62aa0d`; C Cleaner Plus `5c3e22139f42de4d816cfab3df68adddde7a4544` (v0.8.0); WindowsClear `e8ccc7d6d8f08adbee6731729877d71e81a7af29` (v0.1.3); Win11Debloat `f431c56159bfd0b68822c583509126bab8cb94cc` (2026.08.24), supplemented by selected data from `5d88bfe9ef2be5a8a643166a6400eb78a30c46ec`; and Windows activation CAS `5d2f48b18af15719a289c3de860af87ce2063838` plus a separately manifested `asdcorp/clic` source.
- Other source integrations listed in notices include Machunt `ee21b2ac86528d4a9581bd93fd069de33c519e8e`, Uninstally `26ac1a0e967c0effac390122ef4f1ab8f61409a1`, ReversingLabs YARA rules on `develop` (per-version commits recorded in rule manifests), TwinClams rolling `master` data, and Mole `V1.69.0`/`5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235`.
- Upstream source directories are checked into the parent repository rather than being independent Git checkouts; `git -C` there reports the parent commit, not the original upstream revision. Use manifests, notices, and source logs as the authoritative pinned baselines.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Compare each source's current upstream state to its recorded immutable commit or rolling channel before updating. | Repository HEAD alone cannot show whether a vendored source tree is stale, and rolling channels require separate version/pin treatment. |
| Port behavior/data selectively through current Rust APIs; keep unchanged vendored baselines when an update is not safe or migration parity is incomplete. | Local Rust safety, integration, and platform behavior can differ intentionally from upstream. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `Cargo.toml`, `.gitmodules`, `scripts/*/SourceManifest.json`, `scripts/thirdParty/win11Debloat/UpstreamSource.txt`, `LICENSES/ThirdPartyNotices.md`, `ThirdPartyNotices.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`

## Network Access Note
- Direct `git ls-remote` access to 14 GitHub repositories timed out with empty output in this environment; the query processes were terminated. Current upstream state must be verified through official GitHub repository/release pages or the connected search service.
- Web search surfaced a timing discrepancy for Kudu: the GitHub releases page was indexed with v3.11.0 (commit `7c51d0d`, dated Oct 30), while the official Actions page showed a `3.14.0` release workflow. Treat indexed versions as provisional and verify the official branch/tag page before syncing.
- The web tool cannot open `api.github.com` directly; use official GitHub HTML repository, release, tag, and commit pages instead.

## Release Version Findings
- Official release pages show pi-rust `v0.27.1` at `10a608e` (22 Nov), Kudu `v3.13.0` at `c85fffa` (7 Nov, with 11 commits on `main` since), C Cleaner Plus `v0.8.4` at `71e2e85` (6 Nov, with 3 commits on `main` since), and WindowsClear `0.1.13`; repository pins are pi-rust `668d7d7b...` (0.24.0), Kudu `f7fbe86f...` (3.8.0 plus separate 3.12 rule data), Cleaner Plus `5c3e2213...` (0.8.0), and WindowsClear `e8ccc7d6...` (0.1.3).
- Win11Debloat's latest published release remains `2026.10.30` at `5d88bfe`, already used for supplemental Rust catalog data; its moving `master` has 22 later commits, which need filtering for relevance to the Rust data contract.


## 2026-11-23 Release Comparison and Port Results

| Source | Local baseline | Official state checked | Disposition |
|---|---|---|---|
| pi-rust | v0.24.0, `668d7d7b570954715f7781bf22e005ad83d51b2e` | v0.27.1, `10a608e39081437afcf8d6249a316859d1e020a3` | Updated all 11 Cargo pins/lock packages and vendored `rpi-cli`; kept the host diagnostics injection API. |
| Mole | v1.69.0, `5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235` | v1.74.0, `5ac537f14cc0249ff598e903ae353b952fd375f9` | Updated exact-version installer source for missing Mole only; no install or cleanup was run. |
| Kudu | v3.8.0 plus v3.12 rules | v3.13.0 | Windows throughput and winget error/discovery paths are already present; macOS firewall state display remains a mapped gap. |
| C Cleaner Plus | v0.8.0 | v0.8.4 | `config/` rules are byte-identical; no changed Rust data. Python UI changes are not copied. |
| WindowsClear | v0.1.3 | v0.1.13 | Rust batch cleanup/restore entry points already exist; no upstream script replacement. |
| Win11Debloat | v2026.08.24 source + selected v2026.10.30 data | v2026.10.30 | Latest published AppX and `DisableDriverUpdates` data are already mapped. Newer unreleased master-only rows lack complete Rust labels/help/undo metadata. |
| Android CleanAD | v0.3.1 | v0.4.5 | Updated the mapping audit; keep the old submodule pin and diagnostic-only catalog pending a full new-release recipe audit. |
| Machunt | v2.0.0 standalone reference | current main reviewed separately | The app uses Rust; preserve the locally adapted standalone compatibility script. |
| CAS, Uninstally | retired / reference-only | not active runtime snapshots | No active Rust runtime source to replace. |
| ReversingLabs YARA, TwinClams | versioned/rolling runtime downloads | rolling verified downloads | Keep runtime version and signature validation; do not create stale bundled snapshots. |

`documents/loggers/2026-11-23-upstream-update-sync.md` contains the detailed audit and official release links. Android's existing mapping table now records why v0.4.5 is not yet made the Rust recipe baseline.

## Compile Verification
- `cargo check --offline -p app-agent`: passed after Cargo resolved 11 pi-rust packages to 0.27.1.
- `cargo check --offline -p app-unified`: passed; emitted existing dead-code warnings and a future-incompatibility notice for `block 0.1.6`.
- No test suites, GUI runtime, device sessions, system cleanup, or Mole installation were executed.
