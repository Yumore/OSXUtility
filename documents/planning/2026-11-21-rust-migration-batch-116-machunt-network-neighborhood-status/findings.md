# Findings & Decisions

## Requirements

- Query `route -n get default`, `ipconfig getsummary en0`, and `arp -an` with the existing 5/8-second timeouts and output bounds.
- Preserve gateway and Wi-Fi notes, bounded ARP inventory display, duplicate MAC detection, one medium finding, and the existing 4-point score penalty.
- Do not change any network state or add raw gateway, SSID, ARP rows, or duplicate addresses to the structured status summary.

## Research Findings

- Rust currently records gateway/Wi-Fi command failures in notes but has no structured statuses; success flags and UTF-8 validity are not consistently considered.
- ARP command errors can leave parsed partial evidence, but there is no status distinguishing that from a complete duplicate-free inventory.
- The existing CLI renderer supports status records; current Material/export schema does not serialize those records.
- The retained section treats an empty gateway/Wi-Fi result as informational and warns only when a duplicate MAC is observed.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Keep successful absent gateway/SSID as CLEAR. | Offline and non-Wi-Fi states are normal. |
| Treat ARP success with empty output as CLEAR, but nonempty unrecognized output as INCOMPLETE. | Avoid interpreting an output-format change as a complete clean scan. |
| Preserve duplicate detection from partial output and let incomplete coverage take status precedence. | Keep observed risk signals while being honest about query status. |
| Do not alter the existing gateway, SSID, or ARP report notes. | Preserve current report behavior and app-integration privacy boundary. |

## Validation Limits

- No tests or live network-neighborhood queries are planned unless requested.
- The locked offline Cargo check covers only the local macOS host; it does not validate GUI behavior or Windows/Linux targets/runs.
