# Task Plan: 全工程业务逻辑梳理

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

形成一份基于当前源码与项目文档的全工程业务逻辑说明，覆盖产品边界、平台入口、关键业务流、状态与数据来源、模块协作及待核实事项。

## Next Step

任务已完成；文档已本地提交，未推送。

## Current Phase

Phase 5

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Understand user intent
- [x] Identify constraints and requirements
- [x] Document findings in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define coverage and evidence approach
- [x] Identify product-level and platform-specific flows
- [x] Document decisions with rationale
- **Status:** complete

### Phase 3: Implementation

- [x] Create or update the canonical business logic document
- [x] Cross-check important flow descriptions against source
- [x] Avoid modifying application code
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Review document coverage and source links
- [x] Record validation scope and limitations
- [x] Check git diff for unrelated changes
- **Status:** complete

### Phase 5: Delivery

- [x] Independently review the resulting business logic map
- [x] Report findings, changed files, and limitations
- [x] Commit only task-owned documentation if the review passes
- **Status:** complete

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. 工程是否仅指 macOS 应用？已从仓库内容确认还包含 Windows 脚本、Rust 核心与 Android 集成，因此按产品仓库整体梳理，并区分可运行组成与上游/资源目录。
2. 文档放在哪里？已有 `documents/` 文档体系，优先检索是否已有总览，再更新或补齐。

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| 先做只读业务梳理与文档交付，不改业务代码 | 用户提出的是梳理逻辑，没有提出实现或修复要求 |
| 源码与现有文档优先，README 仅用于项目入口线索 | 仓库包含大量 vendored 和平台资源，避免把上游文档误认为本项目业务 |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| 初次模板替换未匹配技能模板中的原始阶段标记 | 1 | 读取实际模板后按原结构修改；业务探索尚未开始 |
| 首轮链接检查脚本有 Python 括号语法错误 | 1 | 简化检查脚本后继续；没有修改工程源码 |
| 文档空格检查发现日期行的 Markdown 双空格 | 1 | 改用显式 `<br>`；重新检查暂存改动 |
| 相对链接检查发现 HTCondor 包入口链接指向不存在的 `lib.rs` | 1 | 按 workspace 文件清单改为 `src/main.rs` |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
