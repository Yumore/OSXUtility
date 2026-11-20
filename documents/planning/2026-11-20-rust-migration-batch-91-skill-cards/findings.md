# Findings & Decisions

## Requirements
- A `read` of `SKILL.md` should render as a skill invocation in the Rust Material transcript.
- Collapsed view shows the skill name without leaking the raw path or tool JSON; expanded view shows the skill Markdown body.
- Non-skill reads and all other tools keep the existing behavior.
- New labels must support Simplified Chinese, Traditional Chinese, and English.

## Research Findings
- The pinned dependency is `pi-rust` revision `668d7d7b570954715f7781bf22e005ad83d51b2e`.
- Upstream `rpi-cli::transcript_view::skill_tool_name` only matches tool name `read`, checks the last path segment against `SKILL.md` case-insensitively, normalizes backslashes, and derives the skill name from the parent directory.
- Upstream `ToolExecutionComponent` uses a dedicated skill card: collapsed view shows the skill name; expanded view shows the Markdown body after stripping frontmatter. It does not display ordinary tool arguments in that card.
- The app's `ChatToolExecution` is reconstructed for both history and live start/update/end events. The existing global tool expansion state can drive the Material card's collapsed/expanded skill body.
- Ordinary read results are currently shown as plain text unless tool details request Markdown; a detected skill read must set Markdown rendering explicitly.
- Tool end events can omit arguments, so the UI event merge must retain both the start event's `skill_name` and Markdown flag, just as it already preserves summaries and Bash metadata.
- The upstream skill renderer removes only a leading `---\n...\n---` frontmatter block from expanded content; preserve body text when no complete leading block exists.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Carry `skill_name: Option<String>` in `ChatToolExecution` and derive it from bounded JSON arguments. | Gives the Material UI one explicit signal for both live and historical calls. |
| Suppress compact path summaries and expanded raw arguments for skill calls. | Matches the skill-card intent and avoids exposing its implementation path in the transcript. |
| Reuse the existing three-locale language table for `Skill` and `Skill content` labels. | Keeps new UI copy localized without adding a parallel localization mechanism. |

## Resources
- Pinned upstream `crates/rpi-cli/src/transcript_view.rs`
- Pinned upstream `crates/rpi-tui/src/tool_execution.rs`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-unified/src/features/agent/agent_chat_ui.rs`

## Implementation Checkpoint
- app-agent now classifies bounded `read` arguments targeting a `SKILL.md` file, records the parent directory name, suppresses the generic path summary, and marks skill content as Markdown.
- Material cards now show a localized `[Skill] name` heading, hide raw arguments and output previews for skill calls, and render the Markdown body when expanded. The event merge preserves skill metadata when tool-end events omit arguments.
- The expanded body strips only a complete leading YAML frontmatter block, matching the pinned upstream behavior.
