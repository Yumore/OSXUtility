# Findings and Decisions

## Requirements
- Continue the full project Rust migration; this batch completes only one audited Machunt information gap.
- Preserve Machunt section 20's default-gateway, en0 Wi-Fi name, ARP-neighbor output, and repeated-MAC warning behavior.
- Keep the checks read-only, fixed-argument, bounded, and in the transient report; only repeated MAC addresses retain the existing score penalty.
- Localize fixed labels and failure/cap states in Simplified Chinese, Traditional Chinese, and English.
- Do not add or run tests unless explicitly requested.

## Research Findings
- `OSXUtility/Resources/machunt.sh` section 20 runs `route -n get default`, `ipconfig getsummary en0`, and `arp -an`; it prints gateway/SSID/neighbor rows and warns when a MAC address repeats.
- The Rust `machunt_audit/network_neighborhood.rs` previously queried `arp -an` only for duplicate-MAC scoring. It omitted the informational gateway, Wi-Fi, ARP rows, and duplicate address detail.
- `Report.notes` are rendered in the current Material report through `localized_machunt_note`; automation retains only a bounded summary, not report notes.
- The existing Machunt description already discloses process/network endpoint details and the persistent baseline. It must also disclose gateway, Wi-Fi name, and ARP neighbor output.

## Technical Decisions
| Decision | Rationale |
|---|---|
| Use the existing bounded process helper for each fixed system command. | Maintain timeout, output caps, process-group cleanup, and no-shell execution. |
| Cap each info command at five seconds/256 KiB; keep ARP at eight seconds/1 MiB. | Bound total scan time and memory while allowing a normal neighbor table. |
| Show at most 40 ARP rows at 384 characters each; cap gateway and SSID at 128 characters. | Bound transient report size and sanitize control characters. |
| Preserve duplicate-MAC score penalty at 4 points/one other finding, and expose the repeated MACs in the report. | Keep existing scoring while making the source warning actionable. |
| Do not set the report-wide finding truncation flag for informational display caps. | An informational row cap is distinct from the shared finding limit. |

## Resources
- `OSXUtility/Resources/machunt.sh`, section 20
- `runtimes/app-unified/src/features/security/machunt_audit/network_neighborhood.rs`
- `runtimes/app-unified/src/features/security/security_ui.rs`
- `runtimes/app-unified/src/features/platform/language.rs`
- `documents/loggers/2026-11-08-rust-cross-platform-integration.md`
