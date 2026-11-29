# macOS 工作区体验优化（2026-11-29）

## Goal
在 macOS 统一入口加快日常功能切换，并使隐藏、最小化和恢复窗口的行为清晰、一致。

## Next Step
本轮验收结果和工程改动随本地提交交付。

## Current Phase
Phase 5

## Phases

### Phase 1: 盘点使用路径
- [x] 检查侧栏可达性、窗口控制、菜单栏和 Finder 入口。
- **Status:** complete

### Phase 2: 确定交互
- [x] 使用现有 Material 色板和控件高度，侧栏承担导航，原生标题栏承担窗口控制。
- [x] 按任务分组并固定搜索和偏好设置。Dock 与菜单栏共用恢复路径。
- **Status:** complete

### Phase 3: 实现
- [x] 接通分组、过滤、键盘选择及现有页面进入动作。
- [x] 修正 macOS 窗口恢复和设置文案。
- **Status:** complete

### Phase 4: 复核
- [x] 核对入口、搜索、窗口语义和平台范围。
- [x] 执行编译检查并记录可验证场景。
- **Status:** complete

### Phase 5: 交付
- [x] 核对本轮文件，工程与文档一并提交。
- [x] 记录实际结果和验证范围。
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| 侧栏保留所有 macOS 页面，以分组排列 | 搜索是直接访问的补充，避免常用页面只能通过弹窗查找。 |
| 区分 Dock 最小化和关闭后隐藏 | 原生最小化交给 Dock；开启菜单栏图标时，关闭窗口走可恢复的隐藏路径。 |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| 预览侧栏按钮居中，设置上方有双线 | 让按钮直接参与左对齐布局，使用容器自己的单条分隔线。 |
| 预览工程初次缺少字体与 URL 依赖 | 补齐预览清单后使用锁定依赖构建。 |
