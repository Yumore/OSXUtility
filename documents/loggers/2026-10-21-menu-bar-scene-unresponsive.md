# 2026-10-21 状态栏 scene 无响应修复日志

- 用 `open -n build/Release/OSXUtility.app` 复现启动后主线程约 100% CPU。
- `sample` 堆栈落在 SwiftUI `AttributeGraph` 更新递归，没有发现应用崩溃日志。
- 隔离对照：关闭监控仍复现；移除 `MenuBarExtra` scene 后空闲；保留完整窗口及监控并改用独立 `@State` 插入绑定后恢复空闲。
- 将采样器移到独立 actor，避免 IOKit 与系统资源查询同步运行在主 actor。
- 最终 Release 编译通过；监控开启启动后主线程在事件循环等待，未再复现持续占满一个核心。
