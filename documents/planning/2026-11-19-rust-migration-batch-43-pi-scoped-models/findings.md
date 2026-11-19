# Findings

- Pinned pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` already exposes `settings.scoped_models` and accepts both bare model IDs and `provider/model` entries. An empty setting means all authenticated catalog models participate in Ctrl+P cycling.
- Upstream keeps an out-of-scope current model in the cycle sequence so the next model-cycle action can enter the configured scope. Session model selection is not persisted as the global default.
- Material already has an authenticated per-session model catalog and a `ChatClient::set_model` path. Settings load/save APIs are available from the pinned pi-rust settings module.
- The new Material selector saves provider-qualified identities so same-ID models from different providers are distinct. It expands legacy bare IDs across matching currently loaded providers and preserves unmatched saved entries until the user clears the scope.
- Ctrl+P is consumed before the egui TextEdit processes it, only while the composer is focused, the turn can switch models, and the model/thinking/tool/scope popups are closed. Pure `/scoped-models` remains a local UI command during a running turn; messages carrying attachments continue through the existing queue path.
- Validation on this host can establish Rust compilation and static/localization checks only. GUI interaction and Windows/Linux builds/runtime remain unverified.
