# Findings & Decisions

## Requirements

- Run `/usr/sbin/lsof -nP -iTCP -sTCP:LISTEN` and `...-sTCP:ESTABLISHED` with the existing 5-second timeout and 1 MiB per-stream bound.
- Preserve system-listener filtering only when root, non-root visibility note, 40-row and 384-character display bounds, and the 16 KiB note cap.
- Keep socket rows informational; do not add risk findings just because sockets exist.
- Preserve partial rows from failed commands and report collection state separately.

## Research Findings

- The Rust collector currently records failures and caps in notes but adds no structured statuses or global truncated state.
- `lsof` stdout is decoded lossily; missing/unrecognized headers, invalid UTF-8, and empty output are not distinguished.
- Non-root scans already warn that sockets owned by other users may not be visible.
- The standalone Machunt CLI renders structured statuses, while app-integration mode skips this collector.

## Technical Decisions

| Decision | Rationale |
|----------|-----------|
| CLEAR describes completed inventory collection, not absence of open sockets. | Normal socket rows are not findings in the source behavior. |
| Require the expected `COMMAND` header to recognize output, including an empty inventory. | Empty or changed output shape must not be mistaken for a complete scan. |
| Mark both inventories incomplete for non-root visibility. | The existing note says other users' sockets may be hidden for the network audit as a whole. |
| Keep row details in the existing report notes only. | Status summaries should not duplicate host/process/port details. |

## Validation Limits

- No tests or live `lsof` inventory are planned unless requested.
- The locked offline Cargo check covers only the local macOS host; it does not validate GUI behavior or Windows/Linux targets/runs.
