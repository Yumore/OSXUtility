# Findings & Decisions

## Requirements
- Migrate the useful Machunt section-14 clean status into Rust only when all fixed IOC paths and Apple-named launch-item candidates were actually checked.
- Preserve the 45-second scan limit, 1,000-entry cap, 500-PLIST cap, 4-second PlistBuddy timeout, 128 KiB output cap, current findings/scoring, and path redaction/limits.
- Keep the Bash source and MIT notice until full parity and reachability review support removal.

## Research Findings
- Bash v2 checks eight fixed malware-indicator paths and emits `No known-bad IOC paths matched` only when none of those eight paths exists. It separately searches three launch-item roots for `*apple*`, checks their program path/signature, and reports non-Apple-signed targets.
- Rust `known_iocs::scan` maps the same eight paths and performs the same bounded recursive Apple-name search. It already records `incomplete` for many traversal/time/count/signature failures, but `Path::exists` and root `symlink_metadata` errors are silently ignored; fixed path checks therefore cannot prove successful absence.
- `plist_program` currently parses stdout without requiring a successful PlistBuddy exit and uses lossy UTF-8. Missing `Program` is an expected fallback to `ProgramArguments:0`; if neither key resolves, the candidate cannot be fully assessed and must not contribute to a CLEAR result.
- The shared persistence signature helper treated a missing `codesign` binary as an invalid signature. This can turn an unavailable query into a finding instead of an incomplete result; only two Machunt collectors call this helper, so propagating command unavailability lets both report uncertainty accurately.
- `run_bounded_output` supplies a success flag and turns timeouts/output caps into errors. `Report` already carries structured section statuses and standalone CLI text/HTML rendering, including multiple grouped sections from Batch 106.
- A CLEAR outcome must require a known home directory, all eight direct path queries to succeed, and the bounded launch-item traversal to finish. Missing expected roots are acceptable; access errors, malformed/unresolved candidates, command failures, and safety-bound stops are incomplete. Concrete findings remain visible even if the overall section outcome is incomplete.
- The parent worktree has an unrelated pre-existing `release_package.rs` edit; keep it out of Batch 107.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use `Path::try_exists` for fixed IOC paths and preserve absence only on `Ok(false)`. | This distinguishes genuinely absent paths from metadata/access errors. |
| Treat missing launch-item roots as empty but other root metadata failures as incomplete. | Missing user/system directories are expected; other failures hide scan coverage. |
| Require successful, valid PlistBuddy output and a resolved program before signature classification. | A candidate that cannot be parsed cannot be declared clean. |
| Emit INCOMPLETE if any query/traversal is incomplete, even when findings exist. | The findings remain visible, while status communicates limited coverage. |
| Propagate a missing `codesign` executable as an error to Machunt callers. | Report the inability to classify signatures as incomplete, rather than as a definite invalid signature. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| `is_apple_signed` inherited a helper behavior that converted a missing `codesign` executable into `Ok(false)`. | Changed the shared signature probe to preserve command errors; known-IOC status becomes incomplete, and persistence scanning reports an unclassified signature note. |

## Resources
- `OSXUtility/Resources/machunt.sh`, section 14
- `runtimes/app-unified/src/features/security/machunt_audit/known_iocs.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/process.rs`
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/cli.rs`
