# 已迁移旧语言源码清理记录

日期：2026-11-15（更新）

## 本次清理

移除 5 个没有外部调用或发行包引用、且已被 Rust Release 入口取代的 C# 启动器/终端源码：

- `runtimes/AntiDefenderEngineLauncher.AssemblyInfo.cs`
- `scripts/native/AntiDefenderEngineLauncher.cs`
- `scripts/native/AntiDefenderPowerShellBootstrap.cs`
- `scripts/native/AntiDefenderConPtyHost.cs`
- `scripts/native/AntiDefenderTerminalControl.cs`

Windows Release 由 `scripts/BuildDefenderExe.ps1` 构建 `app-cli` 提供的 `antidefender-release` 并部署 Rust GUI/CLI。仓库中没有受跟踪的 C# 项目或解决方案文件。

## 保留范围

- `AntiDefenderOpenFileResourceEnumerator.cs` 仍由 `ProcessManagement.psm1` 动态加载。
- `AntiDefenderTheme.cs`、`AntiDefenderMaterialForm.cs`、`AntiDefenderMaterialDialog.cs` 仍由进程管理 PowerShell UI 模块动态加载。
- Swift 源码仍与受跟踪的 Xcode 项目清单关联，且迁移需求仍记录未完成或未验收的功能；当前工作区的 Xcode 项目删除是本次之前的用户改动，本次不提交该删除。
- Android CleanAd Python 工作流仍在使用且未全部迁移；受跟踪的第三方 Python 源属于上游，Cargo 许可证收集器已由 Rust CLI 实现并仍作为构建工具使用。

## 复核

删除前检查了仓库内 C# 类型/文件名引用、PowerShell `Add-Type` 装载路径、Rust 发布脚本以及受跟踪的 `.csproj`/`.sln` 文件。保留项仍有明确 PowerShell 调用点。Rust/macOS 编译只用于确认删除没有影响统一 Rust 应用；Windows PowerShell UI 未在本机运行验证。

## 2026-11-15 后续复核

重新检查后没有发现可再删除且已完成 Rust 替代的产品功能源码。Tracked Xcode target 仍引用 Swift 文件；Android CleanAd Python 工具目录不是本仓库跟踪文件，且上游功能仍有未迁移缺口；4 个剩余 C# 文件仍被 PowerShell 模块动态加载。上次移除的 5 个孤立 C# 启动器/终端文件已在 `45fd0b64` 提交中完成。

## 2026-11-15 构建工具迁移

将原 `scripts/collect_unified_cargo_licenses.py` 改写为 Rust 工作区工具 `runtimes/app-license-collector`，并让 macOS `.app` 打包脚本调用该工具。保留原有 Cargo 依赖图筛选、许可证文件复制、egui/objc2 回退许可证和缺失报告行为；随后删除已无调用点的 Python 脚本。此项是构建工具迁移，不代表仍在使用的 Swift、CleanAd Python 或 PowerShell C# 兼容代码已完成迁移。
