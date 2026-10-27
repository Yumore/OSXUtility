# OSXStats 与 OSXLaunch 整合记录（2026-10-28）

## 变更

- 将侧栏菜单和页面标题 `Launch Items` 改为 `OSXLaunch`。
- 删除 OSXStats 的 `System Stats` / `Memory Monitor` 顶部切换标签，统一显示在一个滚动页面。
- 保留现有系统统计中的 RAM 概览、进程列表、刷新和内存清理；将内存压力历史和智能结束进程建议并入该页，去掉重复的内存卡片及进程列表。
- 保留结束进程前的确认和操作日志。

## 验证

- `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- `git diff --check` 通过。
- Xcode Debug 构建通过；未运行测试，也未进行运行时 UI 验证。
