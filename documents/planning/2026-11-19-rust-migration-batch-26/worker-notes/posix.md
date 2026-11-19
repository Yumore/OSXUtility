# POSIX Kudu Linux Firewall Status Audit

## Result

The pinned Kudu source has a Linux-only firewall posture feature that is absent from the Rust runtime, but it cannot be integrated as a POSIX provider/UI-only change. No source code was changed in this lane.

## Source-Proven Gap

- `scripts/kudu/upstream/src/main/platform/linux/security.ts:836-1045` implements `collectLinuxFirewallStatus()` as a read-only Linux health-report probe. It checks enforcing UFW first, then active firewalld, then an nftables input filter chain, then iptables. The probe has a 5-second command timeout and caps displayed raw rules at 3,000 characters. It returns the selected tool, active state, unique allowed ports, and a bounded rule excerpt.
- `scripts/kudu/upstream/src/main/services/cloud-agent.ts:1495-1560` calls this probe as part of `collectSecurityPosture()` and returns `firewallStatus`; `scripts/kudu/upstream/src/main/services/cloud-agent-types.ts:261-266` defines the field as null on Windows/macOS.
- No Rust `firewallStatus`, `allowedPorts`, or POSIX firewall-status provider exists. The Rust firewall types in `runtimes/app-core/src/features/security/kudu_firewall_audit.rs:91-100` are a separate Windows allow-rule review/change contract. The matching Rust page and localization entries are Windows-only. This is not a missing branch in the existing POSIX malware or privacy-trace provider.

## Integration Blocker

This Kudu behavior belongs to a cloud-agent health-report schema that OSXUtility does not currently expose in Rust. A POSIX-only function would be unreachable and would not complete migration. A real route needs a shared Rust security-posture result contract, a caller/health-report aggregation path, UI placement with simplified Chinese/traditional Chinese/English labels, and a platform-unavailable state. The upstream raw firewall excerpt also needs a privacy decision before the app persists or displays it. Those pieces cross the current lane's POSIX provider/UI scope, so I did not add dead code or widen the report contract locally.

## Validation

Read-only source comparison only. No tests, builds, runtime commands, UI checks, or firewall operations were run.
