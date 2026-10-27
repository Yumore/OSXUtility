# 菜单栏监控项在主应用退出后消失（2026-10-27）

## 现象与证据

- 安装包中的主应用退出后，菜单栏的 CPU 状态项随之消失；菜单栏空间有限时只看到 CPU 字样。
- `/Applications/OSXUtility.app` 包内实际包含 `Contents/Library/LoginItems/OSXUtilityMenuBarAgent.app`，但主应用日志显示 `SMAppService` 返回 `notFound`，登录项进程没有启动。
- 主应用和登录项均未签名。本机没有可用的代码签名身份；对临时副本进行临时签名后，系统仍返回 `notFound`。因此不能把 `notFound` 简单解释为包内没有该文件。

## 修复

- 保留 Apple ServiceManagement 登录项作为有受支持签名时的首选注册方式。当系统返回 `notFound` 时，将包内监控服务复制到用户的 Application Support，并通过用户级 `launchd` 登录项启动、保持运行；整个安装和状态检测在后台执行。
- 主应用识别本地登录项运行状态，成功接管后隐藏原 SwiftUI 菜单栏项。签名登录项可用时清理本地回退登录项，避免重复显示。
- 登录项通过应用标识查找主应用，适配从 Application Support 启动。指标在菜单栏分成独立状态项，单项宽度由其值决定；默认启用 CPU、内存、SSD、网络，其余项目可在偏好设置中开启。菜单栏可用空间仍由 macOS 和其他状态项决定。

## 验证

- Release 构建通过，主应用与嵌入的监控服务均为 x86_64/arm64 通用二进制；`project.pbxproj` 格式检查通过。
- 安装到 `/Applications/OSXUtility.app` 后，主应用操作日志记录本地登录项安装完成，监控服务日志记录服务启动及 CPU、内存、SSD、网络四项设置。
- 主应用运行和退出后分别截屏检查：四项均显示数值；退出后主应用进程消失，`launchctl print` 仍显示监控服务 `state = running`，独立服务进程仍存在，菜单栏指标继续显示。
- 本机没有开发者代码签名身份，因此未验证有受支持签名时的 `SMAppService` 注册路径；该路径仍由原逻辑管理。

## 影响范围

- 仅涉及菜单栏服务安装、状态切换、默认显示指标和登录项展示。
- 已保存的指标选择继续生效；修改默认值只影响此前没有保存过选择的用户。
