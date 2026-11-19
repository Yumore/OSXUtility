# Findings

- Pinned pi-rust revision `668d7d7b570954715f7781bf22e005ad83d51b2e` uses a searchable model selector. An unmatched `/model <query>` opens it with that query prefilled; it searches model name, provider and ID. A unique exact model ID/provider-ID still switches immediately.
- Material `resolve_chat_model` already implements the unique exact-match path and returns no match for ambiguous IDs. Its previous ComboBox discarded unmatched text and displayed the full catalog without search.
- Both the `/model` command and toolbar selector use the current authenticated `available_models` list and `ChatClient::set_model`; changes remain session-scoped and do not update the saved default.
- The popup search now filters the same current catalog using the existing display label (`name · provider/id`). Empty and no-result states have three-language text.
