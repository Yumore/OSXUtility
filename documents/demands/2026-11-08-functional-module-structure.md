# 2026-11-17 按功能归并工程源码

## 目标与范围

把现有 macOS SwiftUI 工程和六个 Rust crate 中分散的实现文件按业务功能归并，使同一功能的模型、服务与界面相邻，保留各平台原有入口及公开 API。本次仅迁移文件位置和相关路径，不改变业务逻辑，也不宣称跨平台功能对等。

## 目录约定

- `OSXUtility/Features/<功能>/Models|Services|Views`：macOS 功能实现。当前功能为 Applications、Archives、Automation、Cleanup、Downloads、Hosts、MacPorts、Monitoring、Screenshots、Security；跨功能 UI 与服务位于 Shared。
- `runtimes/<crate>/src/features/<功能>`：Rust 功能实现。当前主要功能为 android、applications、automation、cleanup、debloat、monitoring、network、security、storage、system、updates；入口或集成专用的 platform、release 分组按需存在。跨功能基础类型及 UI 工具位于 shared。
- 原 Swift `MacPortsUtilityApp.swift` 与 `ContentView.swift` 已随旧 Xcode target 退役。`AppIconView.swift` 只是用于 Xcode Preview 导出图标的 SwiftUI 生成器，并非程序入口或全局组合；它没有产品调用点，现已移除。Rust 主程序继续由根目录 `main.rs` 等入口组成，现有 `AppIcon.appiconset` PNG 资源保留并由 Rust 打包脚本直接使用。
- `app-core` 的对外模块名和其余 Rust crate 的模块名不变；入口文件使用 `#[path]` 指向功能目录。原有 `crate::<module>` 和 `app_core::<module>` 引用因此不需要逐处重写。
- 系统与平台边界继续由 crate 和 `cfg` 控制：Windows 实现仍位于 `app-platform-windows`；统一入口仍按编译目标选择平台依赖和运行时能力检测。功能目录只表达源码归属，不改变平台选择策略。

## 本轮迁移

- macOS：原 `Models`、`Services`、`Views` 中 129 个 Swift 文件迁入 11 个功能目录；Xcode 工程组与文件引用同步更新，保留原文件 ID 和目标成员关系。
- Rust：`app-core` 127 个、`app-platform-windows` 124 个、`app-integration` 39 个、`app-ui` 60 个、`app-cli` 31 个、`app-unified` 3 个实现文件迁入功能目录；相对 `include_str!`、`include_bytes!` 路径按原目标重算，独立测试的 `#[path]` 引用同步更新。
- 活跃的第三方声明 `ThirdPartyNotices.md` 更新了 XStats 适配文件位置。历史需求、排查与日志文档保留其当时记录的旧路径；查找当前文件应以本文件和 README 的目录约定为准。

## 2026-11-17 已迁移 Swift 界面源码清理

- Rust `app-unified` 已承接 MacPorts 的安装清单、更新、搜索、详情、安装队列和操作；据此删除旧 Swift MacPorts 的五个 Views 源和仅供搜索页使用的 `SearchState`。
- Rust Monitoring 已提供统一统计页、进程排序与安全处置、高内存进程建议；据此删除旧 `OSXStatsView`、`BeagleXMemoryInsightsView` 和仅被其使用的 `BeagleXProcessActionService`。
- 仍由多个未迁移 Swift 功能调用的 `Port` 模型、`PortsManager`、授权命令构造器及 Monitoring 快照/采样器保留。当前清理后的产品 Swift 源码为 90 个；剩余自更新设置及 Archives、Automation、Security 等功能仍在迁移审计范围内。
- 此次为静态源码和功能映射清理；没有运行编译、测试或 GUI。三平台运行验收不由 Rust 页面存在本身证明。

## 2026-11-16 已迁移 Swift 界面再次清理

- 删除 5 个没有 Swift 调用点且对应 Rust Material 界面已接入的旧视图：Applications 工作区、Archives 页面、Automation 历史、启动项管理及 OSXClam 专用页。
- 保留未完成 Rust parity 的 OSXUtility 自更新实现、Cleaner Plus Python 源/测试、菜单栏监控和仍被 Swift 跨功能调用的底层服务与模型。当前产品源码清单为 85 个 Swift、3 个 Cleaner Plus Python、0 个 C#。
- 此次只做静态引用和 Rust 功能映射复核；未运行构建、测试或 GUI，Windows/Linux 实机行为也未验证。

## 验证边界

- macOS Xcode 工程文件通过 `plutil -lint` 和 `xcodebuild -list`；`OSXUtility` 的 macOS Debug 构建通过。
- `cargo check --locked -p app-core -p app-unified -j 6` 在 macOS 通过。完整 Rust 工作区在 macOS 的 `app-platform-windows` 上失败：该 crate 使用 `std::os::windows` 和 Windows 专属定义，本轮迁移前的基线检查也发生相同类型的失败。此结果不证明 Windows 或 Linux 编译。
- `cargo test --locked -p app-core -j 6` 在 macOS 运行 450 个单元测试，其中 446 个通过、4 个 Windows 路径语义测试失败；这四个测试及其实现内容与迁移前逐字相同，不属于本轮路径改动。两个 `app-core` 独立测试目标共 15 个测试全部通过。
- 逐文件比较 129 个 Swift 和 384 个 Rust 搬迁文件：Swift 内容不变，Rust 内容除 `include_str!`、`include_bytes!` 的等价相对路径外不变；50 处 Rust 相对资源及测试源码引用均指向现存文件。实际 Windows 程序与三平台 GUI 仍需要各目标环境验证；迁移后的目录结构本身不代表功能对等。
