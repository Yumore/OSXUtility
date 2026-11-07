# 2026-11-08 Rust 跨平台整合 OSXUtility 与 AntiDefender

## 目标

在同一 Rust 界面中提供 macOS、Windows、Linux 共用的导航与功能契约；编译时只链接目标系统的适配器，运行时检查可选工具和服务。迁移完成前保留原有 macOS SwiftUI 程序和 Windows AntiDefender 程序的可用入口。

## 来源与目录

- AntiDefender 来源：本机 `~/workspace/Library/AntiDefender`，其 Git 配置指向 `https://github.com/Yumore/AntiDefender.git`。本机 `refs/heads/main` 文本为 `40576fd95d87743feaa6370464a3ad1f7fb3680d`；源目录缺少 Git object 数据库，故不能以此证明工作树与该提交完全一致。以本次导入的文件快照为准。
- `runtimes/app-core`、`app-integration`、`app-platform-windows`、`app-ui`、`app-cli` 保留 AntiDefender Rust 源码及既有 Windows 入口；`scripts` 和 `documents` 一并迁入；`configs`、`assets`、`licenses` 和 Win11Debloat 配置及注册表资源提供编译/运行所需数据。
- 原工程的本机运行时、ClamAV/YARA 数据库、下载文件、输出报告、发行包及已编译 `.exe` 已迁入根目录。它们是本地运行/发行材料，不能当作 Rust 统一入口的跨平台资源。第三方来源、版本及许可证记录见 `LICENSES/ThirdPartyNotices.md`。原工程说明归档于 `documents/demands/2026-11-08-antidefender-source-readme.md`。

## 当前可运行切片

`runtimes/app-unified` 是跨平台 egui 入口。系统概览按编译目标识别 macOS/Windows/Linux，再通过运行环境探测 MacPorts、Homebrew、WinGet、PowerShell、APT、DNF、Pacman 和 ClamAV；除 ClamAV 外，检测结果目前仅展示工具存在，未接入执行。应用列表在 macOS 枚举 `/Applications` 与用户应用目录，在 Linux 读取桌面入口，在 Windows 使用 AntiDefender 的注册表应用清单 provider。应用扫描在后台线程进行，界面显示加载状态；筛选和刷新共用同一 UI。安全页可对用户指定的单个文件调用已安装的 `clamscan`，以参数而非 shell 字符串传入路径，并展示原始退出码与输出。

在 macOS 构建当前入口：

```sh
cargo check --manifest-path Cargo.toml -p app-unified
cargo build --manifest-path Cargo.toml -p app-unified
```

Windows 原程序源码继续以 `-p app-ui` 编译；它依赖 Windows API、MinGW `windres` 和独立运行资源。当前 Rust 统一入口尚未承接其各功能页。

## 迁移边界与后续工作

当前统一入口只承接了应用清单和能力检测，尚未达到两个原程序的功能对等。下一阶段需要把安全扫描、清理、软件更新、下载、Hosts、压缩、系统监控及 Android 管理等功能抽成共同契约，并逐项接入 macOS、Windows 和 Linux adapter；没有对应能力的页面应明确显示不可用原因。窗口、安装包及依赖清单须针对每个目标系统分别打包；运行时还需检查系统版本、可执行工具与权限。macOS SwiftUI 程序和原 Windows 程序在功能对等前仍是各自完整功能入口。

## 本机验证

2026-11-08：macOS `cargo check -p app-unified --locked` 和 `cargo build -p app-unified --locked` 通过，同时编译了导入的 `app-core`；此结果不证明 Windows/Linux 编译、安装包、ClamAV 调用或实际 GUI 行为。尚未运行任何会修改系统状态的功能。完整功能迁移及三平台验收仍待进行。
