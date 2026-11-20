# Findings & Decisions

## Requirements
- Reproduce the standalone Machunt report's useful per-section positive/informational status without claiming checks ran when they were skipped, unavailable, incomplete, or truncated.
- Preserve existing scan safety, report caps, text/HTML/JSON contracts, and shared Material UI output.
- Keep the Bash source and its MIT notice unless complete behavior parity and reachability review establish that removal is safe.

## Research Findings
- Bash v2 emits positive statuses in multiple numbered sections, including enabled system protections, no management agent, empty profiles/hosts/IOC/environment cases, clean unified-log results, and baseline/SSH outcomes. It has 23 regular numbered checks plus optional deep unified-log triage (24 total with `--deep`), followed by a summary.
- Rust `Report` stores mapped findings, hidden finding counts, truncation, deep-log completeness, score/grade, and notes; it does not store section identity or a success/clean/skip result. The CLI's empty-finding message is not equivalent to all checks completing cleanly.
- Rust has collector modules corresponding broadly to legacy checks, but the shell workflow includes checks not necessarily represented by `Report` and app integration can skip standalone-only sections. Each collector must be inspected for explicit completion and visibility signals before adding a clean message.
- The Rust System Posture collector already distinguishes recognized enabled/disabled command output from command failure and unrecognized output for SIP, FileVault, firewall, Gatekeeper, Remote Login, and Remote Management. It is a safe first section for explicit Passed/Finding/Incomplete status; failures already produce notes, while loaded/disabled controls produce findings.
- Review found the existing Rust Remote Login classifier had the on/off phrases reversed: it treated `Remote Login: on` as clear and `off` as a warning. This is corrected in Batch 103 to match the legacy script's warning-on behavior.
- Other collectors cannot be assigned a clean status by comparing finding/note counts alone: some silently tolerate unavailable optional commands, some have privilege caveats, and some combine several bounded filesystem or process queries. Their completion signals must be instrumented individually before adding positive wording.
- Existing user change `runtimes/app-integration/src/features/release/release_package.rs` is unrelated formatting and must stay out of this batch.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Start with explicit outcomes from the Rust System Posture collector. | All six probes already have a recognized success branch, a finding branch, and an incomplete branch; this permits truthful migration without claiming other sections are complete. |
| Add structured section outcomes at the collector boundary and only emit a clean message on an explicit complete result. | The report layer lacks enough information to safely infer a clean outcome from findings alone. |
| Render section outcomes in standalone CLI text/HTML; preserve the app's existing Material export unless it can safely consume the same structured model. | Parity work must not regress in-app output or conflate standalone report language with scanner evidence. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/`
- `documents/planning/2026-11-20-rust-migration-batch-102-machunt-cli-report-summary/`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
