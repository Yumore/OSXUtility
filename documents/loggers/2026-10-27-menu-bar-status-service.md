# 菜单栏独立状态服务实现记录（2026-10-27）

## 实施内容

- 新增 `MenuBarStatusService`，订阅监控快照与菜单栏指标设置，集中负责指标排序、紧凑数值格式化、内存状态颜色等级和无障碍摘要。
- 菜单栏指标横向优先展示 CPU、内存、SSD、网络；其他已启用指标跟随其后。
- `MenuBarMetricsLabel` 只消费状态服务发布的数据并负责绘制，使用固定内容宽度展开。
- 采样复用既有 `SystemMetricsMonitor`，避免为菜单栏再次创建重复的系统轮询。

## 验证

- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-menu-bar-status-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。
- `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 与 `git diff --check` 通过。
- Xcode 仅提示 scheme 未声明 supported platforms；未进行菜单栏实时 UI 操作验证。

## 2026-10-27 独立登录项与启动检测

- 新增 `OSXUtilityMenuBarAgent` 应用目标，构建时嵌入主应用的 `Contents/Library/LoginItems`。它在独立进程读取主应用监控设置，使用现有系统采样器每两秒更新横向菜单栏状态。
- 主应用新增 `MenuBarAgentService`，启动时异步查询 `SMAppService.loginItem` 注册状态；启用监控且未注册时尝试注册。偏好设置展示安装和批准状态，并提供重新检测入口。
- 独立登录项获准运行后，主应用关闭原菜单栏指标项，避免重复显示；服务未获准时仍使用原显示。服务单独记录运行日志。
- 独立菜单栏项点击后提供“打开 OSXUtility”；原菜单栏弹出的内存和进程详情仍属于主应用回退项，独立项当前不直接提供该弹出视图。
- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-menu-bar-agent-derivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。构建产物中的登录项包含 `com.yumore.OSXUtility.MenuBarAgent` 标识、`LSUIElement=true`，并含 arm64 与 x86_64 架构。
- 此次构建关闭了签名，尚未在已签名安装包上验证 ServiceManagement 注册、系统批准与菜单栏实时显示。
- 从构建产物直接启动登录项进程后，进程持续运行并写入“服务已启动”和当前监控项目日志；结束该进程后已确认退出。此项仅验证组件启动和设置读取，不代表系统登录项注册或菜单栏视觉效果通过。

## 2026-11-07 保存状态项位置

- 为 `OSXUtilityMenuBarAgent` 的唯一 `NSStatusItem` 设置固定 `autosaveName`，由 macOS 保存并恢复该状态项的位置。
- Apple 的公开 `NSStatusBar` API 让菜单栏从右侧向左扩展，未提供指定绝对插槽的接口；用户仍可按住 ⌘ 拖动排序。此改动保证系统分配或用户选定的位置能跨 helper 重启恢复，不强制改写用户已保存的位置。
- 本次未运行 Xcode 构建或菜单栏运行时验证。

## 2026-10-27 退出后消失修复

- 在当前未签名的 `/Applications/OSXUtility.app` 上，登录项文件存在，但 `SMAppService` 返回 `notFound`。临时签名副本也返回相同状态。对此增加用户级 `launchd` 登录项回退，注册方式与检测结果写入操作日志。
- 独立监控进程的指标拆为独立菜单栏状态项；默认显示 CPU、内存、SSD、网络，减少单个状态项超宽时只露出开头的情况。
- 详细分析和验证见 `documents/bugfixes/2026-10-27-menu-bar-agent-disappears.md`。
- 本机 Release 编译、安装和运行验证完成。主应用退出后，独立监控进程由用户级 `launchd` 保持运行，菜单栏仍显示 CPU、内存、SSD、网络读数。
