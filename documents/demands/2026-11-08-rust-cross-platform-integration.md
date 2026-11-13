# 2026-11-13 Rust 跨平台整合 OSXUtility 与 AntiDefender

## 目标

在同一 Rust 界面中提供 macOS、Windows、Linux 共用的导航与功能契约；编译时只链接目标系统的适配器，运行时检查可选工具和服务。迁移完成前保留原有 macOS SwiftUI 程序和 Windows AntiDefender 程序的可用入口。

## 来源与目录

- AntiDefender 来源：本机 `~/workspace/Library/AntiDefender`，其 Git 配置指向 `https://github.com/Yumore/AntiDefender.git`。本机 `refs/heads/main` 文本为 `40576fd95d87743feaa6370464a3ad1f7fb3680d`；源目录缺少 Git object 数据库，故不能以此证明工作树与该提交完全一致。以本次导入的文件快照为准。
- `runtimes/app-core`、`app-integration`、`app-platform-windows`、`app-ui`、`app-cli` 保留 AntiDefender Rust 源码及既有 Windows 入口；`scripts` 和 `documents` 一并迁入；`configs`、`assets`、`licenses` 和 Win11Debloat 配置及注册表资源提供编译/运行所需数据。
- 原工程的本机运行时、ClamAV/YARA 数据库、下载文件、输出报告、发行包及已编译 `.exe` 已迁入根目录。它们是本地运行/发行材料，不能当作 Rust 统一入口的跨平台资源。第三方来源、版本及许可证记录见 `LICENSES/ThirdPartyNotices.md`。原工程说明归档于 `documents/demands/2026-11-08-antidefender-source-readme.md`。

## 当前可运行切片

`runtimes/app-unified` 是跨平台 egui 入口。系统概览按编译目标识别 macOS/Windows/Linux，再通过运行环境探测 MacPorts、Homebrew、WinGet、PowerShell、APT、DNF、Pacman 和 ClamAV。应用列表在 macOS 枚举 `/Applications` 与用户应用目录，在 Linux 读取桌面入口，在 Windows 使用 AntiDefender 的注册表应用清单 provider。应用扫描在后台线程进行，界面显示加载状态；筛选和刷新共用同一 UI。安全页可对用户指定的文件或目录调用已安装的 `clamscan`，以参数而非 shell 字符串传入路径；目录递归扫描不跟随符号链接，单次扫描最多十分钟，输出每条流最多保留 2 MiB。界面使用已导入的 `app-core::clamav_scan` 解析扫描摘要与命中项，并显示超时、截断及签名库过期状态。macOS 优先使用原 Swift 程序在 `~/Library/ClamAV` 中维护的签名库，Linux 可探测 `/var/lib/clamav`。

Hosts 页沿用原 macOS 程序的固定 [fetch-github-hosts 来源](https://github.com/Licoy/fetch-github-hosts) `https://hosts.gitcdn.top/hosts.txt`，使用已导入的 Rust `app-core::hosts_update` 解析、冲突检测及托管区块规划。macOS/Linux 下载经 HTTPS、大小/超时和区块标记校验；确认后校验预览与当前文件哈希，保存私有备份，使用管理员授权原子替换文件。macOS 使用系统授权对话框并刷新 DNS；Linux 检测 `pkexec`，使用其授权并尝试 `resolvectl` 或 `systemd-resolve` 刷新 DNS，未安装授权工具时禁用写入。Windows 复用已导入的 `WindowsHostsUpdater`，写入仍要求以管理员身份运行。调用 `curl` 是 macOS/Linux 运行时工具依赖，概览和 Hosts 页会检测它是否可用。

macOS Applications 页从 appcast 的 HTTPS 源检查 Sparkle 更新，显示当前/最新版本与 HTTPS 发布链接。检查最多并行 6 个源，总时限 60 秒、最多处理 100 个应用、单源最多 15 秒和 5 MB；XML 最多 10,000 条 item，单字段最多 4 KiB。用户确认后可下载 Sparkle 签名 ZIP/DMG，校验 EdDSA 签名，再核对应用 Bundle ID、版本、代码签名和 Team ID；安装使用同卷暂存、原子替换、失败回滚及启动恢复备份。归档下载最多 1.5 GB，解包/复制总量最多 8 GB，并限制条目数量，拒绝路径穿越、符号链接及特殊文件。此路径仅支持 macOS 上通过 HTTPS 提供的 ZIP/DMG 更新；尚未实际下载或替换应用，也未在运行中验证 DMG 挂载和代码签名检查。

统一入口的界面已经使用 Rust `app-material` 主题 crate：包含 Material 风格配色、圆角卡片、导航、控件间距，以及明暗模式切换。Windows 原 egui 入口仍使用其现有 Material 风格代码和 eframe 0.27；其页面 API 尚未升级到统一入口的 eframe 0.33，故暂未共用新主题适配层。`runtimes/materialSkin/MaterialSkin.dll` 是原 Windows 工程的 .NET 运行库，不能作为 Rust 主题依赖。macOS 的 MacPorts 页面已接入 Rust `port installed`、`port outdated` 和按名称的 `port search`，在后台读取、合并活动版本与更新状态，提供列表过滤、目录搜索和刷新。安装、卸载及随后的端口缓存清理、单项升级、过期端口全量升级、搜索结果安装队列及确认后的 `port selfupdate` 也已接入：用户先在窗口确认，再由 macOS 系统管理员授权对话框授权；后台执行结束后刷新清单。MacPorts 默认源管理可读取固定 `/opt/local/etc/macports/sources.conf`、预览替换、经系统授权备份并原子写入，随后同步 ports tree。Homebrew 页从系统 `brew` 或用户专属目录读取 Formula/Cask 已安装版本与过期清单，提供筛选、后台刷新、目录搜索、单项安装/升级/卸载、过期包批量升级及确认后的元数据更新；没有系统 Homebrew 时，用户可主动下载固定上游提交到 Application Support，Rust 会在新目录中解包、执行版本预检并以回滚方式安装，同时保留含已安装 Cask 的现有目录。私有运行时只在 macOS 按用户请求下载，不随应用打包。

在 macOS 构建当前入口：

```sh
cargo check --manifest-path Cargo.toml -p app-unified
cargo build --manifest-path Cargo.toml -p app-unified
```

Windows 原程序源码继续以 `-p app-ui` 编译；它依赖 Windows API、MinGW `windres` 和独立运行资源。Rust 统一入口已接入部分 Windows 清理、安全、卸载、启动项和计划任务功能；AntiDefender 其余页面及运行时仍待逐项迁入。

## 迁移边界与后续工作

当前统一入口尚未达到两个原程序的功能对等。按 Swift 主导航逐项核对：

| 功能 | Rust 统一入口现状 | 仍需迁移 |
| --- | --- | --- |
| 应用与包管理 | 跨平台已安装应用列表与 Rust Material 应用集合（macOS 兼容导入旧 UserDefaults 集合、创建/删除、应用归类、筛选和当前集合记忆）；macOS 列表展示 bundle 名称、版本和构建号、Sparkle 更新源配置、App Store 收据标记及 MacPorts 文件所有权，并可检查和安装 Sparkle EdDSA 签名 ZIP/DMG 更新；支持的非系统 `.app` 包确认卸载、逐项复核常见 Bundle ID/唯一应用名残留，以及按签名 entitlement 和 Team ID 判断并在移动应用前后复核 App Group 残留；受限移入当前用户 Trash 并生成兼容的还原历史；最近卸载 Rust 页可读旧历史、显示可恢复项目、恢复或移除历史记录；MacPorts 已安装端口、更新列表、名称搜索、单项安装/卸载/升级、搜索结果安装队列、卸载后缓存清理、过期端口全量升级、自更新及默认源管理；Homebrew Formula/Cask 清单、过期清单、名称搜索、单项操作、过期包批量升级、确认后批量卸载、Cask `--zap`、应用页 Cask 更新检查与确认升级、元数据更新及 macOS 用户专属 Homebrew 引导安装；App Store Mac 软件目录搜索、`mas` 已安装/更新清单及单项获取/安装/更新/卸载；Linux dpkg/RPM/Pacman 已安装包清单、APT/DNF/Pacman 目录搜索及授权安装/升级/卸载；Windows WinGet、Chocolatey、Scoop、npm 更新扫描、确认后的单项更新及按精确包 ID 确认安装/卸载，卸载前重新核对最新扫描清单，安装器按保存的默认软件管理器设置筛选；Windows 软件卸载页复用原卸载清单、风险/共享组件提示、确认后的标准卸载、卸载后残留审计、可恢复隔离及清单还原 | App Store 实际运行验收；Windows 包管理器目标编译与实际运行验收；Linux 真机验收 |
| 安全 | 跨平台 ClamAV 文件/目录扫描、摘要及命中项；确认后将验证过指纹的命中文件移入系统废纸篓；macOS 复用现有签名库；FreshClam 官方签名更新入口；TwinClams 社区规则的受限 HTTPS 下载、格式检查、ClamAV 验证和版本化启用；独立的 ClamAV 目标每日或每周计划；macOS BeagleX 文件、启动项、网络进程、敏感权限、路径标记、进程可见性、Hosts 与 MIT Machunt 只读综合审计及独立每日/每周计划；旧 BeagleX 计划和上次运行时间导入 Rust 自动化状态；macOS/Linux Hosts 托管区块完整性检查；Windows Defender 状态、快速/完整/自定义扫描、签名更新及 12 类管理命令；Windows YARA-X 扫描、引擎状态检查和规则更新；Windows ClamAV/YARA-X/Defender 有序全量定义更新；Windows Defender/ClamAV/YARA-X 联合扫描、引擎就绪跳过原因、更新策略、逐引擎结果与取消；Windows Rootkit 启发式只读审计（进程枚举、服务/启动项路径、Hosts、驱动名称）；Windows 防火墙规则审计（启用入站允许规则风险、程序路径/签名和网络范围筛选、逐项确认后禁用/删除、修改前复核规则快照，结果记入自动化历史）；Windows Kudu Cloud CVE 查询（严重/高危筛选、搜索、分页、摘要、详情及 NVD 跳转；只在用户主动查询时读取已保存凭据，检查修复版本时进入统一包更新扫描确认）；Windows 本机应用隐私访问历史（摄像头/麦克风/位置汇总、权限/路径筛选、最近 30 天筛选、显式打开系统设置；只读注册表，不修改权限）；Windows Kudu Privacy Shield 设置（8 类本机隐私策略扫描、评分/进度/搜索、逐项和批量保护/恢复；变更经恢复 provider，批量结果进入 Kudu 历史并写入统一操作历史）；Windows Kudu Cloud 设备关联与连接设置（已保存密钥启动恢复、用户主动关联/重连/解除关联，界面及操作历史不记录密钥）；Windows Kudu 威胁监控只读展示（TCP/DNS 命中、黑名单版本、扫描时间和短时本机提示，Security 导航显示命中数；复用共享 Cloud Agent）；Windows Kudu Cloud 泄露监控（用户主动查询和操作；邮箱增删及额度校验、按邮箱筛选、按日期/账户数/确认状态排序、单项/批量确认和订阅入口；敏感事件遮蔽，邮箱和响应只留在内存）；Windows Kudu Cloud 威胁与通知偏好控制（读取并后台保存 shareThreatMonitor 和 showThreatNotifications；关闭云共享后活动 Agent 停止扫描、清空待发送告警；本机应用内提示可独立开关，并说明上传数据范围）；Windows 扫描/软件更新默认引擎设置和扫描引擎/WinGet、Chocolatey、Scoop、npm 就绪状态 | Windows 其余安全能力；Windows/Linux 构建与实机验收 |
| 清理 | 跨平台指定目录大文件、重复文件和空目录扫描，后台加载、大小阈值与结果上限；空目录、大文件及重复组的额外副本确认并重新校验后移入系统废纸篓；macOS 当前用户 Library 下按 bundle ID 排除已安装应用后的残留扫描、用完整签名 entitlement 所有权及 Team ID 过滤 Group Containers，并提供逐项复核废纸篓操作；macOS Rust 清理页迁入 26 条应用、浏览器、开发、包管理和日志缓存规则，支持分类/文件类型/路径筛选、候选审阅和复核后移入废纸篓；用户启动扫描后检查或安装固定 Mole 1.69.0 CLI 并读取 clean --dry-run 预览，将候选合并到同一审阅列表，由本工程确认后移入废纸篓；Windows 统一 Material 页接入 Kudu 临时文件、应用/浏览器/游戏/GPU 缓存扫描，按应用搜索、排序、选择、候选复核与回收站复验；可选原生维护操作保留影响说明、确认短语和异步执行；应用缓存页可跳转统一软件卸载页，操作记录写入自动化历史；收据页支持列表、分页明细、失败项确认重试、清空确认及 JSON 导出，清理和重试执行后尝试生成收据，收据清空/导出/重试结果均写入 Automation 操作历史；清理历史分享卡片聚合旧扫描记录和统一回执，仅输出已完成项目数、回收字节和固定类别白名单，支持深浅主题、横版/方版、PNG 保存、复制图像/说明和显式社交链接，排除路径、文件名、错误、计划任务、设备信息及回执原始类别 | 其他功能页操作历史仍需逐项接入；其他 Windows/Linux 专项规则；Windows 统一 UI 仍需目标系统构建与运行验收 |
| 压缩 | ZIP/JAR/GZIP/BZIP2/XZ/LZIP/LZ4/ZSTD/Brotli/Snappy/7Z/ISO/TAR/TAR.GZ/TAR.BZ2/TBZ/TBZ2/TAR.XZ/TXZ/TAR.ZST/TAR.ZSTD/TZST/TAR.BR/TAR.SZ 内容预览与安全解压，新目录输出；文件或目录 ZIP/TAR.GZ 压缩；按处理字节显示进度并可取消 | RAR、LRZIP、ZIPX、Apple Archive、WIM 和默认处理程序 |
| 截图 | 统一 Rust 页面显示器枚举、整屏捕获、缩略预览、拖拽区域选择、系统剪贴板图片读取/复制、画笔/矩形/椭圆/直线/箭头标注与撤销/重做、新 PNG 文件保存、可缩放置顶预览窗、通过运行时探测的 Tesseract OCR（优先简体中文和英文） | 三平台权限、Tesseract 识别及窗口行为验收 |
| Hosts | macOS/Linux 下载验证、冲突预览、备份、授权写入与 DNS 刷新；macOS/Linux 托管区块完整性检查及指纹保存；Windows 通过现有 Rust provider 读取系统 Hosts 文件，在当前用户配置目录保存并复核托管区块 SHA-256 指纹；更新成功后保存新基准 | 三平台写入和 DNS 实际运行验收 |
| 下载 | Rust Material 页启动本机 aria2c；macOS 读取旧 OSXMotrix 下载目录并首次复制最多 16 MiB 的任务会话，检测到旧应用的 aria2 RPC 仍运行时拒绝启动第二个引擎；私有配置与会话文件、本机随机令牌 RPC、链接及 `.torrent` 添加、任务自动刷新、暂停/恢复/移除、下载目录偏好、完成/失败界面提示、后台系统通知与退出时保存会话；通知只汇总成功/失败数量，不包含文件名或错误详情；保留原有并发和 BitTorrent 引擎选项 | Windows 应用专属 AUMID 与开始菜单快捷方式注册已迁入 Rust；Windows/Linux 实际运行验收 |
| 监控 | 跨平台 CPU、内存、磁盘、网络接口累计收发量与相邻快照速率、按 CPU/内存排序的前 30 个进程；Rust Monitoring 页显示最近 60 次 CPU 采样折线图、CPU 品牌和逻辑核心数、User/System 时间占比、每核心占用率、系统支持时的 1/5/15 分钟负载均值；macOS 读取 Foundation thermal state、IOKit GPU/温度/风扇、IOPS 电池容量/充电/健康/循环及 Mach Active/Wired/Compressed 内存、压力和 swap 速率；Linux 读取 sysfs 电池可用字段、`/proc/meminfo` 活动/可用内存及 `/proc/vmstat` swap 速率；Windows 读取系统电量、充电状态和续航估计；统一 Material 页显示可用细分，平台不支持的数据留空；主程序状态项和独立 Rust helper 继续显示并采样 CPU、内存、根卷及网络 | Windows/Linux 目标编译与运行验收、三平台监控 UI 和电池/内存实际读数验收、前 30 个进程运行时验收；Windows 电池健康/循环及 wired/compressed 内存分类当前无对应实现 |
| 自动化与启动项 | 统一 Material 页接入 Windows 启动项扫描、来源/名称筛选、启动耗时只读数据及确认后的启用、禁用和移除；Linux XDG autostart 用户/系统 `.desktop` 扫描、过滤、确认启停，系统项用用户级覆盖、用户项移入废纸篓；macOS LaunchAgent/LaunchDaemon 和自有应用登录启动项扫描、确认启停及移入用户废纸篓；跨平台内存告警阈值、持续时间、24 小时内存/进程历史及告警/操作记录；ClamAV 扫描、内存 purge、进程结束、启动项变更和大文件/重复项/空目录移入废纸篓会写入操作历史；macOS 手动和可选自动 purge；Windows Kudu 游戏模式接入统一 Automation 页，读取/保存原有 gameMode 配置并保留 18 项优化、自定义进程名单和游戏进程自动检测/启用/退出恢复；手动启用需确认不可逆影响，可恢复设置沿用快照，支持恢复重试和明确放弃快照，操作结果写入 Automation 历史 | Windows 计划清理已接入统一 Automation 页，支持任务读取、创建/更新、旧版任务确认迁移、立即运行/删除和日志复核，并复用 Rust CLI 与 Windows 任务计划程序 provider；其它功能页的历史操作记录仍需逐项接入；其他应用通过 ServiceManagement 注册的 Login Items 仍由系统设置管理 |
| 系统集成 | Downloads 页的完成/失败系统通知已接入；Windows 通知使用 Rust 注册的应用专属 AUMID；macOS 菜单栏状态项、指标偏好和登录时独立 helper 接入 Rust 主程序与用户 LaunchAgent，并安全移除已识别的旧本地 Swift LaunchAgent 与旧 `SMAppService` 登录项 | Finder 扩展、统一通知中心、通知偏好、权限与系统事件处理 |
| Android 与 Windows 专项 | Windows Kudu 右键菜单维护已进入统一 Material 页，支持扫描进度/取消、作用域/来源/状态/关键词筛选、按二进制分组、批量选择、启用/禁用、删除二次确认、管理员重启、Win11 提示偏好和操作历史；Windows 激活状态和已安装许可尝试接入统一页，保留状态刷新、组织许可额外确认、可取消命令及密钥输出遮蔽；Windows 服务管理接入统一页，支持服务状态扫描、来源/安全/类别/状态筛选、安全推荐项选择、启动类型修改确认、加密恢复记录读取/恢复/删除；Windows Kudu 恢复中心迁入统一 System 页，提供分页读取系统变更记录、保留无法解密记录并由用户确认删除、冲突检测后恢复、注册表密封备份清单/权限提示/还原前快照/文件定位及 JSON 导出；恢复动作纳入应用级互斥锁和隐私最小化的 Automation 历史；Android 及其它 Windows 专项仍保留在原 Rust crate，未全部进入统一 UI | Android 专项共同导航与验收；Windows 其它系统维护能力迁移；Windows/Linux 目标平台编译与运行验收 |

每项迁移应完成可工作的 Rust 服务、平台差异检测、统一 UI 接线、验证及平台打包，再替换旧入口。完成全量迁移还需让 macOS 十个主导航功能、Windows 原有功能页和系统扩展均在 Rust 入口达到功能对等，才能移除 SwiftUI 主程序及旧 Windows UI。窗口、安装包及依赖清单须针对每个目标系统分别打包；运行时还需检查系统版本、可执行工具与权限。macOS SwiftUI 程序和原 Windows 程序在功能对等前仍是各自完整功能入口。

## 本机验证

2026-11-12 Homebrew 用户专属引导迁移：macOS Rust Homebrew 页在没有系统 `brew` 时提供显式准备入口；下载上游 `Homebrew/brew` 固定提交 `a6fea6bd59bbddf1cbc758d81b5ad9aadf943a30` 的归档，限制为 256 MiB，写入用户 Application Support 临时文件并解包到同卷暂存目录。通过 `brew --version` 检查后再替换；已有 Cask 数据时拒绝覆盖，最终检查失败时恢复旧目录。用户专属路径使用受限 Git shim，归档不随应用打包。BSD-2-Clause 上游许可已存入 `LICENSES/third-party/homebrew-brew-BSD-2-Clause.txt`。`cargo fmt --manifest-path Cargo.toml -p app-unified --check`、`cargo check --manifest-path Cargo.toml --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行测试、下载或执行 Homebrew，也未进行 UI 与实际包操作验证，Windows/Linux 构建和运行未验证。

2026-11-12 Homebrew 批量卸载与 Cask `--zap` 迁移：Rust Material Homebrew 页支持勾选最多 500 个已安装 Formula/Cask、逐项确认和后台串行卸载；执行前只重读已安装清单并确认每个目标仍存在，不依赖“过期包”查询。部分失败会继续处理其余包，并汇总成功数及最多 20 项错误。单项和批量 Cask 卸载共用 `--zap` 选项；Formula 不会收到该参数，确认窗口提示 Cask 清理可能移除其他应用共用文件（见 [Homebrew brew(1)](https://docs.brew.sh/Manpage)）。`cargo fmt --manifest-path Cargo.toml -p app-unified`、`cargo check --manifest-path Cargo.toml --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行测试、Homebrew 命令或 UI，Windows/Linux 构建与运行未验证。

2026-11-12 Homebrew Cask 应用更新迁移：macOS Applications 页可检查已安装 Cask 应用的更新；Rust 读取 `brew outdated --cask --greedy --json=v2` 和 `brew info --cask --json=v2 --installed`，命令分别限时 20/30 秒、输出限制 4/32 MiB，过期 Cask 最多 500 个、已安装 Cask 最多 2,000 个。按 Bundle ID 优先、唯一 `.app` 文件名次之关联应用，歧义关联跳过；跳过带 App Store 收据或归 MacPorts 所有的应用，避免跨包管理器升级。用户确认后调用 `brew upgrade --cask --greedy <token>`，更新完成后重新检查。无需下载完整 Cask API 目录；本地 Homebrew 元数据仍须用户通过包页更新。命令依据 [Homebrew Querying brew](https://docs.brew.sh/Querying-Brew) 和 [brew(1)](https://docs.brew.sh/Manpage)。`cargo fmt --manifest-path Cargo.toml -p app-unified --check`、`cargo check --manifest-path Cargo.toml --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行测试、Homebrew 命令或 UI，Windows/Linux 构建与运行未验证。

2026-11-12 Windows 包管理器安装/卸载迁移：统一 Packages 页支持按 WinGet、Chocolatey、Scoop、npm 精确 ID 安装；已安装 ID 阻止重复安装，扫描结果中的已安装或过期项目可确认后卸载。卸载执行前再次比对最近扫描清单；ID 按来源做字符白名单校验，命令使用参数数组并由 Windows command runner 执行，最长 10 分钟；操作结束后重扫。安装/卸载均由确认窗口提示网络、协议接受、安装程序及系统文件改动；界面不搜索包目录，用户需输入已知精确 ID。命令参数核对 [WinGet install](https://learn.microsoft.com/en-us/windows/package-manager/winget/install)、[WinGet uninstall](https://learn.microsoft.com/en-us/windows/package-manager/winget/uninstall)、[Chocolatey install/uninstall](https://docs.chocolatey.org/en-us/choco/commands/)、[Scoop commands](https://github.com/ScoopInstaller/Scoop/wiki/Commands) 和 [npm global install/uninstall](https://docs.npmjs.com/cli/uninstall/)。`cargo fmt --manifest-path Cargo.toml -p app-unified` 与 macOS `cargo check --manifest-path Cargo.toml --locked --offline -p app-unified -j 6` 通过；未运行测试或包管理器命令。Windows target 未安装，Windows provider/命令/界面和 Linux 实机未验证。

2026-11-12 本地构建缓存清理与 Git LFS 推送准备：`cargo clean` 移除约 768 MiB Cargo 输出；清除 `build/cargo-target` 约 2.7 GiB 及 `build/DerivedData` 构建产物，保留 SwiftPM `SourcePackages` 约 313 MiB 和 `build/Release/OSXUtility.zip` 约 8.9 MiB。将 5 个超过 100 MiB 的历史文件和其他工具链二进制改为 LFS 指针；LFS 已上传 3,829 个对象、约 3.3 GB。将本地未推送提交中的大二进制转换为 LFS 指针后完成快进推送；`main` 与 `origin/main` 均为 `b1ca968b501ff1b56383ec308616f47782c7f32d`，工作区干净。README 已说明克隆前安装 Git LFS。

2026-11-12 Rust ISO 解包迁移：统一归档页新增 `.iso` 预览与安全解包，使用纯 Rust `hadris-iso` 2.5.0 读取 ISO 9660、Joliet 和 Rock Ridge 目录，并按 32 KiB 分块读取文件；该读取路径要求 2048 字节逻辑块，不处理 UDF 或 Apple Partition Map。预检将路径表限制为 1 MiB；目录树最多 100,000 项、256 层，路径最多 4096 字节，预览清单最多 16 MiB，累计展开最多 100 GiB。拒绝符号链接、设备项、关联文件、重复/循环目录、路径冲突、Windows 保留设备名和不安全路径；解包复核预览清单并在新目录中创建文件。MIT 许可证和上游提交 `d94747a8f859168c0bd7f0af42c0d6eefac9a71b` 已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS `cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行测试、实际 ISO 解包或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust 7z 解压迁移：统一归档页支持 `.7z` 预览和安全解压，使用纯 Rust `sevenz-rust2` 0.25.0，按单线程执行；头部与 LZMA/LZMA2/PPMd 字典各自限制为 256 MiB，累计展开输出最多 100 GiB；这些限制不是进程总内存上限。启用 LZMA/LZMA2、Brotli、BZIP2、Deflate、LZ4 和 PPMd 解码；未启用加密及 Zstandard 7z codec。预览复核反删除条目、危险路径、Windows 保留设备名、大小写冲突和带数据目录；解压逐项创建新文件、不覆盖并消费/校验条目。Apache-2.0 及所启用 codec 的许可已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS 锁定依赖检查和 `git diff --check` 通过；未运行测试、真实归档操作或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust Snappy 解压迁移：统一归档页支持 Snappy framed `.sz`/`.snappy` 单流与 `.tar.sz`/`.tar.snappy` TAR 预览和解压，使用纯 Rust `snap` 1.1.2 `FrameDecoder`，并为其可能产生的细粒度读取增加 32 KiB 缓冲。拒绝空输入；帧校验与截断错误由解码器返回，输出沿用 100 GiB 上限、路径审查、新目录、不覆盖、取消和进度流程。仅支持 Snappy framed 格式，不支持 raw Snappy block。BSD-3-Clause 许可及上游信息已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS 离线锁定依赖检查和 `git diff --check` 通过；未运行测试、归档操作或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust Brotli 解压迁移：统一归档页支持 `.br`/`.brotli` 单流及 `.tar.br`/`.tar.brotli` TAR 预览和解压，使用 `brotli-decompressor` 6.3.1 的纯 Rust `Read` 解码器，关闭默认功能并只启用安全的 `std` 流接口；输入缓冲为 32 KiB，输出沿用 100 GiB 上限。TAR 预览和解压在读取条目后继续消费压缩流，以触发完整解码错误检查；路径安全、新目录、不覆盖、取消和进度逻辑沿用归档流程。BSD-3-Clause 许可及上游信息已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS 离线锁定依赖检查和 `git diff --check` 通过；未运行测试、归档操作或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust Zstandard 解压迁移：统一归档页支持 `.zst`/`.zstd` 与 `.tar.zst`/`.tar.zstd`/`.tzst` 预览和解压，使用纯 Rust `ruzstd` 0.9.1 流式解码；单个解码窗口最多 256 MiB，跨帧总输出最多 100 GiB。逐帧校验内容校验和，支持连续帧及 skippable frames，并在 TAR 浏览结束后继续读到压缩流末尾以完成校验；需要外部预置字典的帧会报错。MIT 许可证及上游信息已写入 `LICENSES/ThirdPartyNotices.md`。本次只做 `cargo fmt`、锁定依赖的离线编译检查和 `git diff --check`；未运行归档操作、测试或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust LZ4 解压迁移：新增 `.lz4` LZ4 帧流预览和解压，使用纯 Rust `lz4_flex` 0.14.0 `FrameDecoder`，保留 checked/safe decode 并以流方式处理帧；复核发现上游会把不完整的标准帧描述符/块头误判为正常 EOF，因此在 `vendor/lz4_flex` 保留本地补丁并固定上游 commit：标准帧截断时报 `UnexpectedEof`，旧版 LZ4 帧仍可用 EOF 终止。沿用 100 GiB 展开量、新目录、不覆盖和取消/进度流程；MIT 许可和补丁信息已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS `cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；本次重新检查补丁后的构建，未运行归档操作、测试或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust LZIP 解压迁移：新增 `.lz`/`.lzip` 单文件流预览和解压，使用 `lzma-rust2` 0.25.0 的 `LzipStream`，将成员字典内存限制为 256 MiB，输入缓冲限制为 32 KiB；完整解码并校验 LZIP 成员，兼容成员后允许的填充或说明数据。沿用 100 GiB 展开量、新目录、不覆盖、取消/进度流程。此 crate 与 Apache-2.0 许可已在 XZ 批次登记。`cargo fmt -p app-unified`、macOS `cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行归档操作、测试或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust XZ 解压迁移：新增 `.xz` 单文件流及 `.tar.xz`/`.txz` TAR 预览和解压，采用纯 Rust `lzma-rust2` 0.25.0 流式 `XzReader`，每个解码块的字典与估算开销限制为 256 MiB；沿用 100 GiB 展开量限制、安全路径审查、新目录、不覆盖及取消/进度流程。crate 的 Apache-2.0 许可、版本和上游信息已记录于 `LICENSES/ThirdPartyNotices.md`。`cargo fmt -p app-unified`、macOS `cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行归档操作、测试或 UI，也未验证 Windows/Linux 构建和运行。

2026-11-12 Rust BZIP2 解压迁移：新增 `.bz2`/`.bzip2` 单文件流与 `.tar.bz2`/`.tbz`/`.tbz2` TAR 预览和解压，采用 bzip2 0.6.1 `MultiBzDecoder`（默认后端 `libbz2-rs-sys` 0.2.6 的 Rust 实现），沿用 100 GiB 限制、条目路径审查、新目录、不覆盖和取消/进度流程。crate 及传递依赖许可和上游信息已记录于 `LICENSES/ThirdPartyNotices.md`。macOS `cargo check --locked --offline -p app-unified -j 6`、`rustfmt` 和 `git diff --check` 通过；未运行归档操作、测试或 UI。

2026-11-12 Rust GZIP 解压迁移：新增 `.gz`/`.gzip` 单文件流预览和解压，预览完整校验并计数多成员 GZIP 输出，统一限制 100 GiB；解压写入同目录下的新文件夹，拒绝不安全输出名，不覆盖已有文件并沿用取消/进度机制。macOS `cargo check --locked --offline -p app-unified -j 6`、`rustfmt` 和 `git diff --check` 通过；未运行归档操作、测试或 UI。

2026-11-12 OSXMotrix 下载功能迁移：Rust 下载页首次启动时会只读复制旧 `OSXMotrix/aria2.session`（上限 16 MiB，拒绝符号链接和非普通文件），通过 `defaults` 读取旧下载目录；旧 aria2 RPC 若仍响应则提示退出原应用，避免启动第二个引擎同时访问下载目录。复制不删除或改写旧会话；aria2 启动参数补回并发连接、DHT 与本地 peer discovery 设置。页面新增目录选择与立即保存、任务来源/目录、上传和下载速度及跨平台打开任务目录；`rustfmt`、`git diff --check` 和 macOS `cargo check --locked --offline -p app-unified -j 6` 通过。未用旧偏好/会话实际启动 aria2，也未做 UI、Windows 或 Linux 运行验收。

2026-11-12 Sparkle 签名更新安装迁移：Applications 页现可从签名 appcast 元数据下载 ZIP/DMG，使用 Ed25519 严格校验、限制归档大小/条目/解压体积并拒绝路径穿越、符号链接和特殊文件；安装前复核 Bundle ID、版本、代码签名和 Team ID，通过同卷暂存及原子替换安装，失败时回滚并在下次启动恢复。`cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过，提交 `135a1c34`。尚未下载真实更新、执行实际应用替换、挂载 DMG 或运行代码签名校验；UI 未运行，Windows/Linux 不支持此 macOS 专用更新流程。

2026-11-08：macOS `cargo check -p app-unified --locked` 和 `cargo build -p app-unified --locked` 通过，同时编译了导入的 `app-core`；此结果不证明 Windows/Linux 编译、安装包、ClamAV 调用或实际 GUI 行为。尚未运行任何会修改系统状态的功能。完整功能迁移及三平台验收仍待进行。

2026-11-08 Material 与 MacPorts 迁移批次：macOS `cargo check --locked -p app-material -p app-unified -j 6` 通过；`cargo test --locked -p app-unified -p app-material -j 6` 通过，包含三个 MacPorts 解析测试。旧 eframe 0.27 在本机 macOS 26 启动时因 Objective-C 类型编码校验崩溃；统一入口升级为 [eframe 0.33.3](https://github.com/emilk/egui/tree/v0.33.3/crates/eframe)，间接使用包含 [macOS 26 启动修复的 winit 0.30.13](https://github.com/rust-windowing/winit/releases/tag/v0.30.12)。eframe 0.33.3 的 crate 许可证为 MIT OR Apache-2.0，本工程未修改上游源码。升级后在本机实际打开了 Rust 窗口，检查了明暗模式与列表卡片宽度，并读取到 508 个 MacPorts 端口和 30 项更新；界面搜索 `aria2` 显示一个结果，其版本、分类和描述与本机 `port search --name --glob '*aria2*'` 输出一致。此数值是本机当次运行快照，不代表其他设备。Windows/Linux 编译、安装包及其他页面功能尚未验收。

2026-11-08 MacPorts 操作迁移批次：将端口名校验、shell 与 AppleScript 两层转义、系统授权执行、用户确认、后台状态及完成后刷新接入 Rust。`cargo test --locked -p app-unified -j 6` 通过，包括非法选项和 shell 元字符拒绝用例。构建与测试不会触发安装、卸载或升级；管理员授权和实际系统改动尚未在设备上验证。

2026-11-08 Hosts 迁移批次：`cargo test --locked -p app-unified -j 6` 的 6 个测试通过，`cargo build --locked -p app-unified -j 6` 通过。本机 Rust 窗口实际完成来源下载与只读预览，显示 37 条待应用映射、0 条冲突、37 条旧托管映射待替换；确认窗口已检查并取消。系统 Hosts 写入、DNS 刷新和 Windows/Linux 构建及运行尚未验证。

2026-11-08 Linux Hosts 写入补充：复用 macOS 的备份和预览哈希复核，增加 `pkexec` 授权写入及系统 DNS 刷新命令选择。缺少 Linux 编译目标和设备，相关代码只经过 macOS 构建下的命令生成测试；不能证明 Linux 二进制可编译或实际授权正常。

2026-11-08 统一入口页面归并：概览、应用、MacPorts、安全和 Hosts 的 Rust 页面渲染分别移至对应 `features/<业务域>/*_ui.rs`；`main.rs` 保留窗口外壳、导航与任务状态接线。此批仅移动方法并调整可见性，不改变各页行为。`cargo check --locked -p app-unified -j 6` 通过，后续仍需在新增页面时维护各功能的后台状态边界。

2026-11-08 ClamAV 扫描扩展：本机 `clamscan` 1.5.4 未在默认 `/opt/local/share/clamav` 找到数据库；改为优先使用现有 `~/Library/ClamAV` 后，Rust 窗口实际完成一个本地无害文件扫描，显示 1 个已扫描文件、0 个命中和解析后的摘要。签名库在运行时被 ClamAV 提示超过 7 天，界面会把清洁结果标为“签名过期”。`cargo test --locked -p app-unified -j 6` 的 8 个测试和 `cargo build --locked -p app-unified -j 6` 通过。目录扫描、感染样本、超时及 Windows/Linux 运行未实测。

2026-11-08 ClamAV 隔离迁移：每个命中项仅在其位于本次扫描目标内、且为普通非符号链接文件时生成隔离候选；单文件最大 256 MiB、总指纹数据最大 512 MiB、最多 50 个候选并限制额外指纹采集时间。用户逐项确认后，重新验证规范路径、文件大小和 SHA-256，再用 ClamAV 对单个文件复扫并核对相同病毒名，复扫后再次验证 SHA-256 才调用系统废纸篓；成功后从当前结果中移除该命中并持久记录操作。`cargo fmt -p app-unified`、`git diff --check`、macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未运行感染样本、移入废纸篓、测试或实际 UI。Windows/Linux 目标与行为仍未验证。

2026-11-08 TwinClams 社区签名迁移：统一安全页提供社区规则状态与更新入口；使用运行时可用的 curl 强制 HTTPS 重定向、逐文件 45 秒超时和大小上限，检查 UTF-8、逻辑/哈希规则格式后写入用户私有暂存目录，再用本机 ClamAV 单独加载并验证，成功后原子移入版本目录并保留最近三版。扫描显式加载可用的官方数据库目录及最新经验证的 TwinClams 目录；Windows 使用运行时发现的系统 curl.exe，否则显示不可用。资源来自 [splunk/twinclams](https://github.com/splunk/twinclams)，BSD 2-Clause 版权和许可证文本已由既有 `ThirdPartyNotices.md` 与 `LICENSES/TwinClams-BSD-2-Clause.txt` 记录。`cargo fmt -p app-unified`、`git diff --check` 和 macOS `cargo build --locked --offline -p app-unified -j 6` 通过；本次未下载/安装规则、未执行 ClamAV 验证、测试或 UI。Windows/Linux 二进制和签名库真实运行仍未验证。

2026-11-08 macOS 残留文件迁移：Material Cleanup 新增 macOS 专属页，检查当前用户 Library 中 12 类残留目录及 Group Containers，以 bundle ID 排除已安装应用；Group Containers 仅在所有可见应用 Team ID 均可读取、且目标 Team ID 未安装时显示。忽略 Apple 项、隐藏项、符号链接和应用包，并限时 30 秒、最多遍历 200,000 项及展示 1,000 个候选。每个候选显示类别、路径和计算体积；移入废纸篓前重新检查规范路径、普通文件/目录类型、修改时间、完整子树体积及当前已安装应用身份。`cargo fmt -p app-unified`、`git diff --check` 和 macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未运行扫描、废纸篓操作、测试或 UI。精确 App Group entitlement 所有权、卸载向导联动、Mole/缓存规则及 Windows/Linux 清理仍未迁移。

2026-11-08 ZIP/JAR 解压迁移：Rust 页先预览条目与声明展开大小，拒绝路径穿越、重复名称、符号链接和超额归档，再向用户确认输出目录；解压仅新建目录及文件，运行时累计展开上限 100 GiB，失败会提示可能留下部分输出。使用原工作区的 [zip 2.4.2](https://github.com/zip-rs/zip2)，MIT 许可证已归档到 `LICENSES/third-party/zip-rs-MIT.txt`，没有修改上游源码。单元测试覆盖嵌套文件提取和父目录穿越拒绝；本机 Rust 窗口实际预览并解压一个测试 ZIP，输出文件内容与原始内容一致。其他归档格式、压缩、进度、取消及 Windows/Linux 运行仍未迁移或验证。

2026-11-08 ZIP 创建补充：Rust 归档页增加文件/目录压缩入口，后台扫描并预览文件数、原始大小和输出路径；拒绝符号链接、不安全名称、超过 100,000 个条目或 100 GiB 输入，确认后在源目录旁新建 ZIP，保留空目录，失败尝试删除不完整文件。压缩前重新扫描输入并核对预览，避免覆盖现有文件。`cargo test --locked -p app-unified -j 6` 的 10 个测试通过，包括目录压缩、解压往返；`cargo build --locked -p app-unified -j 6` 通过。本机 Rust 窗口实际预览并压缩一个测试文件，显示新 ZIP 路径；`unzip -t` 验证产物完整。其他格式、进度、取消及 Windows/Linux 运行仍待迁移或验证。

2026-11-08 Homebrew 已安装包迁移：统一包管理页面增加 Homebrew 入口，运行时定位系统 `brew`，后台调用 `list --cask --versions` 和 `list --formula --versions`，按名称筛选并确认逐项卸载。命令使用结构化参数和包名校验，不启用自动更新或分析。本机无可执行 `brew`，Rust 窗口显示不可用状态，因此清单和卸载的真实 Homebrew 运行结果未验证；模拟命令集成测试验证了两类清单与卸载参数。`cargo test --locked -p app-unified -j 6` 的 12 个测试和 `cargo build --locked -p app-unified -j 6` 通过。

2026-11-08 大文件扫描迁移：统一 Cleanup 页允许指定目录与 1–102400 MiB 阈值，只读递归扫描普通文件；跳过隐藏项、符号链接及 macOS `.app` 目录，最多遍历 200,000 项、运行 30 秒、显示最大的 500 项，并提示未读目录。单元测试覆盖嵌套文件与隐藏项；本机 Rust 窗口扫描测试目录，正确显示一个 2 MiB 文件。尚未迁入重复文件分析、移入废纸篓及其他清理规则。

2026-11-08 重复文件扫描补充：Cleanup 页新增只读重复文件标签，复用目录遍历与阈值限制，先按大小和前 4 KiB 的 SHA-256 缩小候选，再以完整文件 SHA-256 分组，按额外副本大小排序。完整哈希失败时跳过对应文件并显示失败数；最多显示 500 组。单元测试覆盖前缀相同、末尾不同的文件，本机 Rust 窗口正确识别两个 1 MiB 相同测试文件。当前结果仅供查看，尚未迁入保护副本、移入废纸篓及变更后复核。

2026-11-08 ClamAV 官方签名更新迁移：统一安全页检测 `freshclam`，在后台通过临时配置和 `--datadir` 将官方库写入用户目录；任务限制为十分钟，分别截断标准输出与错误输出到 2 MiB，结束后确认 `.cvd` 或 `.cld` 存在，并清理临时配置。更新时禁用扫描，扫描时禁用更新。macOS 用户目录继续使用 `~/Library/ClamAV`，Linux 与 Windows 使用各自用户数据目录。模拟 FreshClam 集成测试通过，Rust 窗口显示更新按钮；真实下载、三平台运行与签名有效性验证尚未完成。

2026-11-08 系统监控快照迁移：新增 Rust Monitoring 页，在后台以 `sysinfo 0.40.1` 读取 CPU、内存、磁盘、网络接口累计收发量和进程，CPU 等待最小采样间隔后再次刷新；只读显示前 30 个高 CPU 进程和手动刷新。上游仓库为 https://github.com/GuillaumeGomez/sysinfo，MIT 许可证已归档到 `LICENSES/third-party/sysinfo-MIT.txt`，未修改上游源码。`cargo check --locked -p app-unified -j 6`、15 个单元测试及 `cargo build --locked -p app-unified -j 6` 通过；本机 macOS Rust 窗口实际显示 CPU、内存和进程快照。磁盘和网络改动已通过测试和构建，但界面检查时本机锁屏，尚未实测相应卡片；Windows/Linux 构建与运行未验证，菜单栏代理尚未迁移。

2026-11-08 Homebrew 目录与操作补充：统一包管理页增加 Formula/Cask 名称搜索，搜索结果可确认单项安装，已安装项可确认单项升级或卸载；后台执行完成后刷新清单。查询与包名限制为名称字符，命令参数独立传入，不拼接 shell。命令语义依据 [Homebrew 官方手册](https://docs.brew.sh/Manpage) 的 search、install、upgrade、uninstall 章节。本机未安装 Homebrew，只有模拟命令测试和 macOS Rust 构建；真实目录查询、安装/升级及窗口操作尚未验收。

2026-11-08 监控自动刷新补充：监控页默认在可见时每 5 秒启动一次后台快照，可在页内关闭；手动刷新仍可用，刷新任务未结束前不重复启动。页面仅在可见时安排下一次重绘。该改动已通过 Rust 测试和 macOS 构建，锁屏导致自动刷新界面行为尚未实测。

2026-11-08 Linux 包清单迁移：统一包管理页在 Linux 运行时选择 dpkg-query、RPM 或 Pacman 的本地包数据库，后台读取已安装名称和版本，支持筛选与刷新；没有工具时显示错误。dpkg 会过滤未处于 installed 状态的记录。命令格式依据 [Debian dpkg-query 手册](https://manpages.debian.org/trixie/dpkg/dpkg-query.1.en.html)、[RPM Query Format](https://rpm.org/docs/latest/man/rpm-queryformat.7) 和 [Arch Pacman 手册](https://man.archlinux.org/man/pacman.8.en)。本机缺少 Linux 目标和设备，仅 macOS 编译及模拟命令测试通过，Linux 实际查询及界面尚未验证。

2026-11-08 Windows WinGet 入口补充：统一包管理页复用已导入的 `WindowsKuduSoftwareUpdater` provider，在后台只读扫描 WinGet 已安装软件和可用更新，显示已有解析结果及管理器错误；首次及后续扫描均由窗口确认。provider 会传入 WinGet 的 source agreement 接受参数，确认窗口明确提示并由用户点击“Accept and scan”后才执行。本机只有 macOS 编译，缺少 Windows 目标和设备；Windows 分支编译、实际扫描及窗口尚未验证。

2026-11-08 Windows Defender 状态补充：统一安全页在 Windows 上后台调用已导入的 `WindowsDefenderStatus` WMI provider，显示服务、反病毒和实时保护开关、签名版本、快速/完整扫描天数及不可用原因；可手动刷新。只读采集不会更改 Defender 配置。本机只有 macOS 编译，缺少 Windows 目标和设备；Windows 分支编译、WMI 采集和界面尚未验证。

2026-11-08 Windows WinGet 单项更新补充：统一包管理页的可更新条目增加逐项确认，明确提示 source/package agreement 接受、下载和已安装文件变更，然后在后台调用原 Windows Rust provider 的 `update_selected`；操作结束显示结果，成功后刷新清单。限制来源为 WinGet/MS Store 并复用包 ID 校验。原 provider 在超时及错误分类中处理运行结果；当前 macOS 编译通过，但 Windows 目标编译和实际更新尚未验证。

2026-11-08 空目录扫描迁移：Cleanup 页增加只读空目录标签，沿用 30 秒、200,000 项和 500 条显示上限；不跟随符号链接、不深入隐藏目录及 macOS 应用包。只有实际没有任何目录项的目录才列为结果，包含隐藏文件或符号链接的目录不误报；不把用户选择的根目录列为待清理项。三类清理扫描同一时间只运行一个。18 个 Rust 测试及 macOS 构建通过；锁屏导致新标签界面尚未实测，删除与废纸篓流程尚未迁入。

2026-11-08 网络速率补充：监控页在收到第二个及后续快照时，按同名接口累计字节差与两次采样间隔计算 MiB/s；间隔不足 1 秒、超过 15 秒或计数器回退时不显示速率，避免长时间离开页面后的平均值被误认为当前速率。网络累计收发量仍保留。Rust 单元测试覆盖正常增量、回退与异常间隔；macOS 构建通过，锁屏导致页面速率显示尚未实测。

2026-11-08 TAR/TAR.GZ 解压补充：统一归档页可预览并解压 `.tar`、`.tar.gz`、`.tgz`，使用 [tar 0.4.46](https://github.com/composefs/tar-rs) 与 [flate2 1.1.10](https://github.com/rust-lang/flate2-rs)，按 MIT 许可证使用，许可证文本归档于 `LICENSES/third-party/`，未修改上游源码。预览限制 100,000 条和 100 GiB 声明展开大小，拒绝链接、特殊文件、重复名称与路径穿越；确认后解压到归档旁的新目录，运行时再次限制累计写入量。单元测试覆盖 TAR/TAR.GZ 往返、链接和路径穿越拒绝；本机 macOS Rust 测试通过。界面实测、Windows/Linux 构建与运行、其他格式、TAR 创建、进度和取消仍待完成。

2026-11-08 TAR.GZ 创建补充：归档页可在 ZIP 与 TAR.GZ 之间选择输出格式；预览时使用相同的目录遍历、符号链接拒绝、条目和大小限制，确认后在输入旁创建不覆盖已有文件的 TAR.GZ，保留空目录，错误时清理不完整产物。单元测试已覆盖目录与空目录压缩后解压往返；本机 macOS Rust 测试通过。格式选择和后台压缩的实际窗口操作、Windows/Linux 构建与运行、其他格式、进度和取消仍待验证或迁移。

2026-11-08 Homebrew 过期与批量升级补充：后台清单读取加入 `brew outdated --formula --quiet` 和 `--cask --quiet`，已安装项使用 `list --versions --full-name` 保留 tap 名称，在列表标记过期项。点击“Upgrade all outdated”后先展示全部待升级 Formula/Cask 名称及依赖变更提示，确认时复查清单未变化，再分两组调用 `brew upgrade --formula <names...>` 与 `--cask <names...>`；完成或失败后刷新清单，失败提示可能已有部分包变化。最多一次升级 500 包，参数独立传入。命令依据 [Homebrew 官方手册](https://docs.brew.sh/Manpage)；模拟 `brew` 集成测试覆盖扫描与两组批量命令。本机未安装 Homebrew，实际升级和窗口操作尚未验收。

2026-11-08 Homebrew 元数据更新补充：统一页面新增显式确认的 `brew update` 入口，在后台更新 Homebrew、Formula、Cask 与 tap 元数据；操作期间禁用同页的清单刷新、搜索、安装、升级和卸载，完成或失败后重新读取清单。该操作不会主动升级已安装软件，但可修改 Homebrew 自身与本地元数据。命令行为依据 [Homebrew 官方手册](https://docs.brew.sh/Manpage)；模拟 `brew` 命令测试覆盖调用。本机未安装 Homebrew，真实联网更新和窗口操作尚未验收。

2026-11-08 MacPorts 过期端口全量升级补充：统一页面展示待升级端口和目标版本，用户确认后再次运行 `port installed` 与 `port outdated`，若清单变化则拒绝操作；一致时通过 macOS 系统管理员授权运行 `port upgrade outdated`，完成或失败后刷新清单。一次预览最多 500 项；MacPorts 本机 `port help upgrade` 建议以 `outdated` 伪端口表达式升级全部过期端口。单元测试覆盖预览版本变化识别；macOS Rust 构建通过，管理员授权、真实升级及窗口操作尚未验收。

2026-11-08 MacPorts 自更新补充：统一页面增加显式确认后的 `port selfupdate`，使用 macOS 管理员授权在后台更新 MacPorts 基础程序和本地 ports tree，结束后刷新已安装清单。依据本机 `port help selfupdate`，该命令可能联网并修改 MacPorts 自身，但不会主动升级已安装端口。21 个统一入口测试与 macOS 构建通过；未在本机执行真实自更新或测试授权窗口。

2026-11-08 MacPorts 卸载缓存清理补充：参照原 Swift 流程和 `documents/bugfixes/2026-10-15-uninstall-cache-cleanup.md`，统一 Rust 入口在 `port uninstall <name>` 成功后执行 `port clean --all <name>`，两步共用同一次管理员授权；清理失败明确报告“已卸载但清理失败”，不掩盖卸载结果。确认窗口提前提示缓存下载、构建文件和日志将被删除。21 个单元测试与 macOS 构建通过，真实授权、卸载及清理未执行。

2026-11-08 aria2 下载迁移：统一 Rust 入口增加 Downloads 页。后台启动 aria2c，绑定本机 RPC，使用 32 字节随机令牌和私有配置文件；会话与下载目录偏好保存在用户数据目录，文件写入所选下载目录。页面支持 HTTP/HTTPS/FTP/magnet 链接、最多 8 MiB 的 `.torrent` 文件、任务进度与速度、暂停、恢复和确认后移除任务（不删磁盘文件）；只在已见任务转为完成或失败时显示最多 20 条近期事件。退出时通过 RPC 保存会话并关闭本次启动的引擎。RPC 响应限制 4 MiB，读写超时 5 秒。Rust 测试包含临时目录内真实 aria2c 启动、版本/任务查询、添加本机 URL 与退出，不访问外网。macOS 窗口交互、真正文件传输和 Windows/Linux 运行尚未验收；系统通知仍待迁移。

2026-11-08 MacPorts 默认源管理补充：统一页面后台读取固定路径 `/opt/local/etc/macports/sources.conf`，仅接受一条明确的 `[default]`，保留其他源和原有换行格式。输入限制为不含凭据、查询和片段的 rsync、HTTP、HTTPS 或绝对 file URL；预览后由用户确认，再复核配置哈希，通过 macOS 管理员授权创建同目录备份和临时文件、原子替换并执行 `port selfupdate`。同步失败会明确报告源已修改及备份路径。配置读取和写入均有 1 MiB 上限；不支持 MacPorts 自定义安装前缀。实现参照 [MacPorts sources.conf 示例](https://github.com/macports/macports-base/blob/master/src/macports1.0/tests/sources.conf)。单元测试和 macOS 构建通过；未实际修改系统源，也未验证管理员授权、同步或窗口操作。

2026-11-08 MacPorts 安装队列补充：统一页面可从本地目录搜索结果加入最多 100 个不同端口，跨 MacPorts 标签显示队列、移除和清空。确认后复核已安装清单，并以一次 macOS 管理员授权运行 `port install <端口...>`；任务结束后重新读取清单，按实际已安装名称移出队列，对仍未出现的端口报告部分完成。端口名逐个校验并独立 shell 转义；一次失败可能已安装部分端口。24 个统一入口测试和 macOS 构建通过；实际授权、安装和队列界面尚未验收。

2026-11-08 App Store 公开目录搜索补充：统一包管理页新增 macOS App Store 搜索标签，复用原 Swift 入口的 `https://itunes.apple.com/search`、`entity=macSoftware`、`media=software` 和美国区目录参数，在后台通过 HTTPS 请求最多 40 条结果，解析应用 ID、名称、版本及开发者。查询限制 1–100 字符，网络请求限制连接与总时间、响应大小和重定向协议。依据 [Apple iTunes Search API 文档](https://developer.apple.com/library/archive/documentation/AudioVideo/Conceptual/iTuneSearchAPI/)；本机只读请求返回结果，25 个 Rust 测试与 macOS 构建通过。后续实测发现接口混入 `kind=software` 的跨设备应用，为匹配 `mas` 对 iOS/iPadOS 应用的限制，统一入口只保留 `kind=mac-software` 的结果。

2026-11-08 App Store 已安装清单补充：统一包管理页可在安装了 `mas` 的 macOS 系统上后台运行 `mas list` 和 `mas outdated`，按应用 ID 关联并展示已安装版本与可更新标记；更新查询失败时仍显示已安装清单与独立错误。`mas` 的运行时检测覆盖 Homebrew、MacPorts 与 PATH 位置，读取输出限制为 4 MB，单条命令最多等待 60 秒。命令行为依据 [mas 官方说明](https://github.com/mas-cli/mas/blob/main/README.md)。本机未安装 `mas`，因此仅能以解析测试和 macOS 编译验证，真实清单及窗口操作尚未验收。

2026-11-08 App Store 单项操作补充：已安装清单中的更新和卸载按钮会显示应用名称及数字 ID 的确认窗口。后台执行前重新读取 `mas` 清单并复核 ID 存在；更新还要求该应用仍标记为待更新。macOS 管理员授权只接收已校验的数字 ID，操作完成后刷新 App Store 清单与应用列表。依据 [mas 官方命令说明](https://github.com/mas-cli/mas/blob/main/README.md) 的 `update`、`uninstall` 和 root 权限要求；本机未安装 `mas`，27 个 Rust 测试和 macOS 构建通过，尚未实际更新、卸载或验证授权窗口。

2026-11-08 App Store 安装补充：搜索结果依据美国区接口的 `formattedPrice` 或 `trackPrice` 显示“免费获取”或“安装已购应用”。免费项调用 `mas get <数字 ID>`，其他项调用 `mas install <数字 ID>`；后者不会购买新应用，若账户未拥有则由 `mas` 报错。执行前复核应用未在 `mas list` 中，弹窗说明管理员和 App Store 账户授权，结束后刷新清单与应用列表。`mas` 对 iOS/iPadOS 应用不提供支持，目录过滤依据 [mas 官方限制](https://github.com/mas-cli/mas/blob/main/README.md)。27 个 Rust 测试与 macOS 构建通过；本机未安装 `mas`，实际获取、安装和授权窗口尚未验收。

2026-11-08 Linux 包目录搜索补充：统一包管理页新增搜索标签，根据本机包数据库选择 APT 的 `apt-cache search --names-only`、DNF 的 `dnf -C search` 或 Pacman 的 `pacman -Ss`，以独立参数传递 1–64 字符查询，最多展示 200 条结果。DNF 使用本地缓存，不触发元数据联网刷新；若 RPM 系统没有 DNF，会报告目录工具不可用，尚未接入 Zypper。命令语义依据 [Debian apt-cache 手册](https://manpages.debian.org/bookworm/apt/apt-cache.8.en.html)、[DNF 命令手册](https://dnf.readthedocs.io/en/stable/command_ref.html) 和 [Arch Pacman 手册](https://man.archlinux.org/man/pacman.8)。29 个 Rust 测试和 macOS 构建通过；本机无 Linux 目标或设备，目录实时查询和窗口操作尚未验证。

2026-11-08 Linux 包操作补充：统一包管理页的搜索结果可安装、已安装项可卸载；APT/DNF 支持单项升级，Pacman 使用整机 `-Syu` 升级，避免单包升级导致部分升级。操作先检查当前包数据库和名称，再显示依赖及文件可能变更的确认窗口；后台通过 `pkexec` 管理员授权分别调用 `apt-get`、`dnf` 或 `pacman`，直接传递结构化参数，不经 shell。命令输出每路限 2 MiB，事务等待包管理器自行结束，避免固定超时中断安装；结束后重新查询包数据库，APT 多架构后缀和 DNF 架构后缀会归并核对。参数依据 [Debian apt-get 手册](https://manpages.debian.org/testing/apt/apt-get.8.en.html)、[DNF 命令手册](https://dnf.readthedocs.io/en/stable/command_ref.html) 与 [Arch Pacman 手册](https://man.archlinux.org/man/pacman.8)。Rust 单元测试和 macOS 编译覆盖命令规划与模拟授权程序传参；本机没有 Linux 目标，真实授权、包事务、数据库核对和窗口交互待 Linux 验收。

2026-11-08 进程操作迁移：监控页的前 30 个高 CPU 进程增加确认后的终止按钮，仅当前用户的进程可点击。快照保存 PID、名称及启动时间，后台执行前重新读取进程表，拒绝 PID 0/1、本程序及非当前用户进程，并检查名称和启动时间未变化。macOS/Linux 发送 TERM，Windows 使用系统终止调用，因此确认文案提示“强制停止”。成功后刷新快照；不会等待进程退出或自动升级为强制停止。实现依据 [sysinfo 0.40.1 Process API](https://docs.rs/sysinfo/0.40.1/sysinfo/struct.Process.html)。本机单元测试启动并终止了临时 `sleep` 子进程；37 个 Rust 测试通过，Windows/Linux 行为和窗口交互仍待验收。

2026-11-08 macOS 统一入口本机发行预览：`cargo build --release --locked -p app-unified -j 6` 在本机成功，二进制为 x86_64 Mach-O，`otool -L` 仅列出系统框架与 `/usr/lib` 库。运行 `scripts/package_unified_macos.sh` 将二进制、原工程图标、`LICENSES/` 与实际 Cargo 依赖许可证清单装入 `dist/OSXUtility-Unified.app`，使用独立包标识 `com.yumore.osxutility.unified`、预览版显示名和本机临时签名；plist、图标、签名验证通过。该包尚未做窗口启动与功能验收，也未公证。162 个活跃第三方 crate 中，28 个 crate 发布包未附带独立许可证文件，清单记录于包内 `Contents/Resources/Licenses/crates/missing-license-files.txt`；在补齐上游许可证文本并审查声明前，仅供本机预览，不对外分发。产物目录 `dist/` 为生成文件，不纳入 Git；脚本及本文档纳入 Git。Windows/Linux 编译与打包仍待目标系统验证。

2026-11-08 空目录废纸篓操作迁移：Cleanup 页对每个扫描出的空目录提供独立操作与确认窗口，在后台执行前再次检查原扫描根目录、子目录层级、符号链接、解析后的目标与当前目录内容；已变成非空或路径发生变化时拒绝。操作调用 [trash 5.3.0](https://github.com/ArturKovacs/trash) 的平台废纸篓接口，成功后重新扫描；上游 MIT 许可证来自发布包 `LICENSE.txt`，原文保存在 `LICENSES/third-party/trash-rs-MIT.txt`，未修改上游源码。38 个 Rust 测试与 macOS 开发版二进制构建通过，包含重检失败路径；锁屏状态下未验收实际窗口操作及系统废纸篓行为。该库文档提示 Linux 默认实现的挂载点查询存在并发风险，后续 Linux 实机验收需单独检查。大文件和重复文件仍保持只读，扫描结果上限外的目录未提供操作。依赖加入后需重新构建本机发行预览包，前一版预览包不含本次功能。

2026-11-08 大文件废纸篓操作迁移：Cleanup 页对每个扫描出的文件显示移入废纸篓按钮与独立确认窗口。执行前复核扫描根目录和子路径、普通文件类型、符号链接与最终解析路径，并要求当前大小及修改时间与扫描快照一致；缺少修改时间时禁用操作。成功后重新扫描。底层复用已记录的 `trash 5.3.0`，不修改其源码。39 个 Rust 测试和 macOS 开发版构建通过。文件系统仍可能在最后一次复核与平台移动操作之间被其他进程改动；这是路径式废纸篓 API 的剩余竞态，实际操作前应确保目标文件未被其他程序持续修改。重复文件页仍只读；本机锁屏，窗口操作与系统废纸篓行为尚未实测。

2026-11-08 重复文件清理迁移：重复组按路径排序并始终保留第一份，其他副本可单独确认后移入系统废纸篓。后台重新校验保留份和待移动份均在原扫描根目录内、仍为普通文件、路径没有符号链接或重定向、大小未变且完整 SHA-256 与扫描结果一致；成功后重新扫描，不会一次操作整个组。哈希复核限制每份文件 30 秒，超时拒绝操作。39 个 Rust 测试及 macOS 开发版构建通过；多进程并发改写在最终复核与移动之间仍存在路径式 API 的竞态，锁屏状态下尚未验收实际窗口操作和系统废纸篓行为。

2026-11-08 发行包字体声明补充：许可证收集脚本保留上游包内 `fonts/` 的相对路径，额外收集 `epaint_default_fonts 0.33.3` 的 Hack、OFL、UFL 与 emoji 字体声明。仅有字体声明不等于该 crate 的 MIT/Apache 许可证，因此它仍列在缺失清单。临时目录实测收集到 4 份字体文本，活跃 Cargo 依赖中仍有 28 个发布包缺少 crate 级许可证文件；对外分发限制不变。

2026-11-08 发行预览包重建：空目录、大文件与重复文件废纸篓功能提交后，重新运行 `cargo build --release --locked -p app-unified -j 6` 并生成本机 `dist/OSXUtility-Unified.app`。二进制与包内可执行文件均为 x86_64 Mach-O，UUID 同为 `786C3B58-D8C0-33E8-AD93-20E053C4F024`；包内 Info.plist 校验、最终路径临时签名验证通过，许可证清单记录 163 个活跃第三方 crate，其中 28 个仍缺少 crate 级许可证文件。该包约 9.8 MiB，仅供本机预览；锁屏状态下未启动窗口，Windows/Linux 构建、实机运行和分发准备尚未完成。

2026-11-08 egui 许可证补齐：核对 [egui 0.33.3 上游提交](https://github.com/emilk/egui/releases/tag/0.33.3) `44cdd653e2317d300fb8a6c9c36b03f23991e803`，从该提交保存共享 `LICENSE-MIT` 到 `LICENSES/third-party/egui-0.33.3-MIT.txt`（SHA-256 `95ca92f5f8ea5231f1580b3a2a799e8260af3114b900e1def5355a7f44bcf60c`）。打包脚本仅对八个名称及版本均匹配的 egui 系列 crate 复制该文本；`epaint_default_fonts` 同时保留独立字体声明。临时目录测试验证八份复制内容及四份字体文本。重新生成并验证最终路径的本机预览包后，缺少 crate 级许可证文件的依赖数降至 20；仍不可对外分发。

2026-11-08 截图基础迁移：按原 `OSXSnapCaptureService` 的显示器列举与整屏捕获流程，在 Rust 统一页面接入 [xcap 0.9.8](https://github.com/nashaofu/xcap/tree/v0.9.8)；它按运行平台调用截图接口，库本身声明 Linux X11、Wayland、macOS 和 Windows，但 Wayland 捕获存在特殊场景限制。捕获在后台执行，预览缩放至 1600×900 以内，原始像素限制为 3500 万；保存以 [image 0.25.10](https://github.com/image-rs/image) PNG 编码写入新文件，不覆盖已有文件。macOS 后台列举只使用 CoreGraphics 名称，避免 xcap 友好名称方法中的主线程 AppKit 调用；导航在低窗口高度下可滚动。xcap 的 Apache-2.0 许可证原文来自发布包，保存在 `LICENSES/third-party/xcap-0.9.8-Apache-2.0.txt`，上游源码未修改。40 个 Rust 测试与 macOS 开发版构建通过，包含 PNG 编码及禁止覆盖；尚未实现 Swift 版的排除本应用窗口、区域选择、绘图、剪贴板、OCR 与置顶。本机锁屏，采集权限和实际画面尚未验收。新增依赖后需重新构建发行预览包。

2026-11-08 截图区域选择补充：预览支持拖拽显示区域并持续展示选框，可恢复全图。区域以预览归一化坐标保留，保存时映射到原始像素、校验边界并按像素行截取后编码 PNG，不因预览缩放降低输出分辨率。拖拽中禁用显示器切换，重新截图时清除旧区域；不会覆盖既有文件。41 个 Rust 测试与 macOS 开发版构建通过，包含 4×4 测试图裁成 2×2 且首像素正确、无效坐标拒绝；锁屏状态下未验收窗口拖拽与实际截图。

2026-11-08 截图版发行预览包重建：`cargo build --release --locked -p app-unified -j 6` 成功，最终 `dist/OSXUtility-Unified.app` 中 x86_64 可执行文件与本次 Release 二进制 UUID 均为 `666CD413-542A-3322-B68B-35F8840AB633`，最终路径的临时签名、Info.plist 包标识校验通过。新增截图依赖后，35 个活跃 Cargo 包仍未在发布包内附带 crate 级许可证文件，详情在包内 `Contents/Resources/Licenses/crates/missing-license-files.txt`；产物仍仅供本机预览，不对外分发。锁屏状态下未运行图形界面，Windows/Linux 编译和运行也尚未验收。

2026-11-08 截图剪贴板迁移：Rust 页面可在后台从系统剪贴板加载图片，并将完整图片或当前裁剪区域复制到剪贴板。复制与 PNG 保存共用像素区域计算，保持原始像素分辨率；载入成功后重置前一个选区，失败时保留原图。使用工作区已锁定的 [arboard 3.7.0](https://docs.rs/arboard/3.7.0/arboard/)；其 macOS 读取实现请求 TIFF 图片表示，第三方应用剪贴板格式兼容性仍需实际运行验证。41 个 Rust 单元测试与 macOS 开发版构建通过，锁屏状态下未验收剪贴板系统交互。此次修改尚未重建发行预览包。

2026-11-08 截图标注迁移：Material 工具栏提供选择、画笔、矩形、椭圆、直线与箭头，支持八种颜色、三档笔宽、最多 50 步撤销/重做和清除标注。预览按原图归一化坐标绘制；PNG 保存和剪贴板复制会将标注按原始像素渲染，并正确映射到裁剪区域，处理在后台线程执行。42 个 Rust 测试通过，其中包含裁剪偏移下标注像素映射；随后预览裁剪边界的小改动通过 macOS 开发版构建。未验收图形界面，系统剪贴板、手绘操作和多平台结果尚未实机验证。发行预览包尚未更新。

2026-11-08 截图置顶预览迁移：Pin 操作在后台按当前区域及标注生成有尺寸上限的预览，并通过 egui 原生即时视口打开可缩放、置顶窗口；关闭子窗口后释放预览纹理。egui 的多视口和置顶属性按当前窗口平台由 eframe 运行时实现，开发版构建通过，未启动 GUI 验收各平台的置顶行为。

2026-11-08 截图 OCR 迁移：识别按钮在后台生成仅进程运行期间存在的私有 PNG 临时文件，运行时探测 PATH 和各平台常见安装位置的 `tesseract`，读取其语言清单并优先选用 `chi_sim+eng`，缺少其一时回退到可用的简体中文、英文或首个语言包。识别文本显示在页面并复制到系统剪贴板。Tesseract 引擎及语言数据由用户自行安装，未打包；引擎版本因本机安装而定，代码不下载或修改上游文件。上游项目及 `tessdata_fast` 模型均标注 Apache-2.0，记录见 ThirdPartyNotices。`tempfile 3.27.0` 用于私有临时文件，MIT OR Apache-2.0，许可证由 Cargo 包收集器随 crate 许可证处理。macOS `cargo build --offline -p app-unified -j 6` 通过；本机未安装 Tesseract，故识别、GUI、剪贴板及 Windows/Linux 行为未验证，发行预览包尚未重建。

2026-11-08 归档进度和取消迁移：ZIP、TAR、TAR.GZ 解压及 ZIP、TAR.GZ 创建均在后台报告当前条目和已处理字节比例，界面每 100 毫秒刷新并提供取消按钮。文件读入器和输入复核扫描都会检查取消标记；取消压缩会关闭并删除不完整归档，取消解压会停止处理并提示输出目录可能含有部分结果。已有 100 GiB、100,000 项、路径与符号链接限制保持生效。macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未运行测试，也未实际操作 GUI 验证长任务进度、取消响应或 Windows/Linux 行为。7z/RAR 等其他格式和默认处理程序仍未迁入。

2026-11-08 Windows 启动项 UI 接线：统一 Material 页复用 `app-platform-windows::WindowsKuduStartup`，显示 Run 注册表、用户/公共启动目录和登录计划任务扫描、过滤、风险提示、Windows 启动事件日志摘要，以及确认后的启用、禁用和移除。操作继续调用既有 provider 的目标重检和禁用恢复记录；公共启动目录保持只读。macOS 开发版构建通过，但本机非 Windows，Windows 条件编译路径、实际注册表/计划任务、管理员权限与窗口交互未验证；macOS/Linux 启动项适配仍待迁移。

2026-11-08 Linux XDG autostart 迁移：统一 Material 启动项页读取用户配置目录和 `XDG_CONFIG_DIRS` 中的 `.desktop` 文件，展示名称、Exec、TryExec 和启用状态；限制最多 64 个系统配置目录、20,000 项及 64 MiB 总读取量、单文件 1 MB，拒绝符号链接。`Hidden` 全局标记始终生效，`X-GNOME-Autostart-enabled` 仅在 `XDG_CURRENT_DESKTOP` 表明 GNOME 会话时参与状态判断。用户项启停以同目录原子替换；系统项保持只读，禁用用用户目录 `Hidden=true` 覆盖，恢复时删除纯隐藏覆盖或为原本禁用的系统项写入显式启用覆盖；删除仅允许将用户自有项移入系统废纸篓，操作前复核扫描指纹。macOS `cargo build --locked --offline -p app-unified -j 6` 通过，覆盖共享 Rust/Linux 分支的编译但不等同 Linux 目标编译或运行；本机缺少 Linux Rust target，XDG 目录、桌面环境语义和废纸篓操作尚未实机验证。

2026-11-08 macOS 启动项迁移：Material 页扫描用户 `~/Library/LaunchAgents`、系统 `/Library/LaunchAgents` 和 `/Library/LaunchDaemons` 的 `.plist` 及 `.plist.disabled` 文件，通过系统 `plutil` 读取 XML/二进制 plist；后台呈现 Label、ProgramArguments、来源、启用和目标缺失状态。用户与系统项启停先复核 SHA-256，再调用 `launchctl` 并将 plist 改名；系统目录操作经 macOS 管理员授权，授权命令再次检查普通文件、目标路径和指纹，失败时尝试回滚。用户项删除走系统废纸篓；系统项确认后仅移入当前用户所有、权限为 0700 的 `~/.Trash` 并恢复文件所有权，拒绝多硬链接文件。自有应用登录启动使用受控的用户 LaunchAgent plist，只有从预览 `.app` bundle 启动时可注册；旧路径可在用户确认后更新。其他应用的 ServiceManagement Login Items 仍由系统设置管理，运行时状态和注册 API 与原 Swift `SMAppService.mainApp` 不同。macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未执行 launchctl/授权操作，窗口交互、启动时注册和系统项变更尚未实机验收。

2026-11-08 自动化规则与操作历史迁移：统一入口新增 Material Automation 页，迁移 warning/critical/emergency 内存使用阈值、持续时间、压力告警历史、24 小时内存与高占用进程历史。采样跟随 Monitoring 的 5 秒刷新设置，在应用运行期间生效；状态按平台写入用户配置目录，以临时文件原子替换，保留最近 100 条告警与 200 条操作。Windows/Linux 自动 purge 被禁用；macOS purge 默认关闭，用户需先确认启用，触发时再请求系统管理员授权，并在成功后沿用 5 分钟冷却。ClamAV 扫描、进程结束、三平台启动项变更及大文件/重复项/空目录移入废纸篓会写入执行记录。`cargo fmt -p app-unified`、`git diff --check` 和 macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未运行 purge、启动项或废纸篓操作、测试、其他平台构建或 UI 实机验收。自动化历史采用 sysinfo 的 swap 使用量增长估算紧急压力，区别于原 Swift 侧系统采集到的精确 swap-out 速率。

2026-11-08 ClamAV 计划扫描迁移：安全页可配置关闭、每日或每周计划和文件/目录目标，设置保存在现有自动化状态中。仅当 OSXUtility 正在运行、扫描已到期、目标已填写且检测到 `clamscan` 时启动；与官方/社区签名更新、其他扫描和隔离操作互斥。完成、失败或任务异常退出都会记录计划运行时间及自动化历史，避免失败后每帧重试。该实现只计划运行 ClamAV，不等同于原 BeagleX 的综合安全调度；应用关闭期间不运行，尚无系统计划任务/后台守护。`cargo fmt -p app-unified`、`git diff --check` 和 macOS `cargo build --locked --offline -p app-unified -j 6` 通过；未实际启动计划扫描、测试、Windows/Linux 构建或 UI 实机验收。

2026-11-08 BeagleX 路径标记扫描迁移：macOS Security 页接入原 21 个恶意软件家族路径标记，只遍历当前用户 LaunchAgents、系统 LaunchAgents/LaunchDaemons、`/tmp` 和 Downloads；只读匹配路径，不读取文件内容、不自动隔离。为限制资源使用，扫描循环设置 10 秒限时、50,000 个条目上限，最多深入 5 层并展示 500 个匹配；隐藏项、符号链接和应用包不深入，达到上限会提示结果不完整。匹配按“可能特征”显示，不能证明文件感染。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过；未实际运行扫描、测试或 UI，BeagleX 其余扫描器与统一综合流程仍未完成。

2026-11-08 Hosts 完整性检查迁移：Hosts 页新增手动完整性扫描，检查托管区块标记是否唯一且顺序有效，并以 SHA-256 比较从起始标记到结束标记的完整文本。macOS Rust 指纹尚不存在时读取旧 Swift app preference 以保留迁移前基线；Rust 更新成功后在当前用户配置目录原子保存新基线，Linux 使用 XDG 配置目录。无托管区块、标记无效、缺少指纹、匹配及内容变化分开显示；应用成功更新后自动复查并记入自动化历史。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过；未读取或修改真实 Hosts 文件、测试、Windows/Linux 构建或 UI 实机验收。

2026-11-08 BeagleX 进程可见性交叉检查迁移：macOS Security 页比较 `proc_listallpids` 与 `/bin/ps -A -o pid=` 三次快照，只在同一 PID 每次均出现在一侧而未出现在另一侧时列为复核信号；显示可读取的进程路径，不结束进程或改动系统状态。限制每份进程清单最多 250,000 个 PID，结果最多显示 200 条；清单 API 不可用时显示错误，不报告“干净”。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过；未实际运行扫描、测试或 UI，Windows/Linux 和进程竞态行为未实测，BeagleX 复合扫描仍未迁移。

2026-11-08 BeagleX 网络进程签名审计迁移：macOS Security 页通过 `lsof` 枚举已建立 TCP 连接的进程，跳过 `/System/`、`/usr/`、`/sbin/`、`/bin/` 下的系统可执行文件，并调用 `codesign -v` 检查其他进程路径。未签名、无法验证或验证超时的项目作为人工复核信号；不结束进程、不隔离文件、不改变网络状态。扫描最长 30 秒，单命令 3 秒，输出流各限制 2 MiB，最多检查 100 个签名并显示 100 条结果；达到限制、跳过项、命令失败和线程异常均会提示并写入自动化历史。`cargo fmt -p app-unified`、`git diff --check`、macOS `cargo build --release --locked --offline -p app-unified -j 6` 及 `.app` 打包和本机代码签名校验通过，该批次包位于 `dist/OSXUtility-Unified-Release-2026-11-08-v2.app`。打包提示 35 个依赖缺少许可证文件，按脚本标记为本地预览包，不可再分发。未实际运行扫描、测试或 UI，Windows/Linux 不提供该 macOS 专用检查，BeagleX 综合调度与权限/Machunt 审计仍待迁移。

2026-11-08 BeagleX 敏感权限审计迁移：macOS Security 页以 SQLite 只读模式读取当前用户 TCC 数据库，兼容 `auth_value = 2` 与旧版 `allowed = 1` 授权字段，聚合 Full Disk Access、麦克风、摄像头、屏幕录制和辅助功能授权。对持有至少两类敏感权限的 bundle ID 使用 Spotlight 定位 `.app` 并运行 `codesign -v`；未签名/无法验证应用和无法定位的应用显示为复核项。数据库读取失败时明确提示 Full Disk Access 或 schema 错误。单命令 3 秒、扫描 30 秒、命令输出 2 MiB，诊断文本限制为 512 字符，最多审查 500 个应用并显示 200 项；结果写入自动化历史，与其他安全操作互斥。`cargo fmt -p app-unified`、`git diff --check`、macOS release 构建及 `.app` 打包和本机代码签名校验通过，最新包位于 `dist/OSXUtility-Unified-Release-2026-11-08-v6.app`。许可证收集提示 35 个依赖缺少许可证文件，包仅供本地预览。未实际读取 TCC 数据库、运行权限审计、测试或 UI；Machunt、BeagleX 综合调度、Windows Defender 操作和跨平台验证仍未完成。

2026-11-08 Machunt v2.0.0 Rust 接线：Security 页在后台调用上游 [mobinert/machunt](https://github.com/mobinert/machunt) 的 MIT 许可扫描器；保留本地 `machunt.sh` 和 `Machunt-LICENSE.txt` 原文，不修改上游脚本，以 `--json --redact --no-desktop --app-integration` 模式执行。该模式不请求管理员提权、不触发 Apple Events、不保存基线或桌面报告。扫描器在私有临时目录中运行，180 秒后终止其进程组，摘要限制 2 MiB；Material 页面保留旧集成的服务、启动项、进程、Hosts/DNS、驱动分类，最多显示 300 条并说明其他模块未列出及未提权的可见性限制。macOS `.app` 打包脚本将原脚本和许可证一并放入应用包；本机逐字节核对两份资源与源文件一致。`cargo fmt -p app-unified`、`git diff --check`、macOS release 构建、`.app` 打包及本机签名校验通过，包位于 `dist/OSXUtility-Unified-Release-2026-11-08-v7.app`。许可证收集提示 35 个 Cargo 依赖缺少许可证文件，包仅供本地预览。未运行 Machunt 审计、测试或 UI；Machunt 仍是第三方 Bash 资源，BeagleX 综合扫描/调度和 Windows Defender 操作仍待迁移。

2026-11-08 BeagleX 启动项签名审计迁移：Security 页复用专用受限 Rust macOS 启动项清单，检查 LaunchAgents/LaunchDaemons 是否缺少可执行入口、目标是否缺失，以及目标是否通过 `codesign -v` 验证；只读检查，不启停或删除启动项。清单最多读取 500 个 plist 候选（含禁用项）、16 MiB，总扫描预算 30 秒，单次 `plutil` 最多 3 秒；对活动项最多检查 100 个签名、单次签名验证最多 3 秒，最多显示 200 条发现及 100 条警告。解析失败的 plist 会作为跳过/警告，不误报为缺少可执行入口。`MacStartupItem` 保留独立可执行路径。初版 release 包 v9 位于 `dist/OSXUtility-Unified-Release-2026-11-08-v9.app`；后续综合审计接入受限清单，当前 release 以综合审计记录的 v12 为准。该安全审计未运行，测试和 UI 也未验收。


2026-11-08 BeagleX 综合安全审计与计划迁移：macOS Material Security 页串行汇总已迁移的 ClamAV（LaunchAgents/LaunchDaemons 与 `/tmp`）、受限启动项签名、网络进程签名、敏感权限、已知路径标记、进程可见性、Hosts 指纹和 MIT Machunt 检查；每项显示完成、部分、不可用、跳过或失败及原因，按严重度合并并最多显示 300 条。整个流程只读，不会自动隔离或改动系统设置。ClamAV 多目标操作单进程、10 分钟上限、不跟随文件/目录符号链接、输出流各 2 MiB 上限；复合流程 15 分钟预算到期后不启动后续检查，已开始的检查遵守各自上限，汇总最多 1,000 项。启动项清单单独限 500 个候选 plist、16 MiB、30 秒和每次 `plutil` 3 秒；启动项审计警告最多保留 100 条并用省略标记说明截断。BeagleX 独立关闭/每日/每周计划只在 app 运行时执行；首次加载 Rust 自动化状态时从 `com.yumore.OSXUtility` UserDefaults 导入旧 `BeagleX.scanSchedule` 和 `BeagleX.lastScheduledScan`，与单目标 ClamAV 计划分别保存。macOS `cargo fmt -p app-unified`、`git diff --check`、`cargo check --locked --offline -p app-unified -j 6` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过；最新 release app 位于 `dist/OSXUtility-Unified-Release-2026-11-08-v14.app`，Info.plist 与本机 ad-hoc code signature 校验通过。许可证收集提示 35 个 Cargo 依赖缺少许可证文件，该包仅供本地预览。未运行综合审计、测试或 UI。Windows Defender 操作已开始迁移；Windows/Linux 构建与 UI 验收仍待进行。

2026-11-08 Windows Defender 操作迁移：统一 Material Security 页复用已有 `WindowsDefenderScanner` 和 `WindowsDefenderManagement` Rust provider，接入默认/快速/完整/自定义目录扫描、启动扇区和处置选项、CPU 限制、超时、签名来源、单独更新签名及取消；另外接入 12 类 MpCmdRun 查询/管理命令。扫描和命令后台运行、结果输出限 UI 展示 12,000 字符并写入自动化历史，Defender 操作与其他安全扫描互斥。隔离恢复、定义移除、诊断收集和启用防护等写入或收集命令沿用 provider 参数校验，并要求界面勾选授权和输入 `DEFENDER-MANAGE` 短语。本机 `cargo fmt -p app-unified`、`git diff --check`、`cargo check --locked --offline -p app-unified -j 6` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过；release app 为 `dist/OSXUtility-Unified-Release-2026-11-08-v14.app`，Info.plist 与本机 ad-hoc code signature 校验通过。许可证收集提示 35 个依赖缺少许可证文件，该包仅供本地预览。本机只有 macOS Rust target，Windows 条件编译、MpCmdRun、管理员授权和 UI 未验证，也未执行 Defender 命令或测试。

2026-11-08 Windows YARA-X 安全页迁移：统一 Material Security 页复用 `WindowsYaraScanner` 与 `WindowsYaraMaintainer`，支持当前用户目录或自定义目录扫描、取消、内置 YARA-X 引擎状态检查和 [ReversingLabs 规则库](https://github.com/reversinglabs/reversinglabs-yara-rules) 更新；更新按上游 `develop` 分支的提交 SHA 下载并记录该提交，没有修改上游规则源。扫描结果最多保留 500 条供界面显示、界面最多展示 300 条，匹配只作人工复核信号，不自动隔离/删除，并写入自动化历史；YARA-X 操作与 Defender、ClamAV 及 macOS 安全扫描互斥。规则更新由 provider 读取上游提交、通过 HTTPS 下载归档，在固定 Rust worker 编译并复核归档 SHA-256、编译产物 SHA-256、ReversingLabs MIT 许可证及引擎版本后，才将版本目录和活动版本指针切换；中断不会覆盖现有有效版本。本机 `cargo fmt -p app-unified`、`git diff --check`、`cargo check --locked --offline -p app-unified -j 6` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过；release app 位于 `dist/OSXUtility-Unified-Release-2026-11-08-v16.app`，Info.plist 与本机 ad-hoc code signature 校验通过。打包仍提示 35 个依赖缺少许可证文件，包仅供本地预览。本机只有 macOS Rust target，Windows 分支、网络更新、规则编译/激活、扫描和 GUI 未验证；未执行 YARA 操作或测试。

2026-11-08 Windows 安全定义全量更新：Security 页复用 `WindowsDefinitionUpdater`，按 ClamAV 运行时、YARA-X 引擎、YARA-X 规则、ClamAV 病毒库、Defender 安全智能顺序更新，逐步显示状态、版本、错误与输出，支持取消当前步骤；仅 ClamAV 运行时更新未成功时沿用核心流程停止后续步骤，其它失败结果保留并继续。Defender 更新可单独跳过、选择 Default/UNC/MMPC 来源及可选 UNC 路径；跳过设置只作用于 Defender。provider 在任何更新开始前检查 Windows 管理员权限，并且全量更新与扫描、规则维护和其他安全操作互斥，完成结果写入自动化历史。本机 `cargo fmt -p app-unified`、`git diff --check`、`cargo check --locked --offline -p app-unified -j 6` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过；release app 为 `dist/OSXUtility-Unified-Release-2026-11-08-v18.app`，Info.plist 与本机 ad-hoc code signature 校验通过。35 个 Cargo 依赖缺少许可证文件，该包仅供本地预览。只有 macOS target；Windows provider/管理员拒绝路径、各来源联网、取消时序、Windows UI 均未验证，未执行更新或测试。

2026-11-12 Rust 下载系统通知迁移：Downloads 任务进入完成或失败状态时，Rust 统一入口通过 notify-rust 4.19.0 发送 macOS、Windows、Linux 桌面通知；同一刷新周期合并为完成/失败数量摘要，不包含文件名和错误详情。通知由单个后台 worker 发送，待发队列最多 4 条，系统通知不可用时不影响下载状态或界面。aria2 任务每秒在应用全局轮询中刷新，离开 Downloads 页面后仍能检测状态变化。上游提交 `67a27808c2a6bd0e972529dc8ea162b271639c3f`、MIT/Apache-2.0 许可文本和依赖记录已加入 `LICENSES/`。Windows 通知现通过 Rust 创建带 `com.yumore.OSXUtility.Unified` AUMID 的当前用户开始菜单快捷方式；同名路径仅在目标确认为本程序且本身为单链接普通文件时更新，重解析点、硬链接和其他程序均拒绝处理。创建发布使用随机临时文件，不覆盖并发出现的目标。`cargo fmt --manifest-path Cargo.toml -p app-unified`、macOS 锁定依赖离线检查与 `git diff --check` 通过；未运行测试、桌面通知或 UI 验收，Windows/Linux 目标构建与实际运行未验证，当前主机没有 Windows Rust 标准库目标。

2026-11-13 macOS 菜单栏登录代理迁移：Rust 主程序包内加入隐藏的 `LSUIElement` helper，独立使用 winit 主线程事件循环与 tray-icon，登录后继续读取共享 JSON 偏好，每两秒只采样 CPU、内存、磁盘和网络，不枚举进程；菜单支持打开主程序及退出并移除本 Rust 登录项。Monitoring 页显示登录项状态，可添加或移除；保存的菜单栏偏好启用时，Rust 主程序启动后会确保用户 LaunchAgent 已注册。首次启动仅在标签、完整 helper 路径和旧 helper bundle ID 均匹配时，停止并删除旧 Swift 本地 LaunchAgent plist；不删除旧 helper 文件。无法识别或不安全的旧 plist 会保留并记录错误，但不会阻断 Rust 登录项的安装、状态检查或移除。Rust LaunchAgent 文件限 64 KiB、单链接普通文件、当前用户所有，写入权限 0600；拒绝符号链接、不安全目录和不匹配的现有 plist，采用同目录临时文件原子发布，launchctl 命令最多等待 5 秒。macOS 打包脚本将同一 Rust 可执行文件放入嵌套 helper bundle，设置 accessory 激活策略，并先签名 helper 再签名主 app。旧 `SMAppService.loginItem` 注册状态及 GPU、温度、风扇采集仍未迁移。`cargo fmt -p app-unified`、`cargo check --locked --offline -p app-unified -j 6`、`bash -n scripts/package_unified_macos.sh` 和 `git diff --check` 通过；release `.app` 打包、两个 plist 校验及 ad-hoc 签名校验通过，未实际安装登录项或运行菜单栏 helper/UI。

发布验证补充（2026-11-13）：`cargo build --release --locked --offline -p app-unified -j 6` 成功，生成 x86_64 macOS Mach-O release 二进制；补齐本机锁定依赖源码缓存后，`scripts/package_unified_macos.sh` 成功生成 `dist/OSXUtility-Unified-Release-2026-11-13.app`，两个 Info.plist 检查和主 app 签名验证通过。许可收集列出 45 个 Cargo 包缺少本地许可文件，产物明确标注为仅限本地预览、不可分发。未更改 Cargo.lock。

2026-11-13 macOS ServiceManagement 登录项迁移：统一 Rust 主 app 启动时检查 `SMAppService` 类是否存在，仅在 macOS 13 及以上可用时调用 `SMAppService.loginItemServiceWithIdentifier` 并移除旧菜单栏 helper 注册；NotRegistered/NotFound 状态不执行注销。嵌套 Rust helper 保留旧 helper Bundle ID，以便 ServiceManagement 对照主 app 内的 LoginItems bundle。使用 objc2 0.6.5、objc2-foundation 0.3.2（MIT）和 objc2-service-management 0.3.2（Zlib/Apache-2.0/MIT），未修改上游。`cargo fmt`、锁定离线 `cargo check`、release 构建和 `.app` plist/签名校验通过；新包 `dist/OSXUtility-Unified-Release-2026-11-13-v2.app` 标记 46 个依赖缺本地许可文件、仅供本地预览。未在运行中的用户登录项上执行注销，也未进行 UI 验收。

2026-11-13 macOS GPU/温度/风扇监控迁移：Rust 监控 worker 通过 IOKit 枚举 `IOAccelerator`，读取 `PerformanceStatistics` 中 `GPU Activity(%)`/核心或设备利用率、温度及风扇转速键；多加速器取每项最大值，非数值或驱动未提供的数据保持缺省。统一 Material Monitoring 页和 Rust 菜单栏均显示这三项，可按用户偏好开关，当前设备无传感器时展示 `--`；helper 只在对应指标启用时读取 IOKit。新增 `objc2-io-kit` 与 `objc2-core-foundation` 0.3.2，来源 `https://github.com/madsmtm/objc2`，Zlib/Apache-2.0/MIT，未修改上游。`cargo fmt`、macOS 主机锁定离线 `cargo check`、release 构建、`.app` Info.plist 和 ad-hoc 签名校验通过；包 `dist/OSXUtility-Unified-Release-2026-11-13-v4.app` 收录的 46 个 Cargo 依赖缺少本地许可文件，仅供本地预览、不可分发。GUI、实机传感器读数和非 macOS 目标未运行验收。

2026-11-13 Rust Monitoring CPU 短期历史迁移：统一 Monitoring 页将既有五秒监控快照中的有限 CPU 值和采样时刻保存在内存，最多保留最近 60 点，并以 Material 卡片折线、0/50/100% 网格和最早/最新端点呈现；不新增采样线程或持久化数据，也不混入 Automation 的 24 小时内存/进程历史。`cargo fmt`、锁定离线 macOS `cargo check`、release 构建及 `.app` 两个 Info.plist/ad-hoc 签名校验通过；包 `dist/OSXUtility-Unified-Release-2026-11-13-v5.app` 有 46 个依赖缺少本地许可文件，仅供本地预览、不可分发。未验收实际图形界面或非 macOS 目标。
