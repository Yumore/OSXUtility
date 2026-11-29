# Findings & Decisions

## Requirements
- 优化 OSXUtility 的 macOS 使用体验，优先处理日常窗口与功能访问。

## Research Findings
- 统一 Rust 应用的 20 个 macOS 页面目前列在同一滚动区域。偏好设置在底部，与顶部功能相距较远。
- 现有托盘恢复只发送可见和聚焦指令。winit 在窗口处于最小化时会跳过聚焦。
- 应用和监控菜单栏菜单各有一条恢复路径，监控菜单未清除应用托盘隐藏状态。Dock 重开还未接入统一窗口。
- 现有应用委托用可选 Objective-C 方法保留了 Finder 与归档的打开事件，可以沿同一机制接收 Dock 重开。保留 winit 委托实例。
- 当前统一界面按上次设计保留原生标题栏，Material 互动行使用 40 点，支持系统、白天、黑夜和三种界面语言。

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| 搜索固定在侧栏顶部，设置固定在侧栏底部 | 调整窗口后两者仍可达。搜索按三语名称与常用功能词匹配，支持上下键和回车。 |
| 从页面路由触发原有的进入动作 | 侧栏点击和键盘搜索共用同一次切页，Kudu 设置延续进入时刷新。 |

## Issues Encountered
| Issue | Resolution |
|-------|------------|

## Resources
- `documents/demands/2026-11-23-global-ui-style.md`
- pinned egui 0.33.3 与 winit 0.30.13 的本地依赖源码
