# Findings & Decisions

## Requirements
- Add Bash v2's severity summary and next-step guidance to the Rust CLI's text and HTML reports.
- Do not change the shared Material `export::{text,html}` path or the Bash v2 JSON shape.
- Never imply severity totals are complete when the Rust report has hidden, truncated, or incomplete findings.
- Retain the original shell source and MIT notice until remaining report-content parity is audited.

## Research Findings
- `OSXUtility/Resources/machunt.sh` prints a score/grade, critical/high/medium/low counts, whether critical/high items need review, a clean-scan caveat, recommended next steps, and companion-tool suggestions after the scan.
- Its text report also prints per-section positive/informational output (for example enabled system protections and empty categories), which is not represented by a list of structured findings alone. This remains a broader parity gap after the Batch 98 Rust CLI entry.
- Rust CLI text is produced from `machunt_audit::export::text`; it currently prints score/grade, mapped finding count, other findings not shown, deep-scan status, notes, and mapped findings, but no severity count summary or recommendations.
- Rust CLI HTML uses the shared `export::html` output and adds host/user/date metadata. It shows score/grade, mapped/other counts, notes, and findings, but not Bash v2 severity chips or recommendations.
- Rust `Report` exposes `findings`, `other_findings`, `truncated`, `deep_log_incomplete`, and optional `score`/`grade`. Severity counts derived from `findings` cover mapped visible findings only; incomplete/truncated status must remain visible.
- The Bash v2 JSON adapter already derives counts and refuses to write JSON for incomplete, truncated, or hidden findings. This slice does not need to alter that contract.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add summary text and HTML only in `machunt_audit/cli.rs`. | Avoids changing the in-app Material export presentation or schema. |
| Label severity values as mapped counts and preserve incomplete/other finding indicators. | Avoids presenting partial data as full scan totals. |
| Keep recommendations descriptive and non-determinative. | A scanner finding is a review signal, not proof of compromise or a cleanup action. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The shell report contains positive per-section output that has no direct structured equivalent in `Report`. | Keep that wider gap explicit; this summary slice does not claim full text-report parity or authorize deleting the shell source. |

## Resources
- `OSXUtility/Resources/machunt.sh`
- `runtimes/app-unified/src/features/security/machunt_audit/export.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
- `documents/planning/2026-11-20-rust-migration-batch-98-machunt-cli/`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
