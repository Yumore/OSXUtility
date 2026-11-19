# Findings & Decisions

## Requirements
- Continue the user's project-wide Rust migration; this increment closes verified gaps in the retained Machunt upstream scanner without claiming overall completion.
- Port section 9's configured DNS nameserver and network proxy inventory to the app's native macOS Rust scanner and Material report.
- Keep the check read-only, macOS-only, and bounded. Do not invoke a shell, modify network settings, add score penalties, or introduce findings for informational configuration output.
- Preserve existing `/etc/hosts` native behavior and its managed-block exclusion.
- Do not delete or edit retained third-party Machunt source during this partial parity increment.
- Do not add or run tests unless explicitly requested; perform formatting, static, and host compilation checks with clear validation limits.

## Research Findings
- The tracked `OSXUtility/Resources/machunt.sh` is Machunt v2.0.0 MIT upstream source. Section 9 runs `scutil --dns`, selects lines containing `nameserver[`, sorts/uniques them, then runs `scutil --proxy` and prints lines matching case-insensitive `Enable|Proxy|HTTPS|HTTP `.
- Native `machunt_audit::scan_macos()` already calls `hosts_mappings::scan()` but does not query DNS servers or proxies. Existing `hosts_mappings.rs` excludes the managed GitHub block and scores custom host entries; no existing native implementation for `scutil` DNS/proxy output was found.
- `Report.notes` are shown transiently in the Material audit card through `localized_machunt_note`; automation stores only a bounded summary and not report notes.
- `process::run_bounded_output` uses fixed executable arguments, process groups, a timeout, and capped stdout/stderr. It returns incomplete on timeout or output-limit exceedance. Reuse it rather than shelling out through a script.
- The whole repo still contains substantial non-Rust code, including copied Kudu TypeScript and third-party PowerShell. This slice advances Rust parity but does not satisfy the full project-wide goal.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Add a dedicated `network_settings.rs` module and call it from the native Machunt scan. | Keep DNS/proxy discovery separate from Hosts parsing and make ownership explicit. |
| Run `/usr/sbin/scutil --dns` and `--proxy` separately, each with a 5-second timeout and 1 MiB capture bound. | A slow or malformed system response must not block the audit or consume unbounded memory. |
| Match legacy line selection, deduplicate/sort nameserver lines, and preserve proxy line order. | Retain the observable section 9 output behavior. |
| Add localized fixed labels and failure notices; sanitize and cap dynamic rows before displaying them. | Fixed UI text follows the user's three-language requirement while system-provided values remain data. |
| Report query failures and row caps through precise notes without setting `Report.truncated`. | The Material `truncated` marker specifically tells users that the 300-finding display limit was reached; reusing it for informational command output would show a false warning. |
| Do not delete Machunt Bash or licenses in this batch. | The source still exposes standalone sections/options beyond the app's current parity and needs a complete reachability audit. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| The initializer's default plan root is `.planning`, which conflicts with repository AGENTS.md. | Initialized in `/tmp` and copied into the required `documents/planning/` task directory. |

## Resources
- `OSXUtility/Resources/machunt.sh` section 9, lines 499-540
- `runtimes/app-unified/src/features/security/machunt_audit.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/hosts_mappings.rs`
- `runtimes/app-unified/src/features/security/machunt_audit/process.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/loggers/2026-11-08-rust-cross-platform-integration.md`
