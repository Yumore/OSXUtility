# Findings & Decisions

## Requirements

- Pinned pi-rust `/skills` with no arguments lists the active skill registry.
- `/skills <name> [additional instructions]` invokes the exact named active skill and supplies optional instructions.
- Unknown names are reported without starting an agent turn.

## Existing Implementation

- Material `show_resources` already lists the current chat's loaded skills and invokes them via the existing `ResourceInvocation::Skill` path.
- Native slash skill invocations already flow through `ChatSlashCommand::Skill` and `ChatClient::invoke_skill`, with the existing busy-turn guard.
- Built-in names are reserved from extension dispatch, so `/skills` cannot be shadowed by an extension.
- The pinned pi-rust source at `668d7d7b570954715f7781bf22e005ad83d51b2e` is MIT licensed and implements the exact-name lookup before invoking the skill.

## Scope

- This slice only maps `/skills`; it does not change skill discovery, trust, reload, or execution policy.
- Material keeps its integrated resource disclosure and existing invocation workflow instead of adding a second selector.
