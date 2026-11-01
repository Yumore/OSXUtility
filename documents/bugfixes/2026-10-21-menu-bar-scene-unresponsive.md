# 2026-10-21 状态栏监控导致应用无响应

## 现象与定位

启动 Release App 后进程持续占用约一个 CPU 核心。`sample` 显示主线程在 SwiftUI `AttributeGraph` 更新过程中反复递归。把状态栏总开关关闭后仍会复现；移除 `MenuBarExtra` scene 后进程恢复空闲。最小窗口也保持空闲，定位到菜单栏 scene 的插入状态绑定。

原实现将 `MenuBarExtra(isInserted:)` 直接绑定到 `MenuBarMonitoringSettings` 的 `@Published isEnabled`。改为独立 `@State` 并在偏好设置的总开关更新时同步后，监控开启状态下启动不再出现持续递归。

## 修复

- App 使用独立的 `isMenuBarExtraInserted` 状态管理菜单栏 scene 插入。
- 偏好设置总开关同时更新持久化监控设置和 scene 插入状态。
- 将指标采样器改为独立 actor，避免同步 IOKit、卷属性和网卡读取占用主线程。
- 监控关闭时取消轮询、清空读数并忽略在途采样结果；重新启用前重置 CPU 和网络基线。

## 验证与限制

Release 构建通过。以监控开启状态启动完整 App 后，约 28 秒时进程 CPU 降至空闲水平；之后的 2 秒 `sample` 中主线程主要等待在 AppKit 事件循环。未通过自动化界面点击偏好设置总开关，开关同步路径经过编译检查，仍应在目标机器上确认交互行为。
