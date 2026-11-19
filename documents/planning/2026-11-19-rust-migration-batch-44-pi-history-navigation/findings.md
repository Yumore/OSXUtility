# Findings

- Pinned pi-rust `/history` accepts an empty argument or `older`, `newer`, and `latest`; other arguments display usage. In its terminal UI it pages the current branch, while `/tree` is a separate branch-navigation command.
- Material's `app-agent` startup loads the current branch entries into `ChatMessage` history. The UI renders the complete list in one egui `ScrollArea`; it does not fetch history pages on demand.
- A Material viewport step is a suitable equivalent: older/newer move by the transcript viewport height, latest sets a maximum offset that egui clamps to the current bottom. This preserves all messages and branch state.
- `ScrollArea::stick_to_bottom(false)` is required for older/newer requests so the existing bottom-sticky chat behavior does not override the requested offset. After navigation, normal sticky behavior remains available; `latest` explicitly requests a maximum offset.
- Pure `/history` can be routed during an active run because it only changes scroll state. The queue intercept still requires no image or text attachments; attachment-bearing messages retain their existing behavior.
