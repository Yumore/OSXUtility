# BeagleX 功能完整接入

日期：2026-10-22

## 需求

参考 [vegadrift007-arch/beaglex-mac](https://github.com/vegadrift007-arch/beaglex-mac)，将其功能完整接入 OSXUtility，同时保留现有 `OSXClam` 与 `OSXStats` 导航入口和原有页面。

## 功能范围

- 内存与进程实时监控、历史曲线、内存压力告警、阈值设置、自动 purge、进程终止建议。
- 恶意软件、启动项、网络进程和敏感权限扫描；手动/定期扫描及隔离到废纸篓。
- 分类缓存清理、大文件扫描、重复文件扫描。
- 应用卸载及用户级残留项清理。
- LaunchAgents、LaunchDaemons 与登录项管理。
- 可选桌面悬浮窗展示 CPU、RAM 与网络速率。
- 菜单栏监控沿用已有实现；现有 MacPorts、OSXClam、OSXStats 页面保持独立。

## 实施约束

本仓库 README 当前声明 MIT，上游声明 GPL-3.0。本次按功能说明独立实现 SwiftUI 页面与服务，不复制上游源文件、不改变仓库现有授权声明。危险或不可恢复操作采用确认流程，清理、隔离和卸载优先移动到废纸篓；自动内存释放默认关闭。
