# 上游版本同步与 Rust 迁移计划（2026-11-29）

## Goal
同步当前活跃上游的适用版本和功能，将可独立闭环的差异接入现有 Rust 桌面程序。

## Next Step
本轮验收结果与变更随本地提交交付。

## Current Phase
Phase 5

## Phases

### Phase 1: 范围与基线
- [x] 查明当前分支、上次同步记录与已知迁移差异。
- [x] 从上游核对活跃来源的最新正式版。
- **Status:** complete

### Phase 2: 上游差异
- [x] 核对正式标签的固定提交与主要本地适配点。
- [x] 选择能通过真实 Rust 入口交付的功能。
- **Status:** complete

### Phase 3: 实现
- [x] 更新适用的依赖和来源记录。
- [x] 接通 Rust 功能入口并更新既有工程文档。
- **Status:** complete

### Phase 4: 检查与复核
- [x] 检查编译、来源差异、边界和相关变更。
- [x] 记录各项验证的范围。
- **Status:** complete

### Phase 5: 交付
- [x] 复核暂存区，将工程和记录归并为同一个本地提交。
- [x] 归纳已接入功能和剩余迁移差异。
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| 以正式发布标签为更新基线 | 发布标签可固定到可复核提交；移动分支与未发布功能另行记录。 |
| 通过现有 Rust 入口迁移功能 | 保留已有授权、预览、平台隔离与语言选择路径。 |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| 110 秒的整库归档下载多次未完成 | 停止重复传输；用固定提交读取 Kudu 与 Mole 所需文件，pi-rust 由 Cargo Git 缓存的提交获取源码。 |
| pi-rust 诊断补丁出现上游重载冲突 | 基于 0.33.0 新流程重新接入回调，在同一路径记录清理回执。 |
| 编译发现 SQLite 计数与新版 AgentHome API 差异 | 使用 SQL 整数类型和带检查的转换，传递当前用户 AgentHome。 |
| Material 入口遇到资源命令签名和远程消息事件变化 | 继续调用上游 JSON v1 接口，单独追加已保存的助手消息。 |
