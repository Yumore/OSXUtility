# 已迁移旧语言源码清理记录（更新至 2026-11-23）

日期：2026-11-19（更新）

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

## 2026-11-15 前次清理复核

- 该次复核时没有发现可安全新增删除的源码。仓库仍跟踪 138 个产品 Swift 文件和 2 个 Swift smoke-test 文件；当时 Xcode 工程清单仍列出各产品 target。Rust 迁移计划仍明确留有 legacy parity audit 和多平台映射复核。
- 仍跟踪的 3 个 C Cleaner Plus Python 文件包括 `scripts/cCleanerPlus/upstream/main.py` 和该上游目录中的两个测试源码。新建 Windows 定时清理任务已由 Rust CLI 执行；Python 命令路径只用于识别和显式迁移旧任务，不能据此认定新任务仍调用 Python。`main.py` 仍是保留在仓库中的旧上游 UI/功能实现，须先完成剩余功能 parity 审计再清理。Android CleanAd 上游实现不属于 Git 跟踪源码，Rust 迁移计划也明确要求完成安全/功能验收前保留。
- 4 个剩余 C# 文件均有 PowerShell 动态加载点：进程管理加载 open-resource enumerator；进程管理与高资源进程提示加载主题、窗体和对话框类型。它们仍属于可达兼容流程。
- 因此本轮没有删除 Swift/Python/C# 文件。已删除的 5 个孤立 C# 启动器/终端源码及 Python Cargo 许可证收集脚本继续由先前迁移记录覆盖。

## 2026-11-15 已迁移 Swift target 清理

- 删除旧 Finder Sync target 的 Swift 实现及其专属 Info.plist/entitlement；Rust `runtimes/finder-uninstall-extension` 已实现 Finder 右键菜单与卸载 URL 转交，并由 `scripts/package_unified_macos.sh` 构建、嵌入和签名。
- 删除旧菜单栏 helper 的 4 个 Swift 源文件；统一 Rust app 的 `--menu-bar-agent` 入口已替代该 target，并由同一 macOS 打包脚本嵌入为登录项 helper。
- 主应用 Swift 源码仍含未完成的功能对等；C Cleaner Plus Python UI 尚未完成 parity；4 个 C# 文件仍由 PowerShell 动态装载。这些文件继续保留。
- 将工作区已有的 Xcode project/workspace 删除与对应旧 target 源码清理一并纳入本次变更，避免保留指向已删除文件的旧 target 引用。旧 Swift 主应用构建入口因此退役；其他尚未迁移的 Swift 源码仍保留作功能对照，不能据此宣称 Rust 已完成全量功能对等。
- 复核 Rust target、打包脚本和迁移记录中的运行职责后清理。未运行 Swift 构建；本机 Rust app 检查不覆盖 Finder 回调、Launch Services 或登录项实机行为。

## 2026-11-16 Windows 进程管理旧链路退役

- 对完整仓库做调用图核对后，确认 `ProcessManagement.psm1`、`ProcessManagementUi.psm1`、`HighResourceProcessCheck.psm1`、`HighResourceProcessCheckUi.psm1` 仅互相引用；外部调用点仅为旧 PowerShell 测试。Windows Release/统一 Material app 的构建与启动入口没有加载这些模块，`Invoke-DefenderMaintenance -Mode HighResourceProcessCheck` 直接进入 Rust CLI。
- Rust 替代面已包含统一 Material 进程管理/高资源进程页、Windows 系统句柄资源搜索、进程快照与进程树安全处置、签名核验、持久化引用预览/处置及复核后的目录删除。功能映射及剩余 Windows 实机/目标构建限制见跨平台整合需求。
- 删除上述四个不可达 PowerShell 模块和四个仅由其动态加载的 C# 类型；移除仅针对旧模块的 PowerShell 测试入口/用例。`app-core` 已有进程名归一、高资源候选分组、身份变化、取消和处置边界测试；本次没有运行测试。
- 复核范围：全仓库源码引用、PowerShell `Import-Module`/`Add-Type` 调用、Release 入口、Rust UI/provider/CLI 入口。尚未运行 Windows target 编译或真实系统进程/句柄操作；因此本次证明的是代码引用退役和 macOS host 编译，不代表 Windows 实机验收。
- 验证：删除后活动 scripts/Rust 源码中的旧类型/模块引用搜索为空，`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。额外把 Windows 专用 `app-cli` 强行作为 macOS host 检查时失败，错误来自未改动的 `app-platform-windows` 中 Windows API/条件分支代码；这不构成 Windows target 编译结果。未运行测试或 GUI。

## 2026-11-16 已迁移 Swift 源码清理

- 删除 35 个已由 Rust `app-unified` 功能覆盖且不再需要保留给未迁移 Swift 调用链的文件：旧 SwiftUI `ContentView`/App 入口、Cleanup、Downloads、Hosts、Screenshots 模块，以及两个旧 Swift smoke-test 源文件。未删除 Applications、MacPorts、Monitoring 或 `AppTheme`：未迁移的 Swift Archives、Automation 和 Security 源码仍调用其中的 `PortsManager`、监控快照/采样器及主题类型，需等这些调用路径改为 Rust 后再清理。
- `OSXUtilityUpdateManager.swift` 和 `SoftwareUpdatePreferencesView.swift` 保留；Rust 统一入口尚未提供 OSXUtility 自身 Sparkle 稳定/Beta/Nightly 更新设置。`scripts/cCleanerPlus/upstream/main.py` 和两个上游 Python 测试也保留：Cleaner Plus 的 Rule Store 页面操作还未进入 Rust UI。当前 Git 跟踪的 C# 源文件为 0；Cargo vendored 依赖中的 3 个 Swift 示例不属于产品代码，保留不动。
- 静态复核确认：没有活动 Xcode project/workspace 构建入口；删除范围有 Rust UI/provider 对应实现，Rust app-unified 未引用已删除 Swift 文件。README 已把 Rust 标为当前入口并移除过时的 Xcode 构建说明。未运行 Swift 构建、Rust 测试、GUI 或 Windows/Linux 实机验收。

## 2026-11-16 规则商店接入后的源码清理复核
- Rust Material Cleanup 已接入规则商店索引加载/刷新、规则包详情、下载导入、缓存回退和有效缓存管理；故旧 Cleaner Plus Rule Store 不再是缺少 UI 的单项功能。
- 当前复核：`OSXUtility/` 仍有 100 个受跟踪 Swift 源文件，未迁移/未完成验收的 Swift Archives、Automation、Security 调用链仍依赖部分旧模型与服务；Cleaner Plus 上游仍有 3 个受跟踪 Python 源/测试文件，当前只迁入 Rule Store 页面，尚未完成对整个多页面 `main.py` 的逐页功能及兼容责任审计；受跟踪 C# 源码为 0。此次没有新增删除 Swift/Python 文件，避免将部分页面迁入误判为整个文件已完成迁移。
- 既有提交已删除 35 个 Rust 已覆盖且不再依赖的 Swift 文件；独立 C# 启动器及不可达进程管理链也已在先前提交清理。Cargo toolchain 内第三方 Python/Swift 文件不属于产品源码，不动。
- 验证等级：锁定离线 macOS host cargo check、定向格式检查、39 项本地化键静态检查、空白检查通过；Windows Rust target 标准库未安装，Windows UI/provider 目标编译与实机行为未验证。未运行测试或 GUI。

## 2026-11-17 已迁移 Swift 源码清理
- 删除未被任何产品源码引用的 `OSXUtility/AppIconView.swift`。全仓库符号检索未发现 `AppIconView` 或 `AppIconSimpleView` 调用点；文件只提供旧 Xcode Preview 图标生成器，旧 Xcode target 已退役。
- 保留 11 个已生成的 `AppIcon.appiconset` 资源文件；`scripts/package_unified_macos.sh` 直接从该资源目录构建图标，不依赖 Swift 生成器。
- 当前跟踪清单为 99 个 Swift、3 个 Cleaner Plus Python、0 个 C# 源文件。其它剩余 Swift/Python 仍有未完成的功能对等或旧 Swift 跨模块依赖，本次不删除。
- 复核：Swift 符号引用搜索为空，图标资源仍被跟踪且打包脚本路径存在，`git diff --check` 通过；未运行构建、测试或 GUI。

## 2026-11-17 已迁移 Swift 界面清理
- 删除 Rust `app-unified` 已承接的 5 个 MacPorts Swift 页面视图与专用 `SearchState`，以及 Rust Monitoring 已承接的 `OSXStatsView`、高内存建议视图和旧进程操作服务，共 9 个 Swift 源文件。
- MacPorts 包清单、搜索、端口详情、安装队列、更新/卸载与源管理已有 Rust 包页面和 provider；监控统计、前 30 个进程及带确认的进程处置已有 Rust Monitoring 页面。Rust 进程处置会重新核对进程身份。
- 保留 `Port.swift`、`PortsManager.swift`、`PrivilegedPortCommandBuilder.swift`、系统指标共享快照/采样器等旧 Swift 类型：仍未迁移的旧 Applications、Archives、Automation、Monitoring、Security 源码存在明确调用点。自更新设置也仍有功能缺口。
- 当前受跟踪产品源码为 90 个 Swift、3 个 Cleaner Plus Python、0 个 C#。Cleaner Plus 的 Python 主程序和两个测试继续保留：规则商店已迁入，但整套旧 UI/工作流没有完成对等迁移。Cargo toolchain 内 Python/Swift 文件不是产品源码。
- 复核为静态调用点及功能映射检查；未运行构建、测试或 GUI。Windows/Linux 目标构建和各平台实际 UI 行为仍需单独验收。

## 2026-11-16 已迁移 Swift 界面再次清理

- 删除 5 个没有 Swift 调用点、且 Rust 统一页面已承接相应界面的旧视图：Applications 工作区、OSXUnzip 归档页、BeagleX 自动化历史、启动项管理和 OSXClam 专用页。
- Rust `app-unified` 的 Applications、Archives、Automation、ClamAV Security 页面分别承接这些界面流程。归档底层 Swift 服务、Automation/Security 共享类型及其他仍存在功能缺口或跨模块调用的 Swift 源码继续保留。
- OSXUtility 自更新偏好仍未迁入 Rust；Cleaner Plus 的 Python 主界面与两个测试仍有未迁移工作流；菜单栏监控还有 parity 复核项。本次未删除这些文件。Cargo 工具链内第三方语言源码也不属于产品清理范围。
- 删除后产品源码清单为 85 个 Swift、3 个 Cleaner Plus Python、0 个 C#。全仓 Swift/Python 清单另含 Cargo 工具链中的上游文件，不能作为产品源码数量。
- 复核了 Swift 符号/文件引用及没有受跟踪的 Xcode project/workspace 构建清单；`git diff --check` 和删除后引用检索通过。未运行构建、测试、GUI 或跨平台实机验收。

## 2026-11-16 已迁移 Archives 源码清理

- 删除旧 Swift Archives 的 5 个模型与服务文件。它们的类型只在 Archives 旧模块内部互相引用，没有其他产品 Swift 调用点；旧 Archives 页面已删除，统一 Rust 页面已承接预览、解压与压缩、取消、默认打开处理及当前支持格式。
- 清理后受跟踪产品源码为 80 个 Swift、3 个 Cleaner Plus Python、0 个 C#。Python 主界面仍有未迁移工作流；没有 C# 产品源码可删除。Cargo 工具链中的第三方语言文件不计入产品源码。
- 静态检查确认旧 `OSXUnzip*` Swift 类型在产品源码中无剩余引用；`git diff --check` 通过。此处为删除已迁移 Swift 源码，未运行构建、测试、GUI、归档样例或跨平台实机验收。

## 2026-11-16 OSXUtility 自更新迁入 Rust 后清理 Swift

- Rust Applications 页现提供 OSXUtility 自更新设置：每日自动检查、stable/beta/nightly 频道、手动检查和显式安装并重启；首次载入时兼容导入旧 UserDefaults 中的自动检查与频道选项。自动检查只提示，不会静默安装。
- 更新包继续复用 Rust Sparkle appcast 与签名安装流程，支持经 HTTPS 获取 ZIP/DMG、EdDSA 包签名、bundle/version/code-signature 校验、暂存替换和回滚。macOS 打包脚本写入 update feed、公钥和版本；发布签名公钥通过 `OSXUTILITY_SPARKLE_PUBLIC_ED_KEY` 注入，不在仓库保存密钥。
- 删除旧 `OSXUtilityUpdateManager.swift` 与 `SoftwareUpdatePreferencesView.swift`，并移除旧 Swift Monitoring Preferences 中对应的注入和调用。Rust detached helper 会等待主程序退出后重用现有 installer；安装目录须允许当前用户写入，不会请求管理员权限。
- 清理后受跟踪产品源码为 78 个 Swift、3 个 Cleaner Plus Python、0 个 C#。Python UI 的其他旧工作流仍未迁完，因此保留其主程序和测试。
- 验证：macOS host 锁定离线 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、新 Rust 模块定向 `rustfmt --check`、打包脚本 `bash -n`、更新文案静态检查和 `git diff --check` 通过。未运行测试、网络 appcast 查询、GUI、真实安装/重启、Release `.app` 打包或 Windows/Linux 构建。

## 2026-11-16 OSXUtility About 页面迁入 Rust

- Rust 统一应用新增 About 导航页，展示应用图标、版本/构建号、作者、用途说明、GitHub 链接和版权信息，文案支持简中、繁中、英语。
- 删除旧 Swift `AboutView.swift`。删除前检查产品源码引用；该视图只有自身 Preview，没有其他调用点，About 内容现由 Rust 页面承接。
- 当前产品源码清单：77 个 Swift、3 个 Cleaner Plus Python 源/测试、0 个受跟踪 C#。Cleaner Plus 主 UI 的规则管理和清理执行仍未迁完，故保留 Python 文件。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、新 About 模块 `rustfmt --check`、三语文案键/调用点复核、`AboutView` 旧引用检索和 `git diff --check` 通过。整文件 rustfmt 检查会触及多个既有格式差异，未对大型共享源码执行批量格式化。未运行测试、GUI、Release 打包或 Windows/Linux 构建。

## 2026-11-16 additional migrated Swift cleanup

- Removed `OSXUtility/Features/Monitoring/Views/MenuBarMetricsView.swift` and `OSXUtility/Features/Monitoring/Services/MenuBarStatusService.swift`: no remaining product call sites referenced the Swift view/service, and Rust's menu-bar agent/tray renders configured system metrics and exposes open/quit actions.
- Removed `OSXUtility/Features/Shared/Views/EmptySelectionView.swift` after a repository-wide call-site search found only its declaration. It was an orphaned SwiftUI helper, not an active feature path.
- Kept `MenuBarMetricsWindow.swift` and `MonitoringPreferencesView.swift`: the detailed memory/process display and full preferences surface still have behaviors not matched feature-for-feature in Rust. Kept Cleaner Plus `main.py` and both Python tests because rule editing and safe rule-driven execution remain incomplete. No tracked C# sources remain.
- Product source inventory after cleanup: 74 Swift files, 3 Cleaner Plus Python files, and 0 C# files. Vendored toolchain examples are excluded.
- Validation: full-repository symbol search for the deleted Swift types, tracked-source inventory, and `git diff --check` passed. No build, tests, GUI, or cross-platform runtime validation was run.


## 2026-11-16 已迁移 Applications 与 ClamAV 界面清理

- 删除旧 Applications 的 5 个 SwiftUI 视图（应用管理、卸载审阅、Homebrew 软件包、最近卸载记录和更新徽标）；Rust `app-unified` 已提供应用列表/集合、包管理、受审阅卸载、App Group 残留复核、更新与卸载历史页面。
- 删除旧独立 `ClamAVView.swift`；Rust Security 页已承接 ClamAV 状态、扫描、签名更新、隔离及计划任务界面。ClamAV Swift 服务仍被未退役的旧 BeagleX 安全调度/扫描调用，因此保留服务和调用方，不把单页迁移误判为整条 Swift 安全链完成。
- 全仓库 Swift 引用检查确认旧 Applications 页面之间的引用随页面组一并删除，Rust 入口不引用旧 Swift 文件；没有受跟踪的产品 Xcode 项目/工作区。清理后受跟踪产品源码为 74 个 Swift、3 个 Cleaner Plus Python、0 个 C#。Cleaner Plus 规则执行功能仍未完全迁移，Python 主程序及测试保留。
- 验证：Rust 替代模块、旧页面符号引用、产品源码数量及 `git diff --check` 静态检查；未运行测试、GUI 或平台实机验证。

## 2026-11-16 已迁移监控窗口清理

- 删除旧 `MenuBarMetricsWindow.swift` 和仅供该窗口使用的 `OSXStatsManager.swift`。旧窗口提供的内存细分、进程概览和手动 purge 已分别由 Rust Monitoring/Memory Automation 页面承接；主机内存细分及菜单栏指标也由 Rust provider 提供。
- 全仓 Swift 引用检查确认 `MenuBarMetricsWindow` 没有调用点，`OSXStatsManager` 只由该窗口使用。保留 `MonitoringPreferencesView.swift`：其 App Store storefront 区域偏好尚未迁入统一 Rust 设置；也保留被旧自动化兼容源使用的进程采样类型。
- 本次未删除 Cleaner Plus Python：`main.py` 的规则执行和安全流程仍在迁移中。受跟踪 C# 源码为 0，没有 C# 文件可删除。产品 Swift 工作区清理后为 66 个文件（提交前工作树统计）；Cargo/vendor 源码不计入。
- 复核为 Rust/Swift 静态引用和功能映射检查；`git diff --check` 通过。未运行构建、测试、GUI、系统内存操作或跨平台实机验收。

## 2026-11-16 已迁移 Swift 源码清理复核

- 删除 9 个已有 Rust 替代且不再承担旧 Swift 调用链职责的源码：Applications 自定义集合模型/存储、Finder 卸载 URL 请求模型/协调器、Homebrew 已安装包模型/列表服务、BeagleX 启动项模型/服务，以及无剩余调用点的 `ThemedSearchField.swift`。Rust 应用集合会从旧 macOS `CFPreferences` 数据导入；Finder URL 现由 Rust AppKit delegate 接收并送入卸载复核；Homebrew 已安装清单和 macOS LaunchAgents/Daemons 操作均已接入 Rust Material 页面。
- 保留 `AppTheme.swift`，因为仍保留作迁移对照的 `BeagleXSecurityView.swift` 使用其颜色样式。其他 Applications/Automation/Security/Monitoring Swift 源码仍存在未迁移调用链或功能缺口，也继续保留。
- Cleaner Plus 的 3 个 Python 文件仍包含未迁移的规则执行/安全流程，本次未删；受跟踪 C# 源码数量为 0，没有可清理的 C# 源码。Cargo/toolchain 内第三方语言源码不属于产品源码。
- 清理后受跟踪产品源码为 57 个 Swift、3 个 Cleaner Plus Python、0 个 C#。复核包括全仓产品调用点、旧数据导入、Finder URL 路由、Homebrew 包清单及 macOS 启动项操作映射；未运行构建、测试或 GUI。

## 2026-11-16 macOS 应用卸载服务迁入 Rust 后清理

- 删除旧 Swift `BeagleXApplicationService.swift`、`BeagleXManagedApp.swift`、`ApplicationUninstallRecord.swift` 和 `ApplicationUninstallHistoryStore.swift`。全仓源码检索确认这些实现只在旧服务内部互相引用，没有其他 Swift、Rust 或脚本调用方。
- 对应能力由 Rust `macos_app_uninstall.rs`、`macos_app_uninstall_ui.rs`、`app_group_ownership.rs` 和 `uninstall_history.rs` 承担：应用发现、Bundle ID/Team ID/App Group 残留候选、执行前重新核验、移入用户废纸篓、历史记录、恢复和遗忘操作均已有统一入口实现。Rust 继续读取 `~/Library/Application Support/OSXUtility/uninstall-history.json`，并按 Swift 日期参考时钟转换旧记录时间，保留本地历史兼容。
- 同步更新 Uninstally 集成需求文档中指向 Swift 服务和审阅弹窗的过时实现路径。保留其它仍由旧 Swift 调用链使用或尚未达到 Rust 对等的 Applications、Monitoring、Automation、Security 和 MacPorts 源码；Cleaner Plus 的 3 个 Python 源/测试仍待清理执行与完整工作流迁移，无受跟踪 C# 产品源码。
- 当前受跟踪产品源码为 53 个 Swift、3 个 Cleaner Plus Python、0 个 C#。复核包含删除后类型引用扫描、历史文件路径/日期兼容检查和 `git diff --check`；没有运行构建、测试或 GUI，不能据此宣称真实卸载/恢复或跨平台 UI 已验收。

## 2026-11-16 C Cleaner Plus 规则管理与执行迁入 Rust

- 统一 Windows Cleanup 新增 Cleaner Plus 规则编辑、启停、排序、导入/导出与持久化页面，并将已保存的内置/自定义规则接入独立扫描和复核流程。扫描有规则数、目录项、候选数、错误数和运行时上限；取消、错误或达到上限的扫描不能进入执行。
- 执行前冻结候选选择、回收站/永久删除模式、系统还原点选项和风险确认；再弹出列出首批候选的二次确认。Windows provider 重新验证本地路径、规则根、文件类型、扫描后大小/修改时间及重解析点；永久删除递归检查取消与目录/时间上限，并对只读或占用项尝试清除只读属性/安排重启删除。
- 操作结果和 Automation 历史不写入目标路径；worker 意外停止时记录“逐项结果未知”，要求重新扫描核对，不伪报成功/失败数量。扫描、确认、结果和历史文案支持简中、繁中和英语。
- Cleaner Plus Python 主程序和两个测试仍保留：本次完成的是规则管理与规则驱动清理链，旧 UI 还有其他工作流尚未全量对齐；不据此删除主程序或测试。再次清点后，受跟踪产品源码为 53 个 Swift、3 个 Cleaner Plus Python、0 个 C#。剩余 Swift 仍有未迁移功能，例如旧 `ApplicationsSourceSearchService.swift` 的 Komi/Repo Store 查询尚无 Rust 对应实现；本轮没有可整文件安全移除的 Swift/Python 源码，也没有剩余 C# 源码。
- 验证：定向 `rustfmt --check`、规则执行文案键检索、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。当前机器没有 `x86_64-pc-windows-gnu` 标准库 target，因此 Windows 条件编译/provider 未由本次 Cargo 检查覆盖；未运行测试、GUI、Windows 清理操作或 Linux/Windows 构建。

## 2026-11-16 本次已迁移源码清理复核

- 按用户请求重新清点 Git 跟踪的产品源码，排除 `runtimes/toolchains/` 第三方工具链内容：Swift 53 个、Python 3 个、C# 0 个。
- 本次没有删除源码。Cleaner Plus 的 `main.py` 仍含未完整对等迁入 Rust 的页面与兼容流程；两个 Python 测试还覆盖旧清理表格交互及计划任务、卸载和启动设置等遗留行为，不能视作整文件已被 Rust 替代。受跟踪 C# 文件为 0，无待删 C# 源码。
- 剩余 Swift 源码仍有未完成对等或被其它遗留链依赖：Applications 的 Repo Store 搜索与 GitHub Release 安装尚未迁入 Rust；`MonitoringPreferencesView.swift` 仍含 App Store storefront 区域设置缺口；`BeagleXSecurityView.swift` 仍承载未完成的旧安全工作流，`AppTheme.swift` 供该视图使用。静态类型引用复核未找到同时满足“Rust 功能已对等、且无剩余依赖”的整文件删除候选。
- 本次仅更新清理记录，未改动源码；保留工作区已有 `.DS_Store` 和 `security_ui.rs` 用户改动。复核依据为 Git 跟踪清单、Swift 类型跨文件引用扫描、Cleaner Plus Python 页面/测试引用和既有迁移计划；未运行构建、测试或 GUI。

## 2026-11-16 Repo Store 迁移后的源码清理

- Repo Store 搜索和 GitHub Release 安装已迁入 Rust Packages 后，删除对应旧 Swift `ApplicationsSourceSearchService.swift` 和 `ApplicationPackageInstaller.swift`，并移除 `PortsManager.swift` 中仅服务于该安装器的入口、进度集合和互斥检查。全仓产品源码及脚本检索未发现这些旧类型/方法的剩余调用。
- 清理后受跟踪产品源码为 51 个 Swift、3 个 Cleaner Plus Python 文件、0 个 C# 文件；Python 主程序和两项测试仍覆盖未迁完的页面与兼容行为，未删除。受跟踪 C# 已为 0，无 C# 源码可清理。
- 复核：锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，`rustfmt` 新 Repo Store 模块及旧符号引用扫描通过；未运行测试、GUI、Release 打包或 Windows/Linux 构建。工作区原有 `.DS_Store` 与 `security_ui.rs` 修改未纳入本次变更。

## 2026-11-16 App Store storefront 偏好迁移及源码清理复核

- Rust UI 偏好现支持美国、中国大陆、台湾、日本、英国、加拿大、澳大利亚七个 App Store storefront。macOS 首次读取时从旧 `applicationUpdateStoreRegion` 偏好兼容导入；持久化值采用地区白名单，缺失或无效值回退美国。Packages 的 App Store 目录可切换地区，搜索请求使用选择的 `country` 参数；切换时清除旧结果，搜索运行期间禁用地区控件。
- 清理复核未发现可新增整份删除的 Swift/Python 源码：产品 Swift 仍有未迁完的 Monitoring Preferences、BeagleX Security 和旧跨功能依赖；Cleaner Plus `main.py` 和两个 Python 测试仍覆盖尚未完整迁入 Rust 的页面/兼容流程。当前 Git 跟踪数仍为 51 个 Swift、3 个 Python、0 个 C#。Cargo/vendor/toolchain 内第三方源码不属于产品清理范围。
- 编译：锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、App Store 网络请求、Release 打包或 Windows/Linux 构建；本次没有删除旧源码，工作区原有 `.DS_Store` 与 `security_ui.rs` 修改继续保留且未纳入改动。

## 2026-11-16 MacPorts 钥匙串凭据迁移与监控偏好源码清理

- Rust Packages 的 MacPorts 页新增管理员密码控件：用 macOS Security Keychain 读写旧服务 `com.yumore.OSXUtility`、当前用户账户下的 generic-password 项，先通过管理员授权执行 `/usr/bin/id -u` 验证密码；支持检查、更新和忘记。输入框遮蔽密码并支持简中、繁中、英语。MacPorts 单项操作、安装队列、批量升级、自更新和来源同步统一读取已保存凭据；没有可读凭据时继续使用 macOS 管理员授权对话框。
- 密码通过 `osascript` 标准输入传递，不放入进程参数；内存中的密码缓冲区使用 `zeroize` 清理，授权错误输出会遮蔽原密码及 AppleScript 转义形式。钥匙串查询沿用旧应用 bundle service 与系统用户短名，保持旧凭据兼容。
- 删除已由 Rust Settings、Monitoring 和 Packages 页面承接的 `MonitoringPreferencesView.swift`，以及只服务于该视图/旧菜单栏链路的 `MenuBarAgentService.swift`、`LocalMenuBarAgentService.swift`、`BeagleXDesktopOverlayManager.swift`、`BeagleXDesktopOverlayView.swift`。继续保留仍被旧监控与自动化源调用的指标、采样和快照类型。
- 清理后 Git 跟踪产品源码为 46 个 Swift、3 个 Cleaner Plus Python 源/测试、0 个 C#。Cleaner Plus 主界面及两项测试仍有未迁移流程；当前没有可删的 C# 源码。第三方 toolchain/vendor 语言文件不计入产品源码。
- 复核：锁定离线 macOS `cargo build --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 成功，包含 Security/CoreFoundation 原生符号链接；新增 Rust 模块定向 `rustfmt --check`、删除类型活动源码引用检索和 `git diff --check` 通过。未运行测试、钥匙串读写/授权实机操作、GUI、Release 打包或 Windows/Linux 目标构建。原有 `.DS_Store` 与 `security_ui.rs` 用户改动未纳入。

## 2026-11-16 已迁移安全功能 Swift 源码清理

- 删除 Rust `app-unified` 已承接的 15 个旧 Swift 文件：BeagleX 安全视图、综合调度器、扫描/签名/权限/网络/启动项/进程可见性/Machunt 实现、ClamAV 与 TwinClams 管理器、Finding 模型，以及仅供旧安全视图使用的 `AppTheme.swift`。
- Rust 安全页已提供 ClamAV 文件扫描与复核后隔离、官方及 TwinClams 签名更新、单目标和 BeagleX 综合审计的每日/每周计划，以及 macOS 文件/启动项/网络进程/敏感权限/路径标记/进程可见性/Hosts/Machunt 检查。新隔离流程会在操作前重新验证指纹并用 ClamAV 复扫；不保留旧视图对未经复核的路径标记直接移入废纸篓的操作。
- Rust 现在也会回读旧 macOS `ClamAV.communityDatabaseDirectory` 偏好；仅当配置路径是旧签名库版本目录的直接子级、不是符号链接且数据库文件有效时，才将其作为旧版目录加载，保证 Swift 下载的现存 TwinClams 库继续可用。
- 全仓活动 Swift/Rust/scripts 引用检索未发现已删除类型的剩余调用。保留 `BeagleXAlertEvent.swift`，因为仍被保留的旧 Swift Automation manager 引用；Cleaner Plus Python 主程序和两个测试仍含未迁完工作流；受跟踪 C# 源码为 0。
- 清理后受跟踪产品源码为 31 个 Swift、3 个 Cleaner Plus Python、0 个 C#。`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，存在未改动 Android integration dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、安全扫描/隔离操作、Release 打包或 Windows/Linux 构建；工作区既有 `.DS_Store` 与 `security_ui.rs` 修改未纳入。

## 2026-11-16 合入远程 Rust 迁移并修复编译回归

- 将 `origin/main` 从 `273749e2` 快进到 `8d1ffc88`。远程提交移除了剩余受跟踪产品 Swift 源码；当前受跟踪产品源码统计为 Swift 0、C# 0、Python 3、PowerShell 230（171 `.ps1`、35 `.psm1`、24 `.psd1`）。Cleaner Plus 主程序和两份 Python 回归测试仍覆盖未迁移流程；本机未跟踪 `runtimes/toolchains/` 保留且未纳入提交。
- 修复 Rust 代码中的 Core Foundation 指针转换、Option 解包和下载通知语言枚举覆盖；锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。
- 下一切片：迁移 Cleaner Plus 内置规则保护、隐藏删除和重置偏好。未运行测试、GUI、Release 打包或 Windows/Linux 构建。

## 2026-11-16 Cleaner Plus 内置规则保护迁入 Rust

- Rust 规则管理页新增“保护内置规则”偏好，默认开启；关闭后可确认隐藏内置规则，并可一键恢复已隐藏项。删除只写用户偏好 tombstone，冻结规则目录和排序/启停状态格式保持独立。
- Windows 配置层将规则保护和隐藏身份保存到 `LOCALAPPDATA/AntiDefender/ccleaner-rule-manager-preferences.json`，采用 256 KiB 读取上限、普通文件与重解析点检查、版本/字段验证、临时文件和原子替换。规则管理页保留完整内置目录用于保存排序；估算、审计和执行只接收未隐藏规则。
- 受跟踪旧源码仍为 Swift 0、C# 0、Python 3、PowerShell 230。Cleaner Plus Python 主程序仍包含托盘、可移植配置目录迁移、诊断导出及其它页面/兼容流程，不删除主程序或测试。
- 复核：核心规则、Windows 规则持久化/管理/商店模块和规则管理 UI 的定向 `rustfmt --check`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。`main.rs` 与历史未全量格式化的 `language.rs` 仅做差异检查。Windows Rust target 未安装，Windows 平台 crate 不能在 macOS 主机上做有效目标检查；未运行测试、GUI、Release 打包或 Windows/Linux 构建。

## 2026-11-16 Cleaner Plus 诊断日志导出迁入 Rust

- Activity 页新增诊断日志导出，报告应用版本、系统/架构、更新通道、最近 40 项后台任务及其有界日志，以及最近 40 项 Automation 操作。保存路径由原生文件对话框选择，写入前拒绝符号链接和非普通文件。
- 报告逐项截断日志字段、移除控制字符，并将本机 `HOME`、`USERPROFILE`、`LOCALAPPDATA`、`APPDATA` 路径替换为 `~`；界面提示分享前检查内容。该导出使用统一 Activity 数据，尚未复刻 Python 各旧页面独立文本框的日志内容。
- 受跟踪 Swift/C# 仍为 0；3 个 Cleaner Plus Python 文件仍不能删除，主程序还承担其它页面和托盘/配置兼容流程，且两份回归测试未迁移。
- 复核：Activity UI 定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI/保存对话框、Release 打包或 Windows/Linux 构建。

## 2026-11-16 Cleaner Plus 系统托盘迁入 Rust

- 统一 Rust UI 增加持久化的托盘开关和“启动后隐藏”设置，支持简中、繁中、英语。成功安装托盘后，最小化或关闭主窗口会隐藏窗口；托盘菜单与左键单击可恢复窗口，菜单可退出应用；首次隐藏显示一次系统通知。托盘未能创建时自动关闭该偏好并保留可见窗口。
- Windows、macOS 使用现有 `tray-icon` 0.25.1（MIT OR Apache-2.0）；Linux 启用 KSNI 后端，依赖 `ksni` 0.3.7（Unlicense），版本与许可证已记录在 `LICENSES/ThirdPartyNotices.md`。统一事件分发按菜单项 ID 路由，避免同时启用 macOS 菜单栏监控时丢失其打开/退出事件。
- 旧 Python 托盘标志迁移尚未覆盖 `cdisk_cleaner_bootstrap.json` 指向的自定义配置目录读取；Cleaner Plus 的其它页面、旧设置迁移与测试仍未全部对等。因此保留 3 个受跟踪 Python 文件，本次没有删除源文件。Swift/C# 产品源码当前均为 0。
- 复核：定向 Rust 格式化、`git diff --check` 及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。当前 Rust sysroot 仅含 `x86_64-apple-darwin`；未做 Windows/Linux target 编译或 GUI、托盘、通知实机验证，也未运行测试。

## 2026-11-18 Cleaner Plus 旧配置定位与偏好导入

- Windows `app-platform-windows` 的共享 resolver 检查当前可执行文件旁的 `cdisk_cleaner_bootstrap.json`，支持安装器 `%ENV_VAR%` 展开，并回退检查 `<app>/configs`、`%LOCALAPPDATA%/C Cleaner Plus/configs` 和 `%LOCALAPPDATA%`。全局设置、规则状态和自定义规则分别有 64 KiB/64 KiB/4 MiB 上限；拒绝链接及重解析祖先。
- Rust 偏好只填补旧全局设置中对应的缺失主题、语言、更新渠道、托盘启用和启动后隐藏值。Rust 规则存储缺失时，读取旧规则排序/启停状态、导入旧自定义规则，并映射内置保护/删除 tombstone。Rust 已有存储优先，旧 JSON 只读且不删除；旧规则状态对自定义项跨类型排序仍未迁完。
- Python 主程序和两个回归测试仍需保留；手动更换配置目录的设置 UI、旧合并顺序中的自定义项排序、其它 Python 页面/日志及部分全局设置尚未迁完。定向格式检查、`git diff --check`、离线隔离 Cargo 模块检查和 app-unified macOS `cargo check` 通过。Windows target 不在本机 sysroot；Windows 平台 crate 无法用 macOS host 直接检查，未做 Windows runtime 验证，也未运行测试。
- 旧配置迁移窗口现在可展开查看删除失败的文件名和原因，最多显示 8 条、每条限制 1,024 字符；汇总 Activity 仍只记录数量，不加入配置路径或逐文件错误。
- 定向 Rust UI/语言格式检查、差异空白检查和锁定离线 macOS app-unified Cargo 检查通过。平台 crate 的格式检查仅报告既有导入排序与旧 Windows 代码差异；host 编译不覆盖 Windows provider/UI。本机没有 Windows target，未运行测试、GUI 或真实配置迁移。

## 2026-11-17 Cleaner Plus 自定义规则状态导入

- 旧规则状态文件同时记录内置和自定义规则的逐项启用状态与顺序。此前 Rust 只把它应用于内置规则；现在当 Rust 自定义规则文件不存在、首次从旧自定义规则文件导入时，也将同一状态应用于自定义规则，从而保留自定义项之间的旧顺序和勾选状态。
- 既有 Rust 自定义规则文件仍优先，不会被旧状态覆盖；旧配置只读且不删除。旧版内置/自定义规则交错顺序、手动配置目录选择与迁移、其它页面及页面日志仍未完成，Python 主程序和两份 Python 回归测试继续保留。产品 Swift/C# 源码当前均为 0。
- 复核：确认只在 Rust 自定义规则存储缺失且成功发现旧自定义规则文件时读取旧规则状态；Rust 自定义规则文件已存在时不会再应用旧状态，旧 JSON 也不会写入或删除。`rustfmt --check`、`git diff --check`、隔离 Cargo 模块 `cargo check --locked --offline --jobs 6` 与 app-unified macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。隔离检查在 macOS host 编译共享代码，但不覆盖 Windows API/cfg；本机无 Windows target。未运行测试、GUI 或 Windows runtime。

## 2026-11-17 已迁移旧语言源码清理复核与规则混排

- 重新检查 Git 跟踪源码扩展名：产品 Swift 0、C# 0、Python 3。当前没有可删除的 Swift/C# 产品文件；3 个 Python 文件仍是 Cleaner Plus 主程序和上游回归源码。Rust 已迁移配置定位、偏好和规则数据的一部分，但旧版配置目录选择、其它 Cleaner Plus 页面/日志仍未迁入，因此保留 Python 文件及其测试。
- Cleaner Plus 规则偏好新增内置/自定义类别交错序列。旧合并规则状态在 Rust 规则存储缺失时导入；本地 JSON 和规则商店的有状态导入也将该顺序传到规则管理页，并写回统一规则存储。规则表移动、导出状态、估算与执行均使用这一顺序。
- 远程 `origin/main` 与本地 `main` 在开始时同为 `f8e2c52c`，无待合入提交。`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；macOS host 不会编译 Windows 专属调用点，Windows/Linux sysroot 未安装，未运行测试、GUI 或实机验证。
- 格式复核中 `rustfmt 1.10.0` 与仓库既有格式产生了大量无关重排，且在默认 2015 edition 下无法解析本工程 2021 语法；未应用全文件重排。仅保留本切片涉及的格式调整，并用 `git diff --check` 做空白检查。

## 2026-11-17 Cleaner Plus 配置迁移后的源码清理复核

- 当前受跟踪产品源码为 Swift 0、C# 0、Cleaner Plus Python 3。已完成 Rust 替代的 Swift/C# 源及许可证收集 Python 构建脚本已不在跟踪清单中；未发现新的可整文件删除项。
- Cleaner Plus Python 主程序和两份回归测试仍保留：主程序的其它设置、页面日志与工作流尚未全部迁入 Rust，旧测试仍覆盖这部分实现。Cargo 工具链与 vendored 目录中的 Python/Swift 示例不属于产品代码，不清理。
- 本次完成配置目录选择器并统一 Rust Cleaner Plus 存储路径，但不把单一配置目录切片误报为整个 Python 文件已迁完。macOS host 检查通过；Windows target 标准库未安装，Windows 专属分支未编译或运行。

## 2026-11-18 Cleaner Plus 计划任务枚举回退迁入 Rust

- 保留 Windows Task Scheduler COM 作为主枚举路径；COM 失败时改由 Rust 调用系统 `schtasks.exe /Query /FO CSV /V` 只读回退，复用 CSV 字段解析器，关联计划任务预设，并只显示根目录下 Cleaner Plus 前缀任务。回退成功会写入一条不含路径的限频 Activity 会话告警。
- 回退命令有 20 秒运行上限、32 MiB 标准输出和 256 KiB 错误输出上限；命令错误上下文每路最多显示 2 KiB。超限或不完整结果会失败返回，错误信息包含 COM 与回退两端上下文。任务“运行”仍经过既有精确 Rust CLI 命令校验，回退不执行任何任务变更。
- 独立复核覆盖回退路径过滤、原命令保留、CSV 字段边界、进程超时/输出限制、preset 关联和 Activity 告警流程。`git diff --check` 通过；rustfmt 仍报告该文件原有的导入顺序、旧测试表达式和其它 Windows 代码格式差异，本次未应用全文件重排。
- 锁定离线 macOS unified-app Cargo 检查通过，但不包含 Windows provider 分支。macOS 上直接 `cargo check -p app-platform-windows` 不能作为 Windows 编译验证：该 crate 的其它 Windows 专属源码未按 host cfg 隔离，并暴露既有跨模块编译错误；输出也发现并已修复本次新增的 preset 参数类型不匹配。环境缺少 `rustup`/Windows target，无法验证该 Windows 分支。未运行测试、GUI 或 Windows runtime。

## 2026-11-18 Cleaner Plus 软链接历史与断点持久化诊断

- Rust 软链接迁移/撤销现在会将历史保存、断点解析和原子写入失败写入限频 Activity 会话诊断；迁移成功后附带的历史保存/断点清理告警也会记录。正常取消和断点数量安全上限不会误记为持久化故障。
- 会话诊断沿用已有消息长度限制和导出路径脱敏；页面操作结果与 provider 记录不变。Python 中计划任务和其它 Toolbox 后台错误仍有缺口，保留上游 Python 主程序及两份回归测试。
- 锁定离线 macOS unified-app Cargo 检查不覆盖 Windows 条件编译面板和 provider；本机没有 Windows target。未运行测试、GUI 或 Windows/Linux 构建。

## 2026-11-18 Kudu 首次运行向导迁移后的源码清理复核

- 将四步首次运行向导迁入统一 Rust Material UI，保留简中/繁中/英语选择、登录启动、托盘和 Windows 每周清理扫描选项；Windows 计划仅扫描，`autoApply=false`。首次完成标记和语言/托盘状态写入 Rust 偏好，并与旧 Kudu 配置互通。
- 登录启动接入 Windows OSXUtility 计划任务、macOS 用户 LaunchAgent 和 Linux XDG 自动启动文件；新建的三平台登录项带 `--startup` 以启动后进托盘，Windows 已有匹配任务保持其原始参数，macOS 会更新缺少该参数或路径过期的自有登录 plist 并重新加载。macOS 迁移会注销旧 `SMAppService.mainApp` 项，LaunchAgent 设置失败时尝试恢复；Monitoring 中旧控件仍可单独重新注册。Windows 任务只在目标为当前可执行文件时复用，Linux 更新/删除前验证应用写入的所有权标记。未能确认归属的文件保持原样。
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、Windows/Linux target 或真实登录启动操作。Cleaner Plus Python 主程序/测试、Kudu Electron 其余运行时代码与 PowerShell 功能仍有未迁项；本次没有删除非 Rust 源码。

## 2026-11-18 Kudu 登录启动偏好兼容复核

- 首次运行迁移复核发现：旧 Kudu 配置即使标记 `onboardingComplete=true`，Rust 也只导入完成标记、语言和托盘设置，遗漏了 `settings.runAtStartup`。现增加一次性导入状态；当旧向导已完成且值为布尔值时，Rust 后台配置当前平台登录项。成功后持久化清除待办，操作失败保留待办并在下一次启动重试；未完成向导或缺少值时不覆盖 Rust 用户选择。既有 Rust 偏好文件也会检查一次旧配置，覆盖此前已运行 Rust 版但尚未执行该兼容导入的用户。
- 当前主机可做 macOS 条件编译与静态审查；本项实际操作仅在 Windows 条件路径，未运行 Windows target 编译、Task Scheduler 操作、测试或 GUI。清理非 Rust 源码仍须等待全部功能审计完成。

## 2026-11-18 Cleaner Plus 规则估算异常诊断

- 规则估算 provider 返回错误、worker 异常断开，以及未取消/未达预算上限的部分结果现写入共享 Activity，会话级最多采样 3 条。诊断只写通用状态，不含规则路径；原页面继续显示详细错误。用户取消和有界预算结束不会被记为异常。
- 本次改动位于 Windows 专属估算面板；macOS 主机编译排除了该模块，未运行 Windows target 编译、估算、测试或 GUI。Cleaner Plus Python 源码继续保留，整体运行时及其它诊断/页面仍待审计。

## 2026-11-18 Cleaner Plus 诊断导出失败记录迁入 Rust

- 旧版导出失败会写入 Cleaner Plus 会话日志；Rust Activity 现在将实际保存失败记为限频、路径无关的会话错误，详细错误继续显示在页面。取消文件选择仍不记录为失败。
- 定向格式检查、diff 检查与锁定离线 macOS unified-app Cargo 检查通过；没有运行测试、GUI 或实际导出。
- Python 主界面及其余工作流尚未完成整体功能审计，不能据此清理 Python 文件。

## 2026-11-18 HTCondor entrypoint cleanup

- Deleted `scripts/compute/InstallHTCondor.ps1` after confirming its Windows role, MSI plan, checksum verification, administrator gate, operation log, and accepted installer outcomes are implemented by `app-htcondor-installer` plus `WindowsComputeSharing`.
- Deleted `scripts/install-htcondor.sh`, a parameter-only Cargo launcher; callers can use `cargo run --locked --release -p app-htcondor-installer -- [options]` or the built Rust executable directly.
- Repository search found no remaining product, release, or build caller for either entrypoint. Removed the PowerShell file's stale digest from `Sha256Sums.txt`. Other non-Rust components remain subject to separate feature and packaging audits.

## 2026-11-18 Defender engine-check PowerShell cleanup

- Removed the active `scripts/CheckMpCmdRun.ps1` compatibility launcher and its archived PowerShell implementation after confirming both only exposed `antidefender-cli defender engine-check` behavior.
- The Rust CLI retains candidate lookup order, file-version reporting, the no-download explanation, and exit status behavior. Repository search found no remaining code caller; removed the active launcher's stale digest from `Sha256Sums.txt`.
- Updated the source README to document the direct Rust command. Other Defender PowerShell compatibility entrypoints and retained reference modules remain separate audit items.
- `git diff --check` and source/reference/hash audits passed. The Windows-only CLI could not be built on this host: a macOS-target check failed inside `app-platform-windows`, and the Windows GNU Rust target is not installed. No tests or Defender command ran.

## 2026-11-18 software-update PowerShell cleanup

- Removed `scripts/UpdateChocolateyPackages.ps1`, `scripts/UpdateInstalledSoftware.ps1`, and both archived PowerShell implementations. They were compatibility adapters around Rust `UpdateSoftware`, with no product/build/release callsites; the only mutual call existed inside the archived implementations.
- Updated the Windows feature map with direct Rust CLI modes and confirmation requirements, removed stale checksum entries, and removed the source filename from Rust's exit-code comment.
- Rust `UpdateSoftware` retains WinGet, Chocolatey, and StoreOnly modes, optional log/Chocolatey paths, the `UPDATE-SOFTWARE` confirmation gate, and exit codes 0/2/1. No updater was run and no tests were run.
- Static call-site, manifest, documentation, and `git diff --check` review passed. The Windows CLI was not built here because the Windows GNU target is unavailable; no runtime update operation was started.

## 2026-11-18 pi-rust 工作区信任错误诊断

- 工作区信任配置读取失败会生成无路径的 Activity 诊断并保持 fail-closed；聊天启动复用 UI 刚读取的判定，避免再次读取导致 UI 与会话策略不一致。显式信任写入失败会生成通用 Activity 错误且不修改当前会话状态。
- 定向格式检查、diff 检查及锁定离线 macOS `app-agent`/`app-unified` Cargo 检查通过；未运行测试、GUI 或 Windows/Linux 构建。

## 2026-11-19 Rust parity 与旧源码保留复核

本轮启动四个独立迁移审查：

- Store 注册预检补齐当前用户查询失败后的设备级包检查。`SoftwareUpdateStore.psm1` 仍有策略行为差异且有 `Sha256Sums.txt` 记录，因此保留。
- Hosts 更新核心行为已有 Rust 实现；`HostsUpdate.psm1` 无产品调用且发布包不带 scripts，但自定义来源功能的历史用户范围无法确认，未删除。
- POSIX YARA-X rules 更新现在复用经 ActiveVersion manifest 与实际 SHA-256 证明的稳定 ReversingLabs ZIP 缓存；损坏普通文件会重取，链接/非普通路径失败关闭。ZIP 解压使用同一安全文件句柄再校验；缓存持久化失败记录诊断但不阻止更新激活。
- `PowerShellRuntime.psm1` 无活动调用点，相关旧脚本位于归档目录，Release 排除脚本和 `runtimes/powershell`，因此未新增 Rust 下载器，也未做删除。
- Rootkit 五项检查均有 Rust 对应；兼容入口将模式转发给 Rust CLI，旧模块仍由维护测试导入，保留。

`cargo check` 首轮发现 YARA maintenance result 参数数量不匹配，修正后重新检查通过。最终定向 rustfmt、`git diff --check` 和锁定离线 macOS app-unified check 通过。没有 Windows target 标准库，本轮 AppX Rust 改动未做 Windows 类型检查；未运行测试、实际 Store 操作、YARA 更新或 UI。旧语言清理仍须等待完整 parity 与引用审查。


### 2026-11-19 四项迁移续审

- Linux YARA-X packager 的 active bundle 校验和资源复制已经存在；本轮静态确认版本、manifest、MIT license、YARA-X engine、compiled rules SHA-256、反序列化和规则数均有检查。未做 Linux target/package 运行。
- POSIX Kudu 新增 macOS LaunchAgent/LaunchDaemon plist 检查，使用 no-follow 文件读取、摘要绑定和有界 plutil stdin 解析；扫描上限与不可解析文件会报告 partial，Material 安全页有三语检测名/详情/警告。未运行实际扫描。Kudu 其它上游阶段仍有差异，旧 JS/TS 保留。
- Cleaner Plus Rust 规则商店补上双击导入。Python 主程序及测试仍保留，尚有其它 workflow 未迁移。
- `ReportWriter.psm1` 无活跃调用/发行路径；Rust 活跃报告实现现递归处理 JSON 字符串并让 Markdown Data 与 Summary 使用脱敏值。没有删除 PowerShell 源，因为其它模块/包装路径仍在总 parity 清理门内。
- 本批 source count：Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS 552、Rust 716、shell 6、cmd/batch 1。rustfmt、diff check 与 locked/offline macOS `app-unified` check 通过；无测试、Windows target、Linux build/package、GUI 或运行时扫描。

## 2026-11-19 第十三批 Rust 迁移

- 当前工作树源码文件数：Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1。此数为文件数量，不是功能迁移率。
- POSIX 自定义 `HISTFILE`、Cleaner Plus 跨根重复文件组和 Pi Agent `@file` 补全已增加或接入 Rust；Windows Recent/Office Recent 直接快捷方式清理的既有 Rust 入口经本批复核可达。Windows 注册表 MRU/Jump Lists、macOS quarantine 数据库及其它 Cleaner/Pi 功能缺口仍需后续迁移和逐项审计。
- Python、PowerShell、JS/TS 源码仍含上游实现、兼容入口及未迁功能，本批没有删除非 Rust 源码。完整可达性和行为等价门未关闭。
- 本批最终验证以定向格式检查、差异检查和锁定离线 macOS `app-unified` cargo check 为准；未运行测试、Windows/Linux target 构建、GUI 或实际文件清理操作。

## 2026-11-19 第十四批 Rust 迁移

- 源文件数仍为 Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1。没有删除旧语言源码。
- Cleaner Plus 重复文件扫描现拒绝 C: 与运行时 Windows 系统盘作为扫描根，并在 Windows 默认不选择用户目录；Linux 软件包目录增加 Zypper 只读搜索结果。
- POSIX macOS quarantine SQLite 与 Pi Markdown 点击链接均完成安全/API 缺口审查但未产生代码改动：前者需身份锚定、可取消的 SQLite/WAL 操作契约；后者需上游提供链接目标及文本 span。它们仍是公开待迁功能，不能标记为已迁移。
- Python、PowerShell、JS/TS 仍包含未迁功能、上游源或兼容责任。完整 Rust 对等与引用审计未完成，本批没有清理这些源码。
- 本批不运行测试。`linux_search.rs` 定向 `rustfmt --check` 与 `git diff --check` 通过；macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，带有既存 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。其他已修改大文件的整文件 rustfmt 检查指出未改区域格式差异；本批代码 hunk 已核对且未重排无关代码。Windows/Linux target、GUI、Zypper 实机搜索与文件清理行为未验证。

## 2026-11-19 第十五批 Rust 迁移

- 对照 Cleaner Plus Python `ToolboxPage` 与 Rust Material 软链接、缓存预设、下载整理、空间占用四页。软链接和空间占用未发现功能缺口；缓存预设补入首次进入自动只读扫描；下载整理补入空目录框时手动扫描所有现存默认下载根。
- 下载目录空根提示改用现有三语语言键。自动进入扫描保留单个本机目录限制；非空手动根继续限定范围。未删除 Python/upstream 源码；整页 `main.py` 与其他 Cleaner Plus 页面尚未完成 parity/引用审查。
- 当前 tracked 源码计数为 Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1。计数不代表功能完成度，本批没有清理旧语言源码。
- 验证：`git diff --check` 与修复后的锁定离线 macOS `app-unified` Cargo check 通过；整文件 rustfmt 仍有未改区域格式差异，触及代码 hunk 已核对。未运行测试、Windows/Linux target、GUI 或实际扫描/迁移操作。

## 2026-11-19 Batch 17 旧源码清理门复核

- 本批仅补齐局部 Rust parity：Cleaner Plus 规则路径菜单、POSIX Kudu Full-trust YARA 过滤、Android CLI help 首参数兼容及 pi-rust `EditorChange`。`scripts/cCleanerPlus/upstream/main.py` 和两项 Python 来源测试仍有未迁工作流；Android 固定 Python 源副本及其它 JS/TS、PowerShell 源也未完成全量 reachability/parity 审查，因此本批不删除旧语言或上游源码。
- 当前 Git 跟踪源文件按扩展名分组：Rust `.rs` 724、JS/TS `.js/.mjs/.cjs/.jsx/.ts/.tsx/.mts/.cts` 553、PowerShell `.ps1/.psm1/.psd1/.ps1xml/.pssc` 229、Python `.py` 3、shell `.sh/.bash` 4、cmd/batch 1、Swift 0、C# 0。此分类与旧记录可能采用的后缀集合不同；文件数不是功能完成率。
- 验证覆盖定向 rustfmt、`git diff --check` 和 macOS host locked/offline app-unified Cargo check；未运行测试、GUI 或 Windows/Linux 构建与运行。Swift/C# 已无受跟踪源文件可删；Python/PowerShell/JS/TS 清理仍等整体功能对等和引用审查。

## 2026-11-19 Batch 18 旧源码清理复核

- 本批新增的 Android CLI 帮助、Overview 初次加载提示和 Cleaner Plus 大文件跳过说明均为 Rust 实现；其余高风险审计未形成可替代功能。Python/PowerShell/JS/TS 上游和兼容源码仍有未迁移页面或调用职责，因此没有删除旧源码。
- 当前 tracked source counts：Rust 724、JS/TS-family 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。按扩展名计数只用于范围盘点，不能证明功能迁移完成。

## 2026-11-19 Batch 19 旧源码清理复核

- Windows 快捷方式断链分类、Machunt SSH-key 有效用户权限检查和 Android CLI 输入权限诊断均为 Rust 改动；本批没有删除 legacy/upstream 源码。Python/PowerShell/JS/TS 仍包含上游、兼容入口或未迁功能，不满足全量 parity 与 reachability 清理门。
- 当前 tracked source counts 仍为 Rust 724、JS/TS-family 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。按显式扩展名组统计，不能解释成功迁移功能百分比。

## 2026-11-19 Batch 20 旧源码清理复核

- 本批新增 Machunt quarantine xattr 只读扫描、Pi 直接扩展命令运行记录和 Android status JSON 输入权限状态均由 Rust 实现；未删除 legacy/upstream 源码。
- Kudu registry MRU 仍缺少安全分组复核/备份契约；Pi loader diagnostics 仍缺少兼容 extension lease/lifecycle 的上游接缝；macOS quarantine SQLite、Pi canonical durable history 和 Python/JS/TS/PowerShell reachability 复核未完成。
- 当前 tracked source counts：Rust 725、JS/TS-family 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件计数不是 parity 证据，不足以授权删除。

## 2026-11-19 Batch 24 旧源码清理门复核

- Pi `/usage` 与 Cleaner Plus 规则大小排序已接入现有 Rust Material/估算路径；Android CLI 下一项差异会默认读取用量并暴露 handler 标识，Rust 有意维持显式用量查询和设备 ID 脱敏。本批无可整文件安全删除项，未删除 legacy/upstream 源码。
- Windows registry MRU、macOS quarantine SQLite、pi-rust 剩余内建命令/完整帮助、Cleaner Plus 其他旧工作流和全量 legacy 可达性仍未闭环；因此 Python、PowerShell、JS/TS 源码继续保留。当前 tracked source inventory：Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游/打包代码，不表示迁移率。
- 验证仅覆盖定向 Rust 格式检查、差异检查和 macOS host `app-unified` Cargo check；未验证 Windows/Linux target、UI 或运行时，也未运行测试。旧语言清理仍等待完整 parity 与引用审计。

## 2026-11-19 Batch 25 旧源码清理门复核

- Pi `/copy` 迁入 Rust Material 命令。Cleaner Plus 大文件操作已有对应的受保护 Rust 流程；旧 Python 默认永久删除和横向侧栏偏好不迁入。Windows HKCU MRU 缺少非提权备份、实时组身份复核和整组部分结果契约；macOS quarantine 缺少锚定 SQLite VFS/sidecar 与 checkpoint 部分状态。两项平台操作维持未迁状态。
- 当前 tracked source inventory：Rust 726、JS/TS-family 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。没有删除 legacy/upstream 源码；完整 parity 与可达性审计仍未闭环。
- macOS host `app-unified` Cargo check、定向 Rust 格式检查和差异检查通过。没有运行测试、目标平台构建、UI/剪贴板或平台数据操作。

## 2026-11-19 Batch 26 旧源码清理门复核

- Pi `/name` 已接入统一 Material Agent。Windows 温度筛选只对齐既有 Rust provider；该 Kudu provider 尚未接入 app-unified 监控 UI，因此不据此关闭旧监控界面迁移。Cleaner 计划页主要流程已有 Rust Material 对应；Linux 防火墙 HealthReport 仍缺共享 contract。
- Windows registry MRU、macOS quarantine SQLite、Linux firewall report、其它 Kudu/Pi/Cleaner 功能与 legacy reachability 仍开放；没有删除 JS/TS、PowerShell 或 Python 源码。tracked source counts：Rust 726、JS/TS-family 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。
- macOS host Cargo check 与定向格式/差异检查通过；Windows target 标准库不可用，未运行测试、Windows/Linux target、UI 或运行时验证。
## 2026-11-19 Batch 35 旧源码清理门复核

- Windows Kudu 的 8 组 HKCU 注册表 MRU 已有 Rust provider、共享 Material 审核入口和现有 Kudu 备份接缝；macOS quarantine SQLite、其它 Kudu/Pi/Cleaner 功能及 legacy reachability 仍未全部闭环。
- 本批没有删除 PowerShell、JS/TS、Python 或其它旧语言源码；须等待全工程 parity 与引用审查完成后再清理。
- 锁定离线 macOS `app-unified` host Cargo check、定向格式检查和 `git diff --check` 通过。Windows target 标准库缺失，未运行测试、GUI、注册表扫描或实际清理。


## 2026-11-20 全工程 Rust 迁移状态复核
- 当前 `main` 与 `origin/main` 均为 `87b5ad4b8f99c727a9a2c3938fece8503cfe7ca0`；复核开始时工作区干净。Batch 75 POSIX Kudu Storage History 已推送。
- 当前 Git 跟踪扩展名统计：Rust 766、JS/TS 553、PowerShell 脚本/模块/清单 218、`.ps1xml` 9、Python 3、shell 4、CMD/BAT 1、Swift 0、C# 0。计数含上游、第三方、打包或支持文件，且不含子模块内部文件；不能用作迁移百分比。
- 尚未闭环的范围包括 Kudu 完整扫描覆盖、pi-rust 剩余 TUI 键位与扩展接缝、Cleaner Plus Python 工作流和源码可达性复核、Android CleanAD 子仓库的配方执行迁移及设备证据，以及 Windows/Linux 目标构建和运行验证。
- Batch 75 的 macOS POSIX crate 与统一应用锁定离线 Cargo 检查通过；Linux target 因当前环境缺少标准库无法编译。未运行测试、release 打包、GUI/运行时或设备验证。


## 2026-11-20 Batch 76 Rust migration status
- Batch 76 `app.model.select` Material shortcut is committed and pushed as `ea62c80d`. Current tracked extension inventory: Rust 767, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support code and do not express migration percentage.
- The project is not fully migrated. Remaining gates include Kudu scan coverage, pi-rust TUI/extension gaps, Cleaner Plus Python feature parity, Android CleanAD recipe migration/device evidence, cross-platform Windows/Linux checks, and legacy reachability review. No legacy source was deleted in Batch 76.
- Batch 76 focused formatting, diff/planning checks, and locked offline macOS host Cargo check passed. No tests or GUI/runtime verification were performed.

## 2026-11-20 Batch 77 Rust migration status
- Batch 77 adds pi-rust `app.thinking.cycle` (Shift+Tab by default) to the egui Material chat UI, honors configured keybindings, cycles through the active model's supported levels, and exposes the effective shortcut in Simplified Chinese, Traditional Chinese, and English. The separate per-session `app.thinking.toggle` behavior remains open because current visibility preference scope differs.
- Batch 77 is committed and pushed as `c4784aef`; verified `main == origin/main == c4784aef5c288ad1798d25376ef46b6ebbcd078b` and a clean worktree. Current tracked extension inventory: Rust 767, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift 0, C# 0. Counts include upstream/support and packaging files and do not express migration percentage.
- Remaining migration gates include Kudu full scanner coverage, pi-rust TUI and extension lifecycle gaps, Cleaner Plus Python workflow parity, Android CleanAD recipe execution and device evidence, Windows/Linux target validation, and whole-project legacy reachability review. Legacy source cleanup is not complete.
- Focused formatting, diff/planning checks, independent review, and locked/offline macOS host `app-unified` Cargo check passed. No tests, GUI/runtime, or cross-platform checks were performed.

## 2026-11-20 Batch 78 Rust migration status
- Batch 78 closes the pi-rust per-session thinking visibility toggle gap in the egui Material chat. Tracked source-family counts remain Rust 767, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support/packaging sources, omit submodule contents, and do not represent migration percentage.
- Remaining gates include Kudu scanner coverage, other pi-rust TUI/extension gaps, Cleaner Plus Python workflow parity, Android CleanAD recipe migration/device evidence, Windows/Linux target validation, and whole-project legacy reachability review. No legacy source was removed.
- Locked/offline macOS host `app-unified` Cargo check, focused formatting, diff/planning checks, and independent review passed. No tests, GUI/runtime, Windows/Linux targets, or devices were checked.
- Batch 78 commit `a0f198f69638e9e1af8946595bf7ea78ab548a99` is pushed; verified `main == origin/main` and a clean worktree.

## 2026-11-20 Batch 81 Rust migration status
- Added the pinned pi-rust `app.editor.external` action to the Material composer with configurable shortcut, secure temporary Markdown editing, and protection against stale session/draft results. This is one additional feature slice; whole pi-rust, Cleaner Plus, Kudu, Android, and legacy reachability audits remain open.
- Tracked source-family inventory after this implementation: Rust 769, JS/TS 553 (including `.mjs`), PowerShell 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support/packaging files, omit submodule contents, and are not a migration percentage.
- Full migration remains open: Kudu scan coverage, pi-rust TUI/extension gaps, Cleaner Plus Python workflows, Android CleanAD recipe execution/device evidence, Windows/Linux target and runtime validation, and whole-project legacy reachability review.

## 2026-11-20 Batch 82 Rust migration status
- Fixed Kudu schedule scan-history classification on Windows and POSIX: due schedule triggers remain `scheduled=true`; the user-facing Run now action is recorded as manual. Older serialized triggers default to the previous scheduled interpretation. Code commit `ddffc2af8479e203681b2f2342fedea2327de4b4` is pushed and verified on `origin/main`.
- Tracked source-family counts remain Rust 769, JS/TS 553, PowerShell 227 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. These counts include upstream/support/packaging and are not a migration percentage.
- The project is still not fully migrated. Kudu feature coverage, pi-rust TUI/extensions, Cleaner Plus workflows, Android CleanAD recipe execution/device evidence, Windows/Linux builds/runtime evidence, and whole-project legacy reachability review remain open. No legacy source was removed.
- Focused Rust formatting, `git diff --check`, and locked/offline macOS host `app-unified` Cargo check passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI/runtime, device, or Windows/Linux target validation was performed. Detailed scope and limits are recorded under `documents/planning/2026-11-20-rust-migration-batch-82-posix-manual-kud/`.

## 2026-11-20 Batch 83 Rust migration status

- This batch adds one pi-rust keyboard action to the Rust Material UI. It does not remove or rewrite legacy components, so source-family counts and cleanup decisions are unchanged.
- The whole-project legacy reachability review remains open; no Swift/C#/Python or other non-Rust source was deleted based on this feature slice. See `documents/planning/2026-11-20-rust-migration-batch-83-pi-followup-keybinding/` for implementation and validation scope.

## 2026-11-20 Batch 84 Rust migration status

- The pi-rust dequeue behavior was added to existing Rust modules. No non-Rust source was removed or rewritten in this batch; full legacy reachability and parity review remain open.
- Count-only queue summaries and full dequeue payloads use separate event shapes, and restored images remain available in the draft even when the standard attachment cap is exceeded. See documents/planning/2026-11-20-rust-migration-batch-84-pi-dequeue/.

## 2026-11-23 非 Rust 旧模块清理

- 删除已退出当前产品路径的 `scripts/modules/PowerShellRuntime.psm1`、`ReleasePackage.psm1` 和 `ReportWriter.psm1`，并从根目录 `Sha256Sums.txt` 删除对应的三条旧文件摘要。
- `PowerShellRuntime.psm1` 只有归档脚本引用，当前 Windows Rust 发布包不带 `scripts/` 或随包 PowerShell。旧 `ReleasePackage.psm1` 已由 Rust `ReleasePackageService` 与 Rust release orchestration 取代；旧 `ReportWriter.psm1` 无活跃调用，当前 Rust 报告实现负责数据递归脱敏。
- 保留 `HostsUpdate.psm1`（旧自定义来源兼容性范围未确定）、`SoftwareUpdateStore.psm1`（Windows 策略行为仍有差异）、`YaraXScan.psm1`（目标平台扫描对等性未完整复核）、测试调用的模块、构建/兼容脚本、第三方上游源码及平台运行资源。此清理不代表全工程 Rust 迁移完成。
- 验证限定为引用与发行 allowlist 静态复核、checksum 清单结构和 diff 检查；未运行测试或 Windows/Linux 构建。
