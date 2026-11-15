# 已迁移旧语言源码清理记录

日期：2026-11-15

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
- Android CleanAd Python 工作流仍在使用且未全部迁移；受跟踪的第三方 Python 源和 Cargo license 收集脚本分别属于上游/构建工具，不作为已迁移产品代码清理。

## 复核

删除前检查了仓库内 C# 类型/文件名引用、PowerShell `Add-Type` 装载路径、Rust 发布脚本以及受跟踪的 `.csproj`/`.sln` 文件。保留项仍有明确 PowerShell 调用点。Rust/macOS 编译只用于确认删除没有影响统一 Rust 应用；Windows PowerShell UI 未在本机运行验证。

## 2026-11-15 后续复核

重新检查后没有发现可再删除且已完成 Rust 替代的 Swift、Python 或 C# 源码，因此本轮没有新增源码删除。Tracked Xcode target 仍引用 Swift 文件；Android CleanAd Python 工具目录不是本仓库跟踪文件，且上游功能仍有未迁移缺口；Cargo 许可证收集 Python 脚本仍由 macOS 打包脚本调用；4 个剩余 C# 文件仍被 PowerShell 模块动态加载。上次移除的 5 个孤立 C# 启动器/终端文件已在 `45fd0b64` 提交中完成。
