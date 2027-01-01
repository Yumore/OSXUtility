# OSXUtility

<p align="center">
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platform: macOS, Windows, Linux">
  <img src="https://img.shields.io/badge/Rust-egui-orange" alt="Rust and egui">
  <img src="https://img.shields.io/badge/UI-Material-green" alt="Material UI">
</p>

OSXUtility is a Rust desktop utility for macOS, Windows, and Linux. It uses one egui and Material-style interface with platform-specific pages and providers. The Windows application is named AntiDefender. The Android features run from the desktop and connect to external devices through ADB.

![OSXUtility Screenshot](screenshot.png)

## 功能

| 功能域 | 说明 |
| --- | --- |
| 应用与软件包 | 查看和筛选已安装应用、检查可用更新，并通过所属来源执行安装、升级或卸载。macOS 接入 MacPorts、Homebrew、App Store 和 Sparkle 更新信息，Windows 提供 WinGet 与应用卸载流程，Linux 按发行版读取软件包清单并提供部分管理操作。 |
| 界面与偏好 | 使用 egui 和 Material 风格组件，支持系统、浅色和深色主题，以及英语、简体中文和繁体中文。 |
| 安全 | 按平台接入 ClamAV、YARA-X、Microsoft Defender 和系统审计能力。扫描结果供用户检查，隔离或清理操作按具体引擎和平台流程确认。 |
| 清理与存储 | 检查缓存、临时文件、应用残留、大文件、重复文件和其他平台项目。Windows 还提供 Cleaner Plus、Kudu、注册表、磁盘和系统维护功能。 |
| 监控与自动化 | 查看 CPU、内存、磁盘、网络、电池、温度或进程等平台支持的数据，并管理部分启动项、计划任务、提醒和操作记录。 |
| 网络与 Hosts | 查看或更新 Hosts、检查托管区块指纹。在「Hosts → 备份管理」中创建、刷新、预览、恢复和删除单份备份。恢复会完整替换文件，需管理员授权，操作前自动备份当前内容。 |
| 归档与下载 | 浏览、检查、创建和提取支持的归档格式。下载管理通过本机单独安装的 aria2 提供。 |
| 截图 | 捕获屏幕或选区，进行标注、保存、复制、悬浮预览，并在支持的平台使用 OCR。 |
| Android 设备 | 通过 ADB 管理已连接设备，提供设备信息、清理审阅、备份与恢复、通知和部分设置诊断。此功能操作外接 Android 设备，不提供 Android 版 OSXUtility。 |
| AI agent | 配置模型 provider，管理会话与项目上下文，并按信任和审批设置调用工具。模型网络访问由用户配置的 provider 决定。 |

页面、系统权限和外部工具依平台而异。功能入口存在、源码可以编译和目标设备上的实际操作验证是不同的状态。当前迁移范围及已知差异见 [Rust 跨平台整合记录](documents/demands/2026-11-08-rust-cross-platform-integration.md)，业务模块和调用关系见[工程业务逻辑总览](documents/demands/2026-12-13-工程业务逻辑总览.md)。

### 外部能力与更新边界

- [MacPorts](https://www.macports.org/)、[mas](https://github.com/mas-cli/mas)、[ClamAV](https://github.com/Cisco-Talos/clamav)、[aria2](https://github.com/aria2/aria2) 和 [7-Zip](https://github.com/ip7z/7zip) 命令行工具按功能单独安装。OSXUtility 不将这些可执行文件作为主应用内置工具统一发布。
- 应用可使用已安装的 [Homebrew](https://brew.sh/)，也可在用户主动选择后将 Homebrew 安装到用户目录。[Mole](https://github.com/tw93/Mole) 缺失时，用户启动相应清理操作可触发独立安装。
- TwinClams 社区签名由应用在运行时从上游获取并校验，不随应用内置。签名来源与数据许可见 [Third-Party Notices](ThirdPartyNotices.md)。
- macOS 的 Sparkle 自更新需要有效的发布 feed、签名和公钥配置。构建 `.app` 本身不代表发布签名或公证已完成。Windows 与 Linux 的产品自更新通道尚未建立。

## 安装与运行

### 从源码运行

需要 Rust stable、Git，并按目标平台准备 Rust 原生构建依赖。Windows 本地 GNU 构建还需要 x64 MinGW-w64 的 GCC 和 windres。Git LFS 用于仓库中配置的 LFS 文件。

```bash
git lfs install
git clone https://github.com/Yumore/OSXUtility.git
cd OSXUtility
cargo run --locked --package app-unified
```

### 本地打包

使用平台打包脚本在对应操作系统构建。macOS 生成 `.app`，Linux 生成 `.tar.gz`。macOS 本地脚本默认允许标记为仅预览的许可缺件包；正式打包可设置 `OSXUTILITY_LOCAL_PREVIEW=0`，此时许可缺件会使构建失败。Windows 完整发行流程通过 PowerShell 调用项目构建编排和发行校验。

```bash
scripts/build-release.sh macos
scripts/build-release.sh linux
```

**Windows PowerShell 示例**

```powershell
scripts/BuildRust.ps1 -Action FinalizeRelease
```

也可指定已有 Cargo/Rustup 目录或 MinGW bin 目录。环境变量 `OSXUTILITY_CARGO_HOME`、`OSXUTILITY_RUSTUP_HOME`、`OSXUTILITY_MINGW_BIN` 可为构建脚本提供工具路径。

### GitHub Actions 打包

[Package desktop applications](.github/workflows/package-platforms.yml) 在原生 macOS、Linux 和 Windows runner 上分别打包，并将产物保存为 workflow artifact。main 分支推送、针对 main 的拉取请求和手动触发都会运行。

| 平台 | 产物 |
| --- | --- |
| macOS Intel、Apple Silicon | `.app` ZIP |
| Linux x86_64、AArch64 | `.tar.gz` |
| Windows x86_64 | 完整发行 ZIP 及 SHA-256 文件 |

每个架构使用独立 runner 和 artifact，原有 x86_64 名称保留，ARM 包名追加 `-arm64`。Windows 仅拉取发行所需的 ClamAV、WinGet 和字体 LFS 对象。工作流解包核对架构、规则库、关键资源与主程序版本，再启动包内 GUI。冒烟测试会检查总览、空目录扫描、Hosts 只读检查、ZIP 压缩及解压预览的五个渲染画面，并逐字节核对解压结果。

随后独立启动包内程序，通过原生鼠标键盘事件操作导航、文本框、选项卡和确认窗口。48 步端到端测试覆盖空目录和 100 MiB 文件清理、Hosts 冲突预览、取消和确认修改、备份列表与手动恢复、手动备份与删除、指纹校验及 ZIP 创建与解压。测试使用临时 Hosts、离线映射和隔离回收目录，通过正式版的备份管理界面操作。验证脚本独立核对两份备份、恢复结果、系统 Hosts 前后摘要、移除项、保留项和 ZIP 内容，全部通过后才上传应用包。

对应的 `-verification` artifact 保存构建日志、文件清单、SHA-256、版本、`gui-smoke.log` 和 `gui-e2e.log`。Linux 使用 Xvfb，Windows 在临时解包目录加载软件 OpenGL。详见[原生打包与冒烟验证](documents/bugfixes/2026-12-20-github-actions-platform-packaging.md)。

GitHub Actions 上传 artifact 不会创建 GitHub Release，也不执行 macOS 开发者签名或公证。

## Hosts 备份与恢复

打开「Hosts → 备份管理」查看保存目录、时间（UTC）、来源和大小。点击「预览」核对备份内容与当前文件、备份的 SHA-256，选择「恢复此备份」后再次确认。恢复前快照可用于撤销本次替换。删除只影响所选备份，确认后永久删除。旧版备份缺少历史摘要，请先核实来源。摘要用于发现内容变化，不能证明文件来源。

- macOS 使用 `~/Library/Application Support/OSXUtility/backups/hosts`，通过系统管理员授权写入。
- Linux 使用 `$XDG_DATA_HOME/osxutility/backups/hosts`，默认根目录为 `~/.local/share`。系统写入需要 pkexec 和桌面授权代理。
- Windows 使用工具目录下的 `runtimes/backups/hosts`，恢复系统文件需以管理员身份运行。请勿将包含本机映射的备份提交到仓库或加入发行包。

## 工程结构

- `runtimes/app-unified` 是当前桌面 UI 和组合入口。
- `runtimes/app-core` 定义共享业务类型、校验策略和接口。
- `runtimes/app-integration` 提供跨平台集成服务。
- `runtimes/app-platform-posix` 与 `runtimes/app-platform-windows` 提供目标系统实现。
- `runtimes/app-agent` 集成 AI agent 能力，`runtimes/app-material` 提供共享 UI 样式和控件。
- `runtimes/app-cli` 提供配套 CLI、Windows 发行工具及维护入口。

## 三方项目与仓库引用

这里区分直接集成、运行时调用或下载，以及仅作功能或设计参考。完整版权、许可证、采用版本、提交和本地修改记录以对应声明文件为准。

### 直接集成或随发行资源提供

- [pi-rust](https://github.com/bigfish1913/pi-rust) 为 AI agent 模块提供 Rust crate，是对 [Pi SDK](https://github.com/earendil-works/pi) 的 Rust port。Cargo 锁定提交 `77d6bc3a551bcc14506c7904e4f447ca357d797f`。MIT 声明和上游归属见 [pi-rust NOTICE](LICENSES/third-party/pi-rust-NOTICE.txt) 及[许可证文本](LICENSES/third-party/pi-rust-MIT.txt)。
- [Sparkle](https://github.com/sparkle-project/Sparkle) 用于 macOS 软件更新能力；采用版本和许可记录见 [Third-Party Notices](ThirdPartyNotices.md)。发布更新仍需配置签名密钥和 feed。
- Rust crates 如 `zip`、`sysinfo`、`tray-icon` 及各平台绑定由 [Cargo.toml](Cargo.toml) 声明并由 [Cargo.lock](Cargo.lock) 锁定。发行包中的 crate 许可证由 Cargo 许可采集流程收集。
- Windows 维护功能采用的 [Kudu](https://github.com/AdventDevInc/kudu)、[WindowsClear](https://github.com/tanaer/WindowsClear)、[C Cleaner Plus](https://github.com/Kiowx/c_cleaner_plus) 和 [Win11Debloat](https://github.com/Raphire/Win11Debloat) 代码、配置或数据，来源 revision、许可证和选取范围见[随包第三方声明](LICENSES/ThirdPartyNotices.md)及相关目录中的 `ThirdPartyNotices.txt`、`SourceBuildManifest.json`。

### 运行时工具和数据

部分功能会调用以上单独安装的工具。[TwinClams](https://github.com/splunk/twinclams) 规则由用户发起的运行时流程获取。Mole 的版本固定和安装行为另见 [Mole 声明](ThirdPartyNotices.md#mole-cleanup-cli)。这些工具或规则数据与主应用源码依赖不是同一种集成方式。

### 参考项目

- [Applite](https://github.com/milanvarady/applite) 的 Homebrew 交互经验及 Git 版本 shim 来源已在 [Third-Party Notices](ThirdPartyNotices.md) 记录。
- [Uninstally](https://github.com/gostonx/uninstally) 用作卸载流程和本地化参考，具体 revision 与 MIT 声明见 [Third-Party Notices](ThirdPartyNotices.md)。
- [MotrixMac](https://github.com/ShawnRn/MotrixMac)、[WhiteSur](https://github.com/vinceliuice/WhiteSur-gtk-theme)、[拾新](https://github.com/1m01m0/shixin) 和 [AppList](https://github.com/ura14h/AppList) 提供过界面、搜索、更新发现或应用残留处理的参考。OSXUtility 不因此包含这些项目的完整应用或运行时。
- [XStats](https://github.com/ysicing/XStats) 和 [Machunt](https://github.com/mobinert/machunt) 的历史来源及许可证见 [Third-Party Notices](ThirdPartyNotices.md)。旧 Swift/Shell 源码已不属于当前 Rust 桌面入口，列出历史归属不表示当前功能调用这些项目。

请在再分发应用或构建产物时保留适用的版权和许可声明，并遵守相应许可证的附带声明、源码提供和修改披露要求。

## 许可证

本项目以 MIT License 许可。第三方组件保留各自许可证，详情见根目录 `ThirdPartyNotices.md` 和 `LICENSES/`。

## 免责声明

OSXUtility 是独立第三方项目，与 MacPorts Project 或表中所列上游项目无隶属或背书关系。涉及系统修改、软件安装和文件清理的操作应由用户检查目标和确认范围后执行。
