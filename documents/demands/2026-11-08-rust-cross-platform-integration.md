# 2026-11-29 Rust 跨平台整合 OSXUtility 与 AntiDefender

## 目标

在同一 Rust 界面中提供 macOS、Windows、Linux 共用的导航与功能契约；编译时只链接目标系统的适配器，运行时检查可选工具和服务。已完成迁移的旧 macOS SwiftUI 功能源会按功能退役；尚有差异的档案、自动化、安全与自更新实现继续保留供 parity 审查。Windows 正式 GUI 入口由统一版 `app-unified` 提供。

## 来源与目录

- AntiDefender 来源：本机 `~/workspace/Library/AntiDefender`，其 Git 配置指向 `https://github.com/Yumore/AntiDefender.git`。本机 `refs/heads/main` 文本为 `40576fd95d87743feaa6370464a3ad1f7fb3680d`；源目录缺少 Git object 数据库，故不能以此证明工作树与该提交完全一致。以本次导入的文件快照为准。
- `runtimes/app-core`、`app-integration`、`app-platform-windows`、`app-unified`、`app-cli` 保留 Rust 业务实现；Windows Release GUI 入口使用 `app-unified`，旧 `app-ui` 暂留作功能对照与 Android 兼容性审查；`scripts` 和 `documents` 一并迁入；`configs`、`assets`、`licenses` 和 Win11Debloat 配置及注册表资源提供编译/运行所需数据。
- 原工程的本机运行时、ClamAV/YARA 数据库、下载文件、输出报告、发行包及已编译 `.exe` 已迁入根目录。它们是本地运行/发行材料，不能当作 Rust 统一入口的跨平台资源。第三方来源、版本及许可证记录见 `LICENSES/ThirdPartyNotices.md`。原工程说明归档于 `documents/demands/2026-11-08-antidefender-source-readme.md`。

## 当前可运行切片

`runtimes/app-unified` 是跨平台 egui 入口。系统概览按编译目标识别 macOS/Windows/Linux，再通过运行环境探测 MacPorts、Homebrew、WinGet、PowerShell、APT、DNF、Pacman 和 ClamAV。应用列表在 macOS 枚举 `/Applications` 与用户应用目录，在 Linux 读取桌面入口，在 Windows 使用 AntiDefender 的注册表应用清单 provider。应用扫描在后台线程进行，界面显示加载状态；筛选和刷新共用同一 UI。安全页可对用户指定的文件或目录调用已安装的 `clamscan`，以参数而非 shell 字符串传入路径；目录递归扫描不跟随符号链接，单次扫描最多十分钟，输出每条流最多保留 2 MiB。界面使用已导入的 `app-core::clamav_scan` 解析扫描摘要与命中项，并显示超时、截断及签名库过期状态。macOS 优先使用原 Swift 程序在 `~/Library/ClamAV` 中维护的签名库，Linux 可探测 `/var/lib/clamav`。

Hosts 页沿用原 macOS 程序的固定 [fetch-github-hosts 来源](https://github.com/Licoy/fetch-github-hosts) `https://hosts.gitcdn.top/hosts.txt`，使用已导入的 Rust `app-core::hosts_update` 解析、冲突检测及托管区块规划。macOS/Linux 下载经 HTTPS、大小/超时和区块标记校验；确认后校验预览与当前文件哈希，保存私有备份，使用管理员授权原子替换文件。macOS 使用系统授权对话框并刷新 DNS；Linux 检测 `pkexec`，使用其授权并尝试 `resolvectl` 或 `systemd-resolve` 刷新 DNS，未安装授权工具时禁用写入。Windows 复用已导入的 `WindowsHostsUpdater`，写入仍要求以管理员身份运行。调用 `curl` 是 macOS/Linux 运行时工具依赖，概览和 Hosts 页会检测它是否可用。

macOS Applications 页从 appcast 的 HTTPS 源检查 Sparkle 更新，显示当前/最新版本与 HTTPS 发布链接。检查最多并行 6 个源，总时限 60 秒、最多处理 100 个应用、单源最多 15 秒和 5 MB；XML 最多 10,000 条 item，单字段最多 4 KiB。用户确认后可下载 Sparkle 签名 ZIP/DMG，校验 EdDSA 签名，再核对应用 Bundle ID、版本、代码签名和 Team ID；安装使用同卷暂存、原子替换、失败回滚及启动恢复备份。归档下载最多 1.5 GB，解包/复制总量最多 8 GB，并限制条目数量，拒绝路径穿越、符号链接及特殊文件。此路径仅支持 macOS 上通过 HTTPS 提供的 ZIP/DMG 更新；尚未实际下载或替换应用，也未在运行中验证 DMG 挂载和代码签名检查。

统一入口采用 Rust `app-material` 的 egui Material 组件；左侧导航内容左对齐；主题支持跟随系统、白天模式和黑夜模式；固定 UI 文案与导航项支持简体中文、繁體中文和英语。Windows 原 egui 入口仍使用其现有 Material 风格代码和 eframe 0.27；其页面 API 尚未升级到统一入口的 eframe 0.33，故暂未共用新主题适配层。`runtimes/materialSkin/MaterialSkin.dll` 是原 Windows 工程的 .NET 运行库，不能作为 Rust 主题依赖。macOS 的 MacPorts 页面已接入 Rust `port installed`、`port outdated` 和按名称的 `port search`，在后台读取、合并活动版本与更新状态，提供列表过滤、目录搜索和刷新。安装、卸载及随后的端口缓存清理、单项升级、过期端口全量升级、搜索结果安装队列及确认后的 `port selfupdate` 也已接入：用户先在窗口确认，再由 macOS 系统管理员授权对话框授权；后台执行结束后刷新清单。MacPorts 默认源管理可读取固定 `/opt/local/etc/macports/sources.conf`、预览替换、经系统授权备份并原子写入，随后同步 ports tree。Homebrew 页从系统 `brew` 或用户专属目录读取 Formula/Cask 已安装版本与过期清单，提供筛选、后台刷新、目录搜索、单项安装/升级/卸载、过期包批量升级及确认后的元数据更新；没有系统 Homebrew 时，用户可主动下载固定上游提交到 Application Support，Rust 会在新目录中解包、执行版本预检并以回滚方式安装，同时保留含已安装 Cask 的现有目录。私有运行时只在 macOS 按用户请求下载，不随应用打包。

统一 UI 约束：使用 egui + Material 风格，主题支持跟随系统、白天模式和黑夜模式；左侧导航文字左对齐；界面语言支持简体中文、繁体中文和英语。以上选项已接入统一 Rust 入口。Windows Kudu 注册表清理页的固定控件、分类、风险/类型标签、状态、确认及 Automation 摘要也使用这三种语言；注册表路径、候选说明和 provider 诊断保留为原始数据。

在 macOS 构建当前入口：

```sh
cargo check --manifest-path Cargo.toml -p app-unified
cargo build --manifest-path Cargo.toml -p app-unified -p finder-uninstall-extension
```

Windows Release 现在构建 `app-unified` 与 `app-cli`；统一 GUI 继续使用稳定部署名 `AntiDefender.exe`，并由 MinGW `windres` 嵌入产品图标。旧 `app-ui` 不再作为 Release GUI 编译目标，暂留源码供功能对照与尚未完成的 Android 旧数据兼容性审查。统一入口按系统编译目标接入 Windows 清理、安全、卸载、启动项、计划任务和系统维护页面；此切换在 macOS 主机无法完成 Windows 目标构建或 UI 运行验证。

## 迁移边界与后续工作

当前统一入口尚未达到两个原程序的功能对等。按 Swift 主导航逐项核对：

| 功能 | Rust 统一入口现状 | 仍需迁移 |
| --- | --- | --- |
| 应用与包管理 | 跨平台已安装应用列表与 Rust Material 应用集合（macOS 兼容导入旧 UserDefaults 集合、创建/删除、应用归类、筛选和当前集合记忆）；macOS 列表展示 bundle 名称、版本和构建号、Sparkle 更新源配置、App Store 收据标记及 MacPorts 文件所有权，并可检查和安装 Sparkle EdDSA 签名 ZIP/DMG 更新；支持的非系统 `.app` 包确认卸载、逐项复核常见 Bundle ID/唯一应用名残留，以及按签名 entitlement 和 Team ID 判断并在移动应用前后复核 App Group 残留；受限移入当前用户 Trash 并生成兼容的还原历史；最近卸载 Rust 页可读旧历史、显示可恢复项目、恢复或移除历史记录；MacPorts 已安装端口、更新列表、名称搜索、单项安装/卸载/升级、搜索结果安装队列、卸载后缓存清理、过期端口全量升级、自更新及默认源管理；Homebrew Formula/Cask 清单、过期清单、名称搜索、单项操作、过期包批量升级、确认后批量卸载、Cask `--zap`、应用页 Cask 更新检查与确认升级、元数据更新及 macOS 用户专属 Homebrew 引导安装；App Store Mac 软件目录搜索、`mas` 已安装/更新清单及单项获取/安装/更新/卸载；Linux dpkg/RPM/Pacman 已安装包清单、APT/DNF/Pacman 目录搜索及授权安装/升级/卸载；Zypper 目录搜索（结果仅供查询，不开放安装或卸载）；Windows WinGet、Chocolatey、Scoop、npm 更新扫描、确认后的单项更新及按精确包 ID 确认安装/卸载，卸载前重新核对最新扫描清单，安装器按保存的默认软件管理器设置筛选；Windows 软件卸载页复用原卸载清单、风险/共享组件提示、确认后的标准卸载、卸载后残留审计、可恢复隔离及清单还原 | App Store 实际运行验收；Windows 包管理器目标编译与实际运行验收；Linux 真机验收 |
| 安全 | 跨平台 ClamAV 文件/目录扫描、摘要及命中项；确认后将验证过指纹的命中文件移入系统废纸篓；macOS 复用现有签名库；FreshClam 官方签名更新入口；TwinClams 社区规则的受限 HTTPS 下载、格式检查、ClamAV 验证和版本化启用；独立的 ClamAV 目标每日或每周计划；macOS BeagleX 文件、启动项、网络进程、敏感权限、路径标记、进程可见性、Hosts 与 MIT Machunt 只读综合审计及独立每日/每周计划；旧 BeagleX 计划和上次运行时间导入 Rust 自动化状态；macOS/Linux Hosts 托管区块完整性检查；Windows Defender 状态、快速/完整/自定义扫描、签名更新及 12 类管理命令；Windows YARA-X 扫描、引擎状态检查和规则更新；Windows ClamAV/YARA-X/Defender 有序全量定义更新；Windows Defender/ClamAV/YARA-X 联合扫描、引擎就绪跳过原因、更新策略、逐引擎结果与取消；Windows Rootkit 启发式只读审计（进程枚举、服务/启动项路径、Hosts、驱动名称）；Windows 防火墙规则审计（启用入站允许规则风险、程序路径/签名和网络范围筛选、逐项确认后禁用/删除、修改前复核规则快照，结果记入自动化历史）；Windows Kudu Cloud CVE 查询（严重/高危筛选、搜索、分页、摘要、详情及 NVD 跳转；只在用户主动查询时读取已保存凭据，检查修复版本时进入统一包更新扫描确认）；Windows 本机应用隐私访问历史（摄像头/麦克风/位置汇总、权限/路径筛选、最近 30 天筛选、显式打开系统设置；只读注册表，不修改权限）；Windows Kudu Privacy Shield 设置（8 类本机隐私策略扫描、评分/进度/搜索、逐项和批量保护/恢复；变更经恢复 provider，批量结果进入 Kudu 历史并写入统一操作历史）；Windows Kudu Cloud 设备关联与连接设置（已保存密钥启动恢复、用户主动关联/重连/解除关联，界面及操作历史不记录密钥）；Windows Kudu 威胁监控只读展示（TCP/DNS 命中、黑名单版本、扫描时间和短时本机提示，Security 导航显示命中数；复用共享 Cloud Agent）；Windows Kudu Cloud 泄露监控（用户主动查询和操作；邮箱增删及额度校验、按邮箱筛选、按日期/账户数/确认状态排序、单项/批量确认和订阅入口；敏感事件遮蔽，邮箱和响应只留在内存）；Windows Kudu Cloud 威胁与通知偏好控制（读取并后台保存 shareThreatMonitor 和 showThreatNotifications；关闭云共享后活动 Agent 停止扫描、清空待发送告警；本机应用内提示可独立开关，并说明上传数据范围）；Windows 扫描/软件更新默认引擎设置和扫描引擎/WinGet、Chocolatey、Scoop、npm 就绪状态 | Windows 其余安全能力；Windows/Linux 构建与实机验收 |
| 清理 | 大文件、重复文件和空文件夹主流程的固定控件、加载状态、结果摘要和确认文案支持简中/繁中/英语；macOS 残留审查说明、类别、加载状态与确认文案支持简中/繁中/英语；清理页子标签和顶部说明支持简中/繁中/英语；跨平台指定目录大文件、重复文件和空目录扫描，后台加载、大小阈值与结果上限；大文件扫描按挂载卷缓存 SSD/HDD/未知介质类型（24 小时/5 分钟），手动刷新会清缓存并重检，依介质采用 12/2/4 个 worker；空目录、大文件及重复组的额外副本确认并重新校验后移入系统废纸篓；macOS 当前用户 Library 下按 bundle ID 排除已安装应用后的残留扫描、用完整签名 entitlement 所有权及 Team ID 过滤 Group Containers，并提供逐项复核废纸篓操作；macOS Rust 清理页迁入 26 条应用、浏览器、开发、包管理和日志缓存规则，支持分类/文件类型/路径筛选、候选审阅和复核后移入废纸篓；用户启动扫描后检查或安装固定 Mole 1.69.0 CLI 并读取 clean --dry-run 预览，将候选合并到同一审阅列表，由本工程确认后移入废纸篓；Windows 统一 Material 页接入 Kudu 临时文件、应用/浏览器/游戏/GPU 缓存扫描，按应用搜索、排序、选择、候选复核与回收站复验；Windows 下载目录审查页扫描配置目录顶层普通文件，跳过未完成下载、目录、重解析点和硬链接，限制 10,000 项/30 秒，支持名称/类型/年龄筛选、排序、分页、位置定位；移入回收站需勾选确认并输入精确短语，provider 在同卷暂存和回收前重验扫描会话与文件身份，Automation 只记录数量摘要；无效快捷方式页扫描用户选择的固定/可移动磁盘，支持异步取消、逐项选择、资源管理器定位，并在管理员确认后复扫比对目标和完整文件 SHA-256，再移入可还原隔离；固定界面、状态和操作摘要支持简中/繁中/英语；Windows 网络清理页读取 DNS 配置与 DNS/ARP/Wi-Fi/网络历史候选，异步展示并由用户勾选确认后执行，成功后复扫；Google/Cloudflare DNS TCP 连通性测试不发送 DNS 查询且不更改配置；Automation 只记录数量摘要；Windows Kudu 磁盘分析页复用50 万目录项/120 秒上限的只读 provider，支持固定盘选择、可取消目录体积扫描、treemap 钻取和文件类型分布，固定 UI 文案支持简中/繁中/英语并随语言与主题切换刷新图表标注；Windows Kudu 存储历史页跟踪最多 10 个文件夹，受限扫描并保留 90 天快照，支持手动/应用运行中空闲且接交流电时的每日采集、增长/剩余容量提醒、分页比较、目录定位、JSON 导出和逐项确认删除，固定 UI 与操作历史支持简中/繁中/英语；Automation 只记录状态和数量，不保存路径；Windows Kudu 文件粉碎页扫描用户选择的文件/目录，限制最多 100 个选择项、100,000 个普通文件和 50 层深度；逐项核对路径并勾选后输入 SHRED-SELECTED-KUDU-FILES，provider 再验扫描会话/身份，对普通文件随机数据和零值两遍覆写后删除；可取消并显示部分完成情况；明确说明 SSD、写时复制、快照和云同步无法保证取证级擦除；Automation 只记录数量/结果，不记录路径；固定 UI 与操作摘要支持简中/繁中/英语；Windows Kudu SSD/NVMe 维护页读取卷与 TRIM 状态，筛选固定且支持 TRIM 的 SSD/NVMe，provider 在逐卷执行前复核介质、可移动状态、管理员权限和 24 小时冷却，UI 提供简中/繁中/英语固定文案、显式确认、逐卷进度/结果和日志；Windows Kudu 注册表清理页分六类显示候选和风险，沿用 scan-time preapproved 选择边界、忽略建议持久化、逐项修复确认/取消与进度，并在 provider 写入前创建且核验 Kudu 注册表备份，通过恢复日志保存变化；不完整修复结果清空旧候选并要求重新扫描；Kudu/Automation 历史均不写入注册表路径或问题文本；Windows Kudu 卸载残留页复用现有扫描/清理 provider，进入页面后异步扫描，支持候选逐项选择和二次确认后移入回收站；provider 按扫描会话、路径和文件身份重新校验，主界面不裸删路径；Windows C Cleaner Plus 规则空间估算页读取冻结版内置规则、保存状态和自定义规则，后台只读估算启用规则或全部规则，支持取消、进度和逐规则状态；provider 限制 1,000 条规则、150,000 个目录项或 90 秒并跳过重解析点和非本地路径，不执行清理；Windows C Cleaner Plus 磁盘空间页扫描所选本机磁盘或用户目录，显示大小、根目录占比和可处置状态；用户逐项确认后可移入回收站或按文件/目录身份句柄永久删除，分别要求精确确认短语，完成或部分变化后重新扫描；Windows C Cleaner Plus 缓存迁移页扫描预设的聊天/浏览器/开发/AI/容器缓存，支持分类、最小体积、目标根目录、候选状态/大小/源路径/目标预览、逐项选择与定位；批量迁移需勾选复核并输入 `MOVE-CCLEANER-CACHE`，支持取消、进度和逐项结果；单项设置跳转统一软链接页并预填迁移源/目标，仍由软链接页单独确认；provider 负责路径复核和实际迁移；Automation 仅记录状态和数量；下载整理页扫描下载目录顶层项目，支持 9 类分类、大小/年龄阈值、名称/路径筛选、排序、分页和位置定位，候选最多 500 项；回收站与永久删除使用不同精确确认短语，provider 重验扫描会话和文件身份，错误或 worker 中断后失效旧候选并重新扫描；异步显示扫描/处置进度，Automation 只记录模式和数量；Windows C Cleaner Plus 软链接迁移页支持本机路径自动分析、固定盘目录推荐、手动文件/目录选择、迁移空间与断点分析、`MOVE-CLEANER-SOFTLINK` 确认后的迁移和链接创建、`RESTORE-CLEANER-SOFTLINK` 确认后的撤销、取消续迁、历史读取与独立确认撤销；Automation 仅记录通用状态和数量，不写路径；可选原生维护操作保留影响说明、确认短语和异步执行；应用缓存页可跳转统一软件卸载页，操作记录写入自动化历史；收据页支持列表、分页明细、失败项确认重试、清空确认及 JSON 导出；固定界面、确认文案、结果和 Automation 摘要支持简中/繁中/英语，清理和重试执行后尝试生成收据，收据清空/导出/重试结果均写入 Automation 操作历史；清理历史分享卡片聚合旧扫描记录和统一回执，仅输出已完成项目数、回收字节和固定类别白名单，支持深浅主题、横版/方版、PNG 保存、复制图像/说明和显式社交链接，排除路径、文件名、错误、计划任务、设备信息及回执原始类别 | 其他功能页操作历史仍需逐项接入；其他 Windows/Linux 专项规则；Windows 统一 UI 仍需目标系统构建与运行验收 |
| 压缩 | ZIP/JAR/ZIPX（支持 BZIP2、Deflate64、LZMA、Zstandard）/GZIP/BZIP2/XZ/LZIP/LZ4/ZSTD/Brotli/Snappy/7Z/WIM/ESD/Apple Archive (.aar，仅 macOS)/ISO/TAR/TAR.GZ/TAR.BZ2/TBZ/TBZ2/TAR.XZ/TXZ/TAR.ZST/TAR.ZSTD/TZST/TAR.BR/TAR.SZ 内容预览与安全解压，新目录输出；WIM/ESD 单卷多镜像预览与安全解压（XPRESS/LZX/LZMS，每镜像独立目录）；RAR 单卷内容预览与安全解压，支持加密头/条目密码（拒绝多卷、跨卷拆分、链接/特殊文件和非 Unicode 路径）；文件或目录 ZIP/TAR.GZ 压缩；按处理字节显示进度并可取消；Rust Material 归档页通过跨平台对话框选择归档并异步预览，可分次添加多个压缩文件/目录、选择压缩输出路径和解压父目录；重名归档项拒绝处理，输出不覆盖既有文件；macOS Rust bundle 声明当前支持的归档 document types，Finder 单/多文件打开进入 Rust 预览队列，后续文件可手动打开或在前一归档成功解压后继续；可在 Rust Material 页按已支持 UTI 请求设为默认打开应用，跳过已由本应用处理的类型并显示 macOS 未批准项；不会自动解压 | LRZIP、ZIPX 尚未实现的厂商算法、WIM 多卷、RAR 多卷/跨卷拆分；Launch Services/Finder 实际分派、默认处理程序系统确认及归档 UI 实际验收
| 截图 | 统一 Rust 页面显示器枚举、整屏捕获、缩略预览、拖拽区域选择、系统剪贴板图片读取/复制、画笔/矩形/椭圆/直线/箭头标注与撤销/重做、新 PNG 文件保存、可缩放置顶预览窗、通过运行时探测的 Tesseract OCR（优先简体中文和英文） | 三平台权限、Tesseract 识别及窗口行为验收 |
| Hosts | macOS/Linux 下载验证、冲突预览、备份、授权写入与 DNS 刷新；macOS/Linux 托管区块完整性检查及指纹保存；Windows 通过现有 Rust provider 读取系统 Hosts 文件，在当前用户配置目录保存并复核托管区块 SHA-256 指纹；更新成功后保存新基准 | 三平台写入和 DNS 实际运行验收 |
| 下载 | Rust Material 页启动本机 aria2c；macOS 读取旧 OSXMotrix 下载目录并首次复制最多 16 MiB 的任务会话，检测到旧应用的 aria2 RPC 仍运行时拒绝启动第二个引擎；私有配置与会话文件、本机随机令牌 RPC、链接及 `.torrent` 添加、任务自动刷新、暂停/恢复/移除、下载目录偏好、完成/失败界面提示、后台系统通知与退出时保存会话；通知只汇总成功/失败数量，不包含文件名或错误详情；保留原有并发和 BitTorrent 引擎选项 | Windows 应用专属 AUMID 与开始菜单快捷方式注册已迁入 Rust；Windows/Linux 实际运行验收 |
| 监控 | 跨平台 CPU、内存、磁盘、网络接口累计收发量与相邻快照速率、按 CPU/内存排序的前 30 个进程；Rust Monitoring 页显示最近 60 次 CPU 采样折线图、CPU 品牌和逻辑核心数、User/System 时间占比、每核心占用率、系统支持时的 1/5/15 分钟负载均值；macOS 读取 Foundation thermal state、IOKit GPU/温度/风扇、IOPS 电池容量/充电/健康/循环及 Mach Active/Wired/Compressed 内存、压力和 swap 速率；Linux 读取 sysfs 电池可用字段、`/proc/meminfo` 活动/可用内存及 `/proc/vmstat` swap 速率；Windows 读取系统电量、充电状态、续航估计及 `GetPerformanceInfo` 内核非分页池；统一 Material 页显示可用细分，平台不支持的数据留空；主程序状态项和独立 Rust helper 继续显示并采样 CPU、内存、根卷及网络 | Windows/Linux 目标编译与运行验收、三平台监控 UI 和电池/内存实际读数验收、前 30 个进程运行时验收；Windows 内核非分页池单独展示，不与 macOS wired/compressed 语义互换；Windows compressed 分类仍无已确认的公开实现；Windows 电池健康度/循环数已接入 Windows 电池设备接口，相关 Windows 指标仍待目标编译和实机读数验收 |
| 自动化与启动项 | 统一 Material 页接入 Windows 启动项扫描、来源/名称筛选、启动耗时只读数据及确认后的启用、禁用和移除；Linux XDG autostart 用户/系统 `.desktop` 扫描、过滤、确认启停，系统项用用户级覆盖、用户项移入废纸篓；macOS LaunchAgent/LaunchDaemon 和自有应用登录启动项扫描、确认启停及移入用户废纸篓；跨平台内存告警阈值、持续时间、24 小时内存/进程历史及告警/操作记录；ClamAV 扫描、内存 purge、进程结束、启动项变更和大文件/重复项/空目录移入废纸篓会写入操作历史；macOS 手动和可选自动 purge；Windows Kudu 游戏模式接入统一 Automation 页，读取/保存原有 gameMode 配置并保留 18 项优化、自定义进程名单和游戏进程自动检测/启用/退出恢复；手动启用需确认不可逆影响，可恢复设置沿用快照，支持恢复重试和明确放弃快照，操作结果写入 Automation 历史 | Windows 计划清理已接入统一 Automation 页，支持任务读取、创建/更新、旧版任务确认迁移、立即运行/删除和日志复核，并复用 Rust CLI 与 Windows 任务计划程序 provider；固定界面文案、操作状态和通用校验错误支持简中/繁中/英语，任务动态数据和日志保留原样；其它功能页的历史操作记录仍需逐项接入；其他应用通过 ServiceManagement 注册的 Login Items 仍由系统设置管理 |
| 系统集成 | Downloads 页的完成/失败系统通知已接入；Windows 通知使用 Rust 注册的应用专属 AUMID；macOS 菜单栏状态项、指标偏好和登录时独立 helper 接入 Rust 主程序与用户 LaunchAgent，并安全移除已识别的旧本地 Swift LaunchAgent 与旧 `SMAppService` 登录项；Rust 主程序包注册 `osxutility://` 并将经过目录和应用包复核的 Finder 卸载请求送至现有审阅页，Rust Finder Sync `.appex` 已接入统一 Rust package，Applications 页可从溢出菜单打开 macOS Finder 扩展管理界面 | 旧 SwiftUI app 自有 Finder Sync target 随 2026-11-15 Xcode 工程清理一并退役；Rust 扩展的实际 Finder 回调、系统启用与卸载 UI 仍待验收；下载通知偏好已接入统一 Rust 设置；Motrix 退出时停止 aria2 与截图置顶窗口关闭状态已有 Rust 对应实现；静态扫描未发现 UNUserNotificationCenter 功能，其他系统事件继续审计 |
| Android 与 Windows 专项 | Windows Kudu 右键菜单维护已进入统一 Material 页，界面支持简中/繁中/英语，包含扫描进度/取消、作用域/来源/状态/关键词筛选、按二进制分组、批量选择、启用/禁用、带不可恢复风险提示的删除二次确认、管理员重启、Win11 提示偏好和本地化操作历史；Windows 激活状态和已安装许可尝试接入统一页，固定状态、确认和结果文案支持简中/繁中/英语；保留状态刷新、组织许可额外确认、可取消命令及密钥输出遮蔽；Windows 服务管理接入统一页，固定界面、枚举状态和恢复操作确认支持简中/繁中/英语；支持服务状态扫描、来源/安全/类别/状态筛选、安全推荐项选择、启动类型修改确认、加密恢复记录读取/恢复/删除；Windows Kudu 恢复中心迁入统一 System 页，固定界面、确认与状态文案支持简中/繁中/英语；提供分页读取系统变更记录、保留无法解密记录并由用户确认删除、冲突检测后恢复、注册表密封备份清单/权限提示/还原前快照/文件定位及 JSON 导出；恢复动作纳入应用级互斥锁和隐私最小化的 Automation 历史；Windows Kudu 驱动管理迁入统一 System 页，进入时仅读取本机第三方驱动清单与回滚副本，Windows Update 仅用户主动检查；驱动清单、筛选、操作确认和结果文案支持简中/繁中/英语；提供驱动库存搜索/设备类/绑定状态/版本筛选和排序、受限选择导出、旧包候选复核、逐项操作确认、更新忽略/恢复显示、回滚副本恢复、导出取消与逐包结果。导出最多 500 项，目标目录和包清单先由用户复核；删除旧包前 provider 会重新枚举、验证设备绑定并先导出回滚副本，失败时拒绝删除。操作纳入清理/安全/软件维护互斥锁和隐私最小化的 Automation 历史；Windows Kudu Debloater 已迁入统一 Material System 页，扫描当前用户固定目录 AppX 候选，提供分类/搜索/多选（最多 112 项）、逐项结果和取消后续操作；页面固定文案、筛选、进度、状态、确认提示及 Automation 摘要支持简中/繁中/英语，应用名称、包名和 provider 诊断保留原值；移除当前用户应用需勾选授权并输入准确短语，从 Windows 映像移除预配包需另行勾选并输入第二个准确短语，明确提示影响未来用户与不可撤销风险；成功操作同时写入 Kudu 扫描历史和隐私最小化的 Automation 历史；Android 统一页已接入简中/繁中/英语 ADB 与设备状态、版本检查、当前页开关只读扫描、固定策略组件扫描、通过验证的启用组件选择、设备绑定挂起预览和明确确认后先备份再逐项执行；组件备份支持设备身份验证后的创建/列表、同设备组件恢复及独立插电常亮恢复预览/确认、写前备份和复读验证；开发者选项/调试关闭已进入统一 Material 页：重新核对已选设备与无线调试、开发者选项、USB 调试三项状态，按无线调试→开发者选项→USB 调试顺序关闭，显式确认后执行，USB 调试状态无法复读时按未确认显示并提示检查手机；Windows 统一页已增加受路径限制的旧版 suspended.txt 预览与恢复；通知渠道、快应用及同设备恢复入口已迁入统一 UI；旧 Rust app-ui Android 入口暂留供功能与历史备份格式 parity audit，未经核实的旧数据导入不宣称已迁移；本地帮助、连接指引、模板复制和反馈入口已迁入统一 UI；其它 Windows 专项仍需迁移 | Android 旧 app-ui 与 provider 入口逐项 parity audit/安全退役；Windows 其它系统维护能力迁移；Windows/Linux 目标编译与运行验收 |

2026-11-13 进度：Windows Kudu 卸载残留及 C Cleaner Plus 规则估算、磁盘空间、下载整理、软链接和缓存迁移现已接入统一 Material Cleanup。缓存页复用现有 Rust provider，提供分类与体积筛选、候选目标预览、批量确认、取消/进度/逐项结果，以及单项跳转到软链接设置；路径校验和文件移动仍由 provider 负责。Android 本地帮助、USB 调试连接步骤、人工设置模板复制和反馈入口也已从旧 Rust UI 迁入统一 Material 主导航，不连接设备或修改手机。锁定离线 macOS `cargo check` 通过；缓存页共享 UI 主机类型检查通过，但本机没有 Windows Rust 标准库 target，Windows 缓存 provider/路由未完成目标编译或运行。未运行测试、缓存扫描/迁移、Android 设备操作或 GUI 验收。整个工程仍有多个旧功能页、脚本及平台扩展待按功能审计迁移，不能移除旧入口。

2026-11-14 进度：Windows 进程管理页已接入统一 egui + Material 导航，包含 Rust 进程快照、打开文件资源搜索、取消、受保护进程筛选和带身份复核的进程树终止；高资源进程签名检查现已作为第二个页签接入，支持后台资源/签名扫描、目录与启动引用只读预览、显式确认后的候选处置和单独授权的目录删除。扫描和处置接入应用级操作互斥并记录隐私最小化历史；简中/繁中/英语固定文案已补齐。macOS 主机 `app-unified` 检查通过；Windows 目标标准库不可用，平台 crate 的 macOS 宿主检查因既有 Windows 专属 API/条件分支错误失败，故 Windows 接线仍未目标编译验证。实际进程扫描、处置和窗口交互仍待验收。

2026-11-16 进度：调用图复核确认旧 `ProcessManagement`/`HighResourceProcessCheck` PowerShell 与 C# UI 链路没有 Release 或统一 Material app 调用点，Rust 进程管理页面和 Windows providers 已承接对应功能；已从工程移除该不可达旧链及其专属 PowerShell 测试入口。Windows 目标构建和真实系统进程操作仍未验证。

2026-11-17 进度：Cleaner Plus 大文件扫描新增挂载卷介质类型缓存、手动刷新和自适应并发：SSD/HDD/未知类型分别缓存 24 小时/5 分钟并使用 12/2/4 个 worker；保留隐藏项、符号链接、macOS `.app` 排除及 200,000 项/30 秒/500 结果边界。仅完成 macOS host 编译与静态复核，Windows/Linux 目标、GUI 和实际磁盘检测尚未验证。

2026-11-14 进度：Windows Firewall Audit 页面及 Automation 操作摘要的固定文案已覆盖简中/繁中/英语；规则名称、路径、协议范围和 provider 诊断保留原始内容。锁定离线 macOS `app-unified` 检查、定向格式和 68 个语言键/占位符核对通过；未运行 Windows 构建、防火墙扫描/变更或 UI 验收。

2026-11-14 进度：Windows Security 页的 Kudu Cloud CVE 面板已补齐简中/繁中/英语固定文案，覆盖严重度筛选、扫描状态、分页、计数、漏洞字段和 NVD/软件更新操作。云端漏洞描述、软件名、版本、编号及时间值保持原样。macOS 主机锁定离线 `app-unified` 检查、定向格式和 28 个语言键/占位符核对通过；Windows 构建、云端查询和 UI 验收仍未执行。

每项迁移应完成可工作的 Rust 服务、平台差异检测、统一 UI 接线、验证及平台打包，再替换旧入口。迁移目标仍要求 macOS 十个主导航功能、Windows 原有功能页和系统扩展在 Rust 入口达到功能对等。旧 macOS Xcode 工程与 SwiftUI 入口已退役，主仓库已无 Git 跟踪的 `.swift` 文件。剩余功能差异见本节各功能行。窗口、安装包及依赖清单须针对目标系统分别打包，运行时仍需检查系统版本、可执行工具与权限。

## 本机验证

2026-11-29 上游同步迁移将 macOS 应用防火墙的只读状态接入安全页，并由 Machunt 共用。Rust WinGet 解析支持韩语等包含多词标题的表格。Windows 原有系统维护确认流程负责处置 `Windows.old`，Kudu 普通及计划扫描排除该目录。[版本与验证记录](../loggers/2026-11-23-upstream-update-sync.md)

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

2026-11-13 Windows Kudu SSD/NVMe TRIM 迁移：统一 Material Cleanup 现可异步读取本地卷与 TRIM 元数据，筛选全部、SSD/NVMe 或建议执行的卷；执行需逐卷勾选并显式确认。Windows provider 每次操作前重新验证固定 SSD/NVMe、TRIM 能力、管理员权限、卷唯一性及 24 小时冷却，操作结果和日志留在页面。macOS `cargo check --locked --offline -p app-unified --jobs 6`、release 构建、v62 包元数据/签名/主 helper 架构检查通过；46 个 crate 许可文件缺失，包仅本机预览。Windows 目标编译、TRIM 实操、UI 和测试未验证。

2026-11-13 Windows Kudu 下载目录审查迁移：Cleanup 页现可异步扫描已配置下载目录中的顶层普通文件，跳过未完成下载、目录、重解析点、硬链接及 Kudu 排除路径；最多 10,000 项或 30 秒。支持名称、类型、年龄过滤，按修改时间/名称/大小排序、分页和打开位置。回收需同时勾选并输入 `TRASH-SELECTED-DOWNLOADS`；provider 按扫描会话、文件身份、排除规则和同卷暂存状态复核后移入回收站。Automation 仅记录数量摘要，不写入路径或文件名。`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release 构建及 v63 包 Info.plist、deep strict 签名、x86_64 主/helper 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅本机预览；Windows 目标编译/运行、下载扫描/回收、GUI 和测试未验证。

2026-11-13 Windows Kudu 存储历史迁移：统一 Material Cleanup 页跟踪本机文件夹逻辑大小和卷剩余空间，保留最多 90 天历史；支持手动快照与取消、每日空闲且接交流电时采集、增长/低剩余容量提醒、容量趋势估算、分页快照比较、快照目录定位、JSON 导出以及删除确认。Provider 限制最多 10 个 scope、900 条快照、每快照 5 MiB、总量 250 MiB；扫描上限 250,000 项/30,000 个目录/300 秒，跳过链接、跨卷、Kudu 排除和自身存储目录。Automation 只记录通用动作、状态与数量，不存储路径。

2026-11-13 Windows Kudu 文件粉碎迁移：将旧文件/目录选择、异步扫描、路径复核、双重确认、取消及结果显示接入统一 Material Cleanup。Provider 限制 100 个选择项、100,000 个普通文件和 50 层目录，跳过重解析点、硬链接及受保护路径；执行前核验扫描会话和文件身份，对普通文件执行随机数据和零值两遍覆写后删除，并尝试移除身份核验后的空目录。操作期间显示文件进度，取消可能留下部分覆写文件；UI 说明 SSD、写时复制、快照与云同步无法保证取证级擦除。Automation 只保存通用状态及数量，不保存路径。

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

## 2026-11-13 Win11 Debloat unified Material migration status
- New Windows-only unified Material page covers catalog defaults, grouped feature selections, app catalog search/presets, deployment scope and restore-point selection, saved-profile persistence, category-aware JSON import/export, and an asynchronous read-only registry-operation preview. Imports/exports use validated shared Rust config APIs, cap JSON at 4 MiB, preserve application aliases, and reject unsafe file types; preview rows are bounded and binary values are summarized.
- 2026-11-14 localization slice: the shared page shell, profile actions, live system-state controls/results, profile search, grouped-choice empty selection, and read-only registry preview now support simplified Chinese, traditional Chinese, and English. Catalog-provided feature names/descriptions, import/export dialog copy, Applications/Deployment details, and Windows-only protected workflow text remain under the continuing localization audit.
- 2026-11-14 localization follow-up: fixed labels in the Applications catalog selection/search/filter summary and Deployment scope, Explorer restart, and restore-point controls now also support all three languages; the current-user installed-app filter controls and status copy are localized as well. Resource-provided app/preset names and descriptions and generated app-core transfer-category detail strings remain data; protected registry, Store ACL, Widgets, and optional-feature DISM controls and operation summaries are now localized, while selected-app removal, Edge, and Start Menu copy remain in the audit.
- The panel and catalog-resource provider contract are shared through app-core and compile on the host platforms; only the Windows catalog implementation, page route, and system-specific operations are platform-selected.
- A separate user-requested CurrentUser read compares registry-backed and special Windows feature states. Per-feature `Unknown` remains visible and does not overwrite the profile; choosing “Use known states” updates only the unsaved draft, invalidates its preview, and leaves persistence to the explicit save action.
- The unified page now creates and lists managed local backups, validates a selected backup before restore, displays bounded restore differences, requires separate confirmation phrases for Apply, Restore, and backup deletion, and rechecks the restore preview immediately before writing. Apply requires a backup whose current-user target and selected feature set match the live preview; the Windows provider captures rollback state before writing. Apply/restore invalidate the displayed system-state snapshot.
- Selected Win11 Debloat AppX/WinGet removal now runs asynchronously from the unified Material page through the existing Windows Rust providers. The page derives the exact profile removal set (including feature-forced gaming/HP IDs), displays aliases consistently, supports select/clear for visible catalog rows, requires explicit scope-specific consent plus `REMOVE-WIN11-DEBLOAT-APP`, and shows per-ID outcomes. AllUsers applies to AppX and provisioned packages and requires administrator access; WinGet remains CurrentUser. Stop requests skip later work where possible, and the UI warns that an active AppX call or third-party uninstaller may not stop immediately. App removal is not covered by registry backup/restore. Automation history contains counts only.
- 2026-11-14 selected-app removal localization: fixed scope/safety copy, confirmation labels, progress/stop states, typed result statuses and package counts, completion feedback, and count-only Automation summaries use simplified Chinese, traditional Chinese, and English. App IDs and provider diagnostics remain data; the existing AppX/WinGet scopes, exact confirmation token, cancellation behavior, and provider calls are unchanged.
- The Applications section now queries current-user AppX names and WinGet IDs asynchronously, filters the catalog through the existing bounded ID matcher, and supports explicit refresh. Missing WinGet produces an AppX-only warning; failed queries turn the filter off and show the full catalog. Search and installed filtering only change visibility, retain hidden selections, and report selected apps hidden by current filters. Store ACL, current-user Widgets packages, DISM optional-feature, forced Edge, and Start Menu workflows are now migrated. Keep the old UI and upstream PowerShell/XAML assets until the remaining audited functionality reaches parity.
- Forced Edge removal now appears in the unified Material page when `ForceRemoveEdge` is selected or a verified Edge WinGet removal failure remains. It reuses the Windows provider's administrator and restore-point gates, standard uninstaller validation, exact `FORCE-REMOVE-MICROSOFT-EDGE` phrase, async execution, restart warning, and updates only verified pending Edge failures after provider success. Changes to profile/removal results clear stale Edge confirmation and outcome; Automation records generic counts/status only.
- 2026-11-14 Edge workflow localization: fixed impact and prerequisite guidance, confirmation controls, progress/fallback status, and Automation history now support simplified Chinese, traditional Chinese, and English. The provider's detailed outcome/error text remains intact; the exact phrase, success detection, safety gates, and pending-result update logic are unchanged.
- Validation for forced Edge migration: targeted formatter and whitespace checks, locked offline macOS `cargo check`, release build, v53 `.app` package, both Info.plists, deep strict signature, and x86_64 main/helper Mach-O checks passed. The package is local-preview-only because 46 dependency license texts are missing. This Mac host has no Windows Rust target, so the `cfg(windows)` UI/provider wiring was not target-compiled or run; no tests, Edge removal, or GUI check was performed.
- Start Menu operations now use the unified Material page for current-user or all-profile clear/replace/restore actions. Clear/replace require the matching profile feature; restore remains independently available. Replacing requires a native `.bin` picker and provider validation; provider-created safety backups, Default profile handling, all-user administrator gating, and scope/action-specific confirmations are preserved. The workflow runs asynchronously, reports each profile with a generated ordinal instead of its name, hides backup paths, warns that completed profiles are not rolled back after a later failure, and records only aggregate counts in Automation history. Changing the scope/action/template or Win11 Debloat profile clears prior consent and results.
- 2026-11-14 Start Menu workflow localization: fixed safety guidance, scope/action controls, template selection, confirmation copy, progress and per-profile outcomes, and Automation summaries now support simplified Chinese, traditional Chinese, and English. Profile IDs, selected template filenames, and provider diagnostics remain data; scope/action gates, exact confirmation phrases, file validation, and sequential execution are unchanged.
- Validation for Start Menu migration: targeted formatter/whitespace checks, locked offline macOS `cargo check`, release build, v56 `.app` package, both Info.plists, deep strict signature, and x86_64 main/helper Mach-O checks passed. The local package is preview-only because 46 dependency license texts are missing. This Mac host has no Windows Rust target, so the `cfg(windows)` workflow was not target-compiled or run; no tests, Start Menu file mutations, or GUI check was performed.
- Validation for this slice: targeted `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v48 `.app` packaging, both Info.plists, deep strict code signature, and x86_64 Mach-O format passed. The local preview bundle is marked non-distributable because 46 Cargo dependency license texts are missing. This host has no Windows Rust target, so the new `cfg(windows)` route and removal UI/provider integration were not target-compiled or run; no tests, Windows mutations, or GUI checks were performed.
- Validation for installed-app filtering: the new Windows-only query and Material controls pass targeted formatter/whitespace checks and the locked offline macOS shared-panel check. Release build and v49 `.app` packaging passed, including both Info.plists, deep strict code signature, and x86_64 Mach-O checks. The package remains local-preview-only because 46 Cargo dependency license texts are missing; this host has no Windows Rust target, so the new Windows-only query/UI integration was not target-compiled or run. No tests, Windows inventory query, or GUI check was performed.
- 2026-11-13 Store search-suggestions ACL migration: the unified Win11 Debloat Material page now asynchronously validates the existing protected restore state and provides separately confirmed apply/restore actions through the existing Windows Rust provider. Apply is gated by the selected `DisableStoreSearchSuggestions` profile feature; restore remains available for an existing validated backup even if that feature is no longer selected. The UI warns about the current-user `Everyone` deny-full-control ACE and possible Store access impact. The provider persists the original DACL before mutation, validates its recorded target/computer/state, and refuses restore after an external ACL change; automation history contains generic outcomes only, while the validated local state path is visible in the page. The Win11 Debloat page's software-operation lock excludes its own busy state so the in-page stop-removal action remains reachable while other software pages stay mutually exclusive.
- Validation for Store ACL migration: targeted `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v50 `.app` packaging, both Info.plists, deep strict code signature, and x86_64 main/helper Mach-O checks passed. The local package is non-distributable because 46 Cargo dependency license texts are missing. This Mac host has no Windows Rust target, so the new `cfg(windows)` workflow and existing Windows ACL provider were not target-compiled or run; no tests, Windows ACL mutations, or GUI checks were performed.
- 2026-11-13 Widgets removal migration: the unified Material page now exposes the provider's exact current-user AppX removal as a separate action from profile registry Apply. It requires the `DisableWidgets` profile feature, a checked consent and `REMOVE-WIN11-DEBLOAT-WIDGETS`, supports stopping later package requests, displays each package result and uses count-only Automation history. It invalidates stale confirmation/results after profile changes and clears the live system-state snapshot after an attempted action. Registry backups do not restore removed AppX packages; the UI states this and notes an active Windows package operation may finish after stop.
- Validation for Widgets migration: targeted `rustfmt --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v51 `.app` packaging, both Info.plists, deep strict code signature, and x86_64 main/helper Mach-O checks passed. The package is local-preview-only because 46 Cargo dependency license texts are missing. The Windows-only workflow is excluded from this host's macOS target; no Windows target compile/runtime, tests, package removal, or GUI validation was performed.
- 2026-11-13 DISM optional-feature migration: the unified Material Applications page now exposes the existing Windows Rust integration for Windows Sandbox and WSL. Enable requires the matching feature selected in the profile; enable and disable each require their own confirmation phrase. The workflow runs asynchronously, requires administrator rights through the provider, uses `/NoRestart`, reports each fixed DISM step, marks reboot requirements, and explains that completed WSL steps are not automatically rolled back when a later step fails. Automation history stores step counts only; raw DISM output is not shown or persisted.
- Validation for DISM optional-feature migration: targeted formatting/whitespace checks, shared locked offline macOS `cargo check`, release build, v52 `.app` packaging, both Info.plists, deep strict code signature, and x86_64 main/helper Mach-O checks passed. The optional-feature UI and provider are Windows-only and could not be target-compiled or run on this host; no tests, DISM operations, or GUI validation were performed. The local package is preview-only because 46 Cargo dependency license texts are missing.
- 2026-11-13 Rust archive workflow migration: the unified Material Archives page opens a cross-platform file dialog for archives and immediately starts async preview; files and folders can be added to compression in separate selections. The provider caps input roots at 256, removes inputs covered by selected directories, limits total work to 100 GiB/100,000 entries, rejects duplicate archive paths and symbolic links, and rescans before compression. A save dialog selects the output path; format extension is added when absent, and create-new output creation prevents overwrites. Extraction supports choosing a parent folder, uses a stable unique basename-derived output directory, and rechecks both archive and destination before creating it. Input paths lock during background work; changing a path clears stale preview and confirmation.
- Validation: targeted `rustfmt --edition 2021 --check`, `git diff --check`, locked offline macOS `cargo check`, release build, v71 `.app` packaging, both Info.plists, deep strict signature, and x86_64 main/helper binaries passed. No archive chooser, compression/extraction operation, or GUI was run; Windows/Linux targets were not built. The package is local-preview-only because 46 Cargo dependency license texts are missing. Actual Launch Services/Finder dispatch and archive UI remain unverified. Remaining format gaps include additional RAR, LRZIP, unsupported ZIPX codecs/encryption, and Apple Archive; single-volume WIM/ESD support has since migrated, while multi-volume images remain unsupported.

## 2026-11-15 Downloads Activity task events

- Download engine startup, manual task refresh, adding a link or torrent, and pause/resume/remove actions now report start, localized current stage, elapsed time, and success/failure through the shared Activity task stream. Automatic one-second task polling does not create duplicate Activity entries.
- Activity summaries contain only generic localized outcomes; URLs, local paths, task names, and raw engine errors remain in the Downloads page and are not copied into the shared task history. aria2's RPC calls do not expose fractional operation progress or a cancellation handle, so these events report an indeterminate stage and are not marked cancellable.
- LRZIP remains deferred: the Rust crate survey found no dedicated in-process Rust reader. The official libarchive API exposes an LRZIP filter, but its maintainers state that the LRZIP and GRZIP filters always execute an external program because there is no built-in decoder ([issue #3632](https://github.com/libarchive/libarchive/issues/3632)); this runtime path is not suitable for the unified reader.
- Validation: targeted `rustfmt --check`, an audit confirming all 8 new task keys have three translations, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, aria2 actions, GUI, or Windows/Linux target validation were run.

2026-11-13 Rust 主应用登录项迁移：统一 Monitoring 页增加“登录时启动 OSXUtility”控制，直接使用 `objc2-service-management` 调用 `SMAppService.mainAppService()` 查询、注册和移除；状态查询及修改在后台执行，待审批状态可打开系统登录项设置，并提供刷新状态按钮。该入口与已有菜单栏 helper 登录项分开管理。macOS 13 以下会报告系统 API 不可用。目标模块定向 `rustfmt`、`git diff --check` 与 `cargo check --locked --offline -p app-unified -j 6` 通过；未运行测试、注册/移除操作或 GUI，未验证打包 App、系统设置授权、旧版 macOS 运行及 Windows/Linux。

macOS archive file-open 路由现已接入 Rust delegate wrapper：`Info.plist` 为 Rust 已支持的归档类型声明 document types，`application:openFile:` / `application:openFiles:` 回调把最多 16 个受支持文件排入 Material Archives 预览队列。队列显示待处理数量，可逐个打开；成功解压当前文件后继续处理下一项。该入口不自动解压，仍经过原预览、目录选择及确认步骤。AppKit 的 `application:openURLs:` 继续处理 `osxutility://` 等 URL；已注册 document type 的文件另走文件打开回调，见 [Apple `openURLs`](https://developer.apple.com/documentation/AppKit/NSApplicationDelegate/application%28_%3Aopen%3A%29?changes=l_8_8&language=objc) 与 [Apple `openFiles`](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/application%28_%3Aopenfiles%3A%29.md)。实际 Launch Services 注册、Finder 双击和“打开方式”分派仍待运行验收。

## 2026-11-13 Windows Kudu Malware Protection unified Material migration

- The Windows Kudu malware panel is now wired into the unified Rust Security page as a Material card. It preserves the scan, quarantine, and hash allowlist views; manual YARA rule updates; scan cancellation/progress; exact confirmation phrases for quarantine, allowlisting, restore, and restore-plus-allowlist; and the existing Windows provider's path/hash/manifest checks.
- The scanner and file-action provider share one `WindowsMalwareActionProvider` instance so scan results enter the same process-local digest-bound authorization ledger later checked by quarantine/allowlist actions. Scan roots and traversal limits match the existing Windows composition. A provider initialization error is shown in the page instead of leaving a blank panel.
- Automation history receives generic action, result, and count summaries only; it does not include paths, detection labels, hashes, or provider error text. The panel participates in the shared Security operation lock. Scanning remains an explicit user action in the unified page.
- This migrates the UI composition, not Kudu's complete upstream scan coverage: `KUDU_SCAN_FULL_COVERAGE_MIGRATED` remains false, and scan results can remain partial. The old `app-ui` implementation is retained until the repository-wide parity audit is complete.
- Validation: the panel passed targeted Rust 2021 formatting; `git diff --check` and locked offline `cargo check -p app-unified --jobs 6` passed on macOS, including type-checking the shared panel. The local Rust sysroot contains only `x86_64-apple-darwin`; Windows-only provider composition and route were not target-compiled or run. No tests, scan/update/quarantine/restore actions, release build, or GUI check were performed.

## 2026-11-13 Kudu dashboard resource summary

- Added a Kudu dashboard view alongside the existing system overview inside the unified Material workspace. It reuses the cross-platform Rust monitoring snapshot for CPU, memory, and the OS-designated system disk, and reuses the existing Defender status query on Windows. Resource sampling and Defender refresh are asynchronous; an empty initial resource snapshot shows a loading indicator. The dashboard is read-only.
- The dashboard now asynchronously scans startup items on Windows/Linux/macOS and counts stale entries only when each platform report is complete. It also reads the existing Windows Kudu history through the same `AppSpacePanel` provider and displays lifetime cleaned items, space saved, and scan totals. Linux/macOS do not yet have a matching Kudu history provider, so their history cards explicitly show unavailable rather than zero. These four counters have simplified Chinese, traditional Chinese, and English labels, plus a manual refresh action. The dashboard still identifies only the OS family; the unified Defender provider does not report active threat counts, and update counts remain absent because the legacy snapshot collector never populated them.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. The whole `main.rs` formatter was not applied because it would rewrite unrelated existing formatting; the new module and edited feature modules pass targeted formatting. Windows/Linux target builds, tests, GUI behavior, and device/runtime sampling were not validated.

## 2026-11-13 Unified UI theme and language foundation

- The unified app shell now uses the existing egui + Material-style crate with three theme choices: follow the operating-system theme, light/day, and dark/night. Both Material palettes are registered with egui so system theme changes can take effect while the app is open. Theme and language preferences are saved in a bounded JSON settings file under each platform's user configuration directory; Unix permissions are restricted to the current user.
- Added simplified Chinese, traditional Chinese, and English language choices. The app shell/navigation, Kudu dashboard, Android device/help pages, and unified Monitoring page use the shared three-locale dictionary; other feature-page strings still need migration. The left navigation is explicitly configured for left alignment.
- Validation: targeted formatting, whitespace checking, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. No GUI/system-theme transition, settings persistence, tests, or Windows/Linux target build was performed.

## 2026-11-13 Android device page localization

- Localized the migrated Android device page into simplified Chinese, traditional Chinese, and English, including ADB candidate sources/states, device connection states, status summaries, loading text, and generic error messages. Candidate paths and device serial handling are unchanged; no additional device data is displayed or persisted.
- Added language-aware local versions of the long Android help guide and copied prompt in simplified Chinese, traditional Chinese, and English. The CLI command examples remain identical across the guide variants, and the prompt retains its privacy and manual-confirmation boundaries in all languages.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. No tests, ADB/device access, GUI, or Windows/Linux target build was performed.

## 2026-11-14 Unified Monitoring localization

- Localized fixed Monitoring page labels and states across CPU, memory pressure, battery, per-core usage, graphics/cooling, disks, network, process sorting and confirmation, and macOS login-item/menu-bar controls. Dynamic memory/thermal states and menu-bar metric IDs map through locale-aware display labels; persisted settings keys and operation/confirmation behavior remain unchanged. Dynamic provider diagnostics remain visible below localized status text.
- Validation: targeted Rust formatting, missing/duplicate dictionary-key checks, `git diff --check`, and locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. No tests, GUI/system-theme check, process termination, login-item operation, or Windows/Linux target build was run.

## 2026-11-14 BeagleX desktop performance overlay migration

- The unified Rust Monitoring page now has a persisted three-language toggle for the legacy 300×78 CPU/RAM/network desktop card. It uses the shared Rust monitoring snapshot, sums only valid reported interface rates (unknown remains `--`), and keeps sampling at the existing five-second interval while the overlay is enabled even if page auto-refresh is paused. New installs default to off; when the Rust preferences file is new or lacks the overlay field, macOS imports `BeagleX.desktopOverlayEnabled` from the old `com.yumore.OSXUtility` preferences domain and saves the Rust copy.
- The cross-platform egui viewport is transparent, fixed-size, always-on-top, initially inactive, and mouse-passthrough. On macOS, `objc2-app-kit` 0.3.2 (Zlib OR Apache-2.0 OR MIT) applies the nonactivating borderless style, floating level, all-Spaces/stationary/ignore-cycle behavior, clear background, no mouse events, and upper-right position within the main screen's visible frame. No upstream implementation was copied or locally modified.
- Windows and Linux use the egui/winit viewport facilities. Explicit placement is anchored to the main window on supported window systems; Wayland does not support programmatic position through this API, and window-manager handling of topmost/click-through behavior was not run. This is not evidence of Windows/Linux runtime parity.
- Validation: targeted formatter and whitespace checks plus locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. The local Rust sysroot contains only `x86_64-apple-darwin`; Windows/Linux targets, actual Spaces/focus/click-through behavior, preference import from an installed legacy app, GUI, and tests were not validated. The original Swift implementation remains until the broader repository parity audit is complete.

## 2026-11-14 BeagleX smart process suggestions

- The unified Monitoring page now shows up to five current-user processes sorted by memory when they have a valid non-self PID, a valid start time of at least one hour, use at least 400 MiB, and report finite CPU usage below 2%. This uses the complete process snapshot rather than only the existing top-30 list. It is an advisory card only; selecting a process routes through the shared confirmation dialog and the existing termination provider, which rechecks PID/start-time/name and current-user ownership before sending the platform action. There is no automatic stop action.
- The existing 24-hour memory timeline already lives in the Rust Automation page, so this migration adds only the missing suggestion card and does not duplicate history state. Labels and warning copy use simplified Chinese, traditional Chinese, and English.
- Validation: targeted rustfmt and `git diff --check` plus locked offline `cargo check --locked --offline -p app-unified --jobs 6` passed on macOS. The sysroot has no Windows/Linux target; no tests, GUI, live candidate scan, or process termination was performed. Swift remains until the full parity audit is complete.

## 2026-11-14 Monitoring system information

- The unified Rust Material Monitoring page now shows the Mac model identifier, processor, logical core count, operating-system version, and uptime in a dedicated card. The model identifier is collected with macOS `hw.model`; OS version and uptime use the shared `sysinfo` provider, while processor/core data reuse the existing snapshot. All card labels and uptime units use the Simplified Chinese, Traditional Chinese, and English dictionary.
- The existing shell continues to use egui with `app-material`, persisted System/Light/Dark theme preference, and the three-language selector. Egui's left navigation already uses a `top_down(Align::Min)` layout, which places item text at the navigation's left edge.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, GUI, OS-theme transition, Windows/Linux target build, or cross-platform uptime/model behavior was run. Original Swift remains pending the wider parity audit.

## 2026-11-14 Installed applications page localization

- The unified installed-applications page, collection selector, and macOS removal-review panel now resolve titles, navigation buttons, refresh/search/loading copy, scan counts, Sparkle and Homebrew Cask update controls/reports, collection controls, app metadata, residual categories/reasons, confirmation copy, and result counts in simplified Chinese, traditional Chinese, and English. Known platform source labels and fixed validation messages use the selected language; paths, collection/app names, versions, residual paths, and provider errors remain verbatim. Discovery, collection storage, review selection, and confirmation-gated Trash operations are unchanged.
- Validation: the three changed application UI source files passed targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6`. No tests, GUI, package update/uninstall operation, or Windows/Linux target validation was run.

## 2026-11-14 macOS uninstall history localization

- The uninstall-history panel now uses the shared language preference for its title, guidance, loading/empty states, actions, availability labels, and operation notices. Known restore-safety reasons and stored residual category names are localized in simplified Chinese, traditional Chinese, and English. Application names, paths, provider diagnostics, and item-level restore failure details remain verbatim; restore validation, destination restrictions, conflict handling, and Trash behavior are unchanged.
- Automation restore summaries preserve their existing English format and event schema.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, GUI, uninstall-history read/forget/restore operation, or Windows/Linux target validation was performed.

## 2026-11-14 Memory Automation localization

- The Rust Automation memory page now localizes threshold settings, the 24-hour memory/process charts and summaries, alert levels/messages, empty states, action headings, and the automatic/manual memory-purge confirmations in all three supported languages. Existing saved alert messages in the exact Rust-generated format are rendered in the selected language without changing the stored JSON shape. Free-form action history and dynamic errors remain verbatim; Windows scheduled-cleanup and game-mode subpanels remain separate localization work.
- Threshold normalization, persistence, five-second alert sampling, manual confirmation, and macOS authorization flow are unchanged.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, GUI, purge action, or Windows/Linux target validation was performed.

## 2026-11-14 Android upstream version check

- The unified Android Material page now offers an explicit, cancellable read-only check for the AndroidAdCleaner migration baseline (`0.3.1`). Windows keeps the existing WinHTTP implementation; macOS/Linux detect curl at fixed platform paths and invoke it without a shell, with HTTPS-only redirects, an eight-second timeout, a 64 KiB response cap, and fallback between two fixed HTTPS sources. The UI discloses that the remote server may see the public IP, sends no device/PC/installation identifiers, and never downloads or installs an update. A newer version links only to the fixed release page; completion writes only a generic success/failure automation event.
- The section uses the current app-material theme and the shared simplified/traditional Chinese/English dictionary. The app shell baseline remains egui + app-material, supports system/light/dark themes, and explicitly left-aligns sidebar navigation. Other feature-page strings are still being localized incrementally.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, GUI, network request, Windows/Linux target build, or runtime curl behavior was verified.

## 2026-11-14 Android current-page toggle scan

- The unified Android Material page now exposes the existing cross-platform `AndroidDiagnosticsProvider::ui_scan` as an explicit user action. Before scanning it revalidates the exact selected ADB path and confirms the same device remains authorized. The provider verifies that Android is unlocked and the foreground window still belongs to the same non-System-UI app, and only scrolls a recognized vertical container for at most 60 pages. It never taps controls or changes settings; the phone remains at the scan stopping position.
- Displayed labels and toggle states stay in page memory and are cleared on device change or page exit. Result lists remain bounded by the provider (128 entries/32 KiB); incomplete results are marked, failures are generic, and Automation records only completion class and aggregate page/toggle counts. Loading, cancellation, privacy, and result text use simplified/traditional Chinese and English with the shared egui + app-material theme.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --locked --offline -p app-unified --jobs 6` passed. No tests, Android device scan, GUI, Windows/Linux target build, or other-platform runtime behavior was verified.

## 2026-11-14 Cross-platform Android backup provider

- Move the Android manifest backup store into a feature-owned shared Rust crate so the unified UI can use backup create/list/inspect/verify/export/delete/open flows on Windows, macOS, and Linux. Keep Windows' existing %LOCALAPPDATA%/AntiDefender/Android/backups location and expose its existing WindowsAndroidBackupStore API as a compatibility alias while the legacy UI remains.
- Use the macOS Application Support directory and Linux XDG data directory (falling back to ~/.local/share) for new platform-native backup roots. Keep ID/schema/digest/size checks, staged manifest creation, no-overwrite behavior, and symlink/reparse-point checks. On Unix, restrict the backup directory and staging directories to owner-only access and create new backup/export files with owner-only permissions.
- Keep discovery and reading of AndroidAdCleaner's old Windows backup tree Windows-only. Expose the fixed-policy Android cleanup scanner from shared integration now that it depends on the portable backup provider; migrate its unified Material UI and backup-bound apply/restore controls as subsequent slices.
- The shared shell remains egui + app-material, with follow-system/light/dark appearance, left-aligned sidebar navigation, and simplified Chinese, traditional Chinese, and English. Continue localizing each migrated feature page.

## 2026-11-14 Unified Android component scan

- Add an explicit read-only fixed-policy component scan to the unified Android Material page. Revalidate the exact selected ADB executable and selected authorized device before reading state; do not enumerate or expose packages outside the bundled Android-cleanad allowlist.
- Show installed component kind, translated name, current enabled/suspended/disabled/unknown state, running state, and whether the fixed policy permits a later operation preview. The scan itself must not select components or change phone state.
- Show loading and cancellation while the provider reads status. Keep results in page memory and clear them when the device changes or the user leaves the page. Translate fixed labels and policy names into simplified Chinese, traditional Chinese, and English; dynamic package identifiers remain verbatim.
- Keep the page within egui + app-material and the shared system/light/dark theme. Backup previews, apply, and restore remain subsequent work.


## Android 开发者选项与调试关闭迁移（2026-11-14）

统一 Android Material 页新增显式预览与确认流程。后台按用户选定的 ADB 路径重新验证所选设备，并通过 `AndroidFinalizeProvider.plan_dev_off` 绑定设备身份、读取无线调试、开发者选项和 USB 调试状态；缺少任一可确认状态时不生成计划。执行前 provider 再次核对设备身份和三项预览状态，按无线调试、开发者选项、USB 调试的顺序关闭，前两项失败时沿用 provider 回滚。USB 调试最后写入可能使 ADB 断开；复读失败时只报告“无法确认”，不推断成功。UI 有明确风险提示、复核短语和勾选确认，任务可取消，并把隐私最小化的完成/部分/失败状态写入 Automation。

本次仅迁移旧 Rust `app-ui` 中实际可达的开发者选项关闭流程。`AndroidFinalizeProvider.plan_finish/apply_finish` 在仓库内没有 UI 调用，本次不新增返回桌面的操作；现有 stay-awake 单项恢复继续不发送 HOME。旧 `app-ui` 页面保留，待 Android 工作流和旧备份格式逐项 parity audit 后再决定退役。

## 2026-11-14 Unified Startup localization

- The unified egui + app-material Startup page now localizes its Windows, macOS, and Linux headings, descriptions, scan summaries, filters, source/impact labels, actions, confirmations, boot metrics, and generic operation outcomes in simplified Chinese, traditional Chinese, and English. Item names, commands, paths, and dynamic provider warnings/errors remain verbatim diagnostics.
- This slice changes presentation only. Startup discovery, platform selection, confirmation gates, launch-item mutations, authorization behavior, and Automation recording remain unchanged. The application baseline still supports system/light/dark themes and left-aligned navigation.
- Validation: targeted `rustfmt --check`, 105 referenced localization-key and 10 template-placeholder static checks, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, GUI, startup-item scan/mutation, or Windows/Linux target build was performed.

## 2026-11-14 Unified Windows Game Mode localization

- The Windows Game Mode panel now localizes optimization names/descriptions, categories, process-list guidance, automatic activation/recovery controls, safety confirmations, status, result summaries, generic worker failures, and fixed core configuration/snapshot validation errors in simplified Chinese, traditional Chinese, and English. Process names, timestamps, and dynamic provider error/recovery details remain verbatim; Automation history keeps its existing stable English event format.
- The UI remains egui + app-material and uses the shared theme. Game-mode configuration shape, automatic process detection, operation exclusion, recovery snapshots, and Windows provider actions are unchanged.
- Validation: targeted Rust formatting, audit of 95 referenced localization keys and 6 parameterized templates, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, GUI, Windows operation, or Windows target build was performed.

## 2026-11-14 Unified RAR single-volume reader

- Added RAR signature parsing, entry preview, and extraction to the shared Rust Archives page using `rars` 0.12.4 (Apache-2.0). The crate is configured for sequential reading only; its writer, parallel, and recovery features are disabled. Upstream source: [bitplane/rars](https://github.com/bitplane/rars); no local upstream source changes.
- RAR parsing is limited to 200,002 headers and 16 MiB of header data; extraction limits member and total output to 100 GiB and reader workspace/RAR5 dictionary size to 256 MiB. The UI reports byte progress and bridges cancellation to the reader. Existing exclusive output creation, path traversal rejection, duplicate-name rejection, and fresh-preview checks remain in force.
- This first slice accepts single-volume archives with safe Unicode-representable paths; multi-volume, split, redirection, link/special-attribute, and unsafe-name entries are rejected. LRZIP, encrypted ZIPX and vendor-specific codecs, Apple Archive, and OS default-handler registration remain open. Single-volume WIM/ESD preview and extraction have since migrated; multi-volume images remain unsupported.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, sample RAR extraction, GUI, or Windows/Linux target build/runtime check was performed.

## 2026-11-14 Unified encrypted RAR reader

- Enabled `rars` 0.12.4's encryption reader feature while keeping archive writing, parallel decoding, and recovery disabled. The unified Archives page accepts a masked, transient password for RAR preview and extraction, including encrypted headers and encrypted members; password-required and bad-password/corrupt-data states have simplified Chinese, traditional Chinese, and English text.
- Passwords use `Zeroizing<String>` in UI state and task captures, are never written to configuration or Automation history, and are cleared when the archive path changes or extraction succeeds. Encrypted member metadata prevents extraction until a password is supplied. Existing single-volume, split-volume, path, link, output, and size restrictions remain in force; failed extraction may leave partial output as documented by the existing extraction flow.
- Validation: targeted `rustfmt`, `git diff --check`, localization-key audit, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The first offline dependency resolution could not find the newly enabled `aes` source, so locked dependencies were fetched before offline validation. No tests, encrypted sample archive, GUI, or Windows/Linux target runtime was exercised.

## 2026-11-14 Unified ZIPX common-codec reader

- The Rust Archives page accepts `.zipx` through the existing `zip` 2.4.2 MIT reader and supports stored/Deflate entries plus BZIP2, Deflate64, LZMA, and Zstandard entries. These codecs are enabled through explicit Cargo features. WinZip AES entries can be decrypted with a transient password; legacy ZipCrypto and methods not implemented by this reader, including vendor-specific methods, remain unsupported and are reported as such.
- ZIPX inherits ZIP's path traversal and duplicate-name rejection, 100 GiB expanded-size ceiling, cancellation, exclusive output creation, preview revalidation, and extraction into a new directory. `.zipx` output folder naming strips the full extension. The Rust macOS package declares a ZIPX UTI so Finder file-open routing can use the existing bounded queue.
- The archive reader remains zip-rs 2.4.2 / MIT; no upstream source changes. Activated codec dependencies, versions, and licenses are listed in `LICENSES/ThirdPartyNotices.md`. Supported feature flags are documented in [zip 2.4.2 features](https://docs.rs/crate/zip/2.4.2/features), and WinZip describes ZIPX as ZIP-format extensions with advanced compression methods in its [ZIPX overview](https://kb.winzip.com/en/130326).
- Validation: targeted `rustfmt --check`, macOS package `bash -n` and generated plist validation, six ZIPX-related keys with three locale values each, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, ZIPX sample, GUI/Finder open, or Windows/Linux target build/runtime check was performed.


## 2026-11-14 Rust Finder 卸载入口

- macOS 统一 Rust 主程序改用 eframe 自有事件循环入口，并在保留 winit 启动/终止回调的前提下接收 AppKit `openURLs`。打包脚本为 `.app` 注册 `osxutility://` scheme。
- URL 仅接受卸载主机、最多 32 个 `path` 项及 `/Applications` 或当前用户 `~/Applications` 中可重新验证的直接子级 `.app` 目录；路径逐项重新验证；一个路径失效不会丢弃同一请求中其他有效应用，若清单无法重新验证部分已接收请求，页面会显示跳过数量。请求进入现有 Material 卸载审阅页，仅展示所选应用，仍需逐个检查残留并逐项确认；应用移除后重新发现清单并收缩请求列表，全部完成后提示刷新可查看完整清单。手动刷新立即恢复完整应用清单。
- Rust package 现包含独立 `finder-uninstall-extension` 可执行 target，作为 `MH_EXECUTE` Finder Sync `.appex` 注册 `/Applications` 和用户 `~/Applications` 目录，复现右键菜单、直接子级 `.app` 筛选和自定义 URL 转交；超过 32 个目标时显示禁用提示，避免与 Rust 接收端的请求上限不一致。Finder 菜单文案依 macOS 简中/繁中系统语言或英语显示。Rust `.app` 将该扩展嵌入 `Contents/PlugIns` 并以沙盒 entitlement 签名；打包脚本拒绝非 Mach-O 可执行文件，并验证扩展架构覆盖主程序架构。旧 SwiftUI app 的 Xcode `.appex` target 暂留，待 legacy entry retirement 后清理。
- 锁定离线 macOS `cargo check`、Release build、包结构和 plist 检查、父应用/扩展架构匹配、嵌套 `.appex` ad-hoc signature 验证通过。Release `.app` 位于 `dist/OSXUtility-Unified-Release-2026-11-14-Finder-Rust.app`；Cargo license collector 仍报告 46 个包缺少本地许可证文件，此 bundle 仅供本地预览。实际 Finder 回调、系统设置启用、`NSExtensionMain` 运行时加载、URL 打开和卸载 UI 尚未验收。
- 验证：定向 `rustfmt --check`、打包脚本 `bash -n`、`git diff --check`、锁定离线 `cargo check --jobs 6 -p finder-uninstall-extension`、Release build、打包 plist 检查和嵌套 `.app` 签名验证通过。Finder `.appex` 与主程序均为 x86_64，扩展 plist 声明 Finder Sync extension point 和 principal class，且含 sandbox entitlement。Release `.app` 位于 `dist/OSXUtility-Unified-Release-2026-11-14-Finder-Rust.app`；license collector 报告 46 个依赖包缺少本地许可证文件，因此该 bundle 仅供本地预览。未验证 Finder 实际加载、系统设置启用、菜单回调、URL 转交或卸载 UI；未运行测试或其他平台构建。

## 2026-11-14 Rust 下载通知偏好

- 统一 egui 设置栏新增下载完成/失败系统通知开关，并支持简体中文、繁体中文和英语。偏好沿用现有安全的原子 JSON 设置文件；缺少新字段的旧设置默认开启，以保持原有通知行为。
- 关闭后不再把下载终态事件排入桌面通知队列；下载页内事件历史和任务刷新不受影响。统一通知中心及其它通知来源仍待迁移。
- 验证：锁定离线 `cargo check --jobs 6 -p app-unified` 与 Release build 通过，打包后的 `.app` plist 和签名验证通过；`git diff --check` 通过。全包 `cargo fmt --check -p app-unified` 发现被触及大文件及多个既有模块存在历史格式差异，本次未做无关全文件重排。未运行测试或通知 UI 验收。

## 2026-11-14 Rust Archive Finder file-open

- macOS Rust `.app` 为统一归档页当前支持的格式声明 Launch Services document types，并将 ISO 保持为 alternate role；UTI extension tags 覆盖 Rust 实际支持的 ZIP/JAR/RAR/7Z/WIM/ESD/Apple Archive/ISO/TAR 与压缩格式（含复合扩展）；.aar 关联系统 com.apple.archive 类型，不接管 LRZIP 或 ZIPX 未支持的算法。
- AppKit 文件打开 delegate 只接受扩展名受 Rust 归档解析器支持的本地文件；单文件和多文件请求共享一个有序、去重的 16 项队列。Material Archives 页面显示待处理数量和“打开下一个”操作；当前归档成功解压后自动切换到下一项。双击或“打开方式”不会自动解压，仍经过预览和确认。自定义 `osxutility://` 卸载 URL 路由保持原样。
- 验证：锁定离线 macOS `cargo check`、Release build、打包后的 Info.plist 文档类型/UTI 校验、主程序和扩展架构匹配及嵌套签名验证通过。Finder 回调、Launch Services 实际分派、文件预览/解压 UI 未运行验证；未运行测试或 Windows/Linux 构建。打包目录报告 46 个依赖缺少本地许可证文件，Release bundle 仅供本地预览。

## 2026-11-14 Windows App Privacy History localization

- The existing read-only Windows app privacy history panel now uses the shared simplified Chinese, traditional Chinese, and English dictionary for scan state, capability summaries and filters, consent/status labels, record details, pagination, and empty states. Dynamic app identities, account names, timestamps, and provider diagnostics remain unchanged.
- This slice changes presentation only. Local history reads and Windows Settings launch behavior remain as before; the shared shell continues to use egui + app-material and its system/light/dark theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 39 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, privacy-history scan, or Windows target build was performed.

## 2026-11-14 Windows Privacy Shield localization

- The unified Windows Privacy Shield panel now localizes its scan/loading states, score and category summaries, controls, status labels, and all 57 fixed policy names and descriptions in simplified Chinese, traditional Chinese, and English. Search matches both the selected-language text and the original catalog text. Dynamic operating-system/provider diagnostics remain intact, and Automation history keeps its stable event format.
- The panel remains egui + app-material and retains its existing provider, scan, apply/revert, and recovery behavior.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 146 referenced/catalog-key checks across three locales and placeholders, and `git diff --check` passed. No tests, GUI, Windows privacy scan/change, or Windows target build was performed.

## 2026-11-14 Windows Kudu threat monitor localization

- The unified threat monitor now localizes its alert heading, scan cadence and readiness notices, blacklist version label, scan times, TCP/DNS summaries and table columns in simplified Chinese, traditional Chinese, and English. Cloud-provided alert text, domains, addresses, rules, and scan-time values remain intact.
- Monitoring cadence, cloud connection gating, shared-agent use, and notification timing are unchanged. The panel stays within egui + app-material and the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 28 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, live cloud connection, threat scan, or Windows target build was performed.

## 2026-11-14 Kudu Cloud breach monitor localization

- The unified breach-monitor panel now localizes connection states, privacy/loading notices, quota and subscription messages, email management, filters/sorts, breach counts, acknowledgment controls, and validation errors in simplified Chinese, traditional Chinese, and English. Sensitive event titles use a localized generic label; provider-supplied breach details, addresses, and service errors remain unchanged.
- This slice changes presentation and fixed client messages only. The session-only in-memory scope, explicit-submit email flow, connection/subscription gates, sorting, acknowledgment batching, and remote provider operations are unchanged.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 51 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, live cloud request, email mutation, acknowledgment, or Windows target build was performed.

## 2026-11-14 Kudu Cloud connection panel localization

- The unified connection card now localizes connection states, API-key entry and link/reconnect/unlink controls, unlink confirmation, threat-sharing disclosures, local-notification preference, loading/saved states, and the breach-monitor privacy note in simplified Chinese, traditional Chinese, and English. Device IDs, timestamps, cloud/provider errors, and secret values remain data/diagnostics; the key is still shown only in a password field.
- Link, reconnect, unlink, preference persistence/rollback, threat-agent gating, and Automation history behavior remain unchanged. The panel continues to use egui + app-material and the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 40 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, live cloud connection, key submission, link/unlink, or preference mutation was performed; no Windows target build was run.

## 2026-11-14 Windows security definition updater localization

- The unified definition update panel now localizes its update sequence description, Defender skip option, signature source selector, UNC path label, progress/cancel controls, status summary, component names, and fixed updater errors in simplified Chinese, traditional Chinese, and English. Provider messages, diagnostic details, and command output remain unchanged.
- Update ordering, Windows elevation checks, Defender skip semantics, cancellation, bounded output, and Automation event format are unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 27 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, update/cancel action, or Windows target build was performed.

## 2026-11-14 Windows rootkit audit localization

- The unified rootkit audit card now localizes its read-only description, runtime notice, scan/loading state, summary counts, result statuses, five check categories, five finding types, empty/unavailable states, result messages, fixed errors, and known finding-description templates in simplified Chinese, traditional Chinese, and English. Process IDs, service/startup names, Hosts lines, driver names, paths, and provider diagnostics remain data.
- The 500-finding display cap, background scan, Windows provider, warning/risk colors, and Automation event format are unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 36 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Windows audit, or Windows target build was performed.

## 2026-11-14 Windows YARA-X panel localization

- The unified YARA-X scan and maintenance cards now localize scan/path controls, loading/cancel states, scan statistics, result statuses, match-count notices, runtime/rule update controls, component labels, and the fixed success/partial/failure messages returned by the Rust provider in simplified Chinese, traditional Chinese, and English. Rule names, paths, versions, command output, and dynamic diagnostics remain data.
- The scan and rule update providers, 300-row UI cap, 12,000-character output cap, cancellation, validation, and Automation event names/history remain unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 49 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Windows scan/update/cancel operation, or Windows target build was performed.

## 2026-11-14 Windows engine preferences localization

- The unified engine-preferences panel now localizes its scan/package-manager defaults, readiness refresh controls and statuses, save/loading state, pause notice, summaries, and fixed errors in simplified Chinese, traditional Chinese, and English. Scanner readiness details and package-manager diagnostics remain provider data.
- Saved preference values, default selection, async persistence and rollback, readiness refresh behavior, and package/uninstall operation gating are unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 21 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Windows settings change, readiness refresh, or Windows target build was performed.

## 2026-11-14 Windows combined security scan localization

- The unified combined-scan panel now localizes engine selection, Defender scan levels and advanced options, definition policy/source, custom path controls, progress stages, result/status summaries, update steps, retained-finding counts, and fixed combined-scan outcomes/errors in simplified Chinese, traditional Chinese, and English. Dynamic engine messages, paths, findings, and provider diagnostics remain unchanged.
- Engine order, administrator requirement, update-before-scan policy, Defender remediation settings, cancellation, progress events, 100-finding display caps, and Automation event history remain unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 79 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Windows scan/update/cancel operation, or Windows target build was performed.

## 2026-11-14 Windows Defender operations localization

- The unified Defender scan and management panel now localizes scan levels/options, signature sources, progress/status summaries, all 12 management command labels, confirmation and safety prompts, result summaries, fixed scan messages, and fixed management validation errors in simplified Chinese, traditional Chinese, and English. PowerShell/provider diagnostics and command output remain unchanged.
- Scan configuration, Defender command arguments, apply/confirmation requirement, cancellation, read-only vs state-changing gating, bounded output, and Automation action names/history remain unchanged. The panel remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, targeted Rust formatting, 90 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Defender scan, signature update, management command, or Windows target build was performed.

## 2026-11-14 Windows Defender status card localization

- The Defender status card now localizes refresh/loading labels, service/antivirus/real-time protection states, signature version, and last quick/full scan age in simplified Chinese, traditional Chinese, and English. Provider unavailability reasons and version values remain data.
- Status refresh timing, lazy initial load, and read-only behavior are unchanged. The card remains egui + app-material and uses the shared theme.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, eight referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, Defender status refresh, or Windows target build was performed.

## 2026-11-14 ClamAV security UI localization

- The unified ClamAV panel now localizes official and TwinClams signature updates, scheduled scan controls, target scanning, scan statuses and summaries, threat/quarantine controls, and the quarantine confirmation dialog in simplified Chinese, traditional Chinese, and English. Paths, detected names, ClamAV output, and provider errors remain data.
- Scan scheduling, the BSD-licensed TwinClams source link, scan limits, 50-threat display cap, re-scan and file/path fingerprint checks before moving an item to Trash, and operation gating are unchanged. The panel remains egui + app-material and uses the shared language and theme settings.
- Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, 50 referenced-key/three-locale/placeholder checks, and `git diff --check` passed. No tests, GUI, ClamAV/signature operations, quarantine action, or Windows target build was performed.

## 2026-11-14 BeagleX audit panels localization

- The macOS security page now localizes the composite audit and its schedule, process-visibility comparison, unsigned network-process review, sensitive-permission audit, launch-item signature review, Machunt audit, and known malware path-marker scan in simplified Chinese, traditional Chinese, and English. Fixed section names/statuses use translated labels; findings, paths, TCC/provider details, notes, and diagnostics remain raw data.
- Read-only checks, schedule persistence, operation gating, safety limits, result ordering, and finding limits are unchanged. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, 80 referenced-key/three-locale/placeholder checks, duplicate-key scan, and `git diff --check` passed. No tests, GUI, macOS security audit, or Windows target build was performed.

## 2026-11-14 Windows package manager UI localization

- The unified Windows package page now localizes scan and refresh states, manager availability/outdated counts, exact-ID installation, update inventory, and scan/update/install/uninstall confirmation dialogs in simplified Chinese, traditional Chinese, and English. Package IDs, sources, manager names, and provider diagnostics remain data.
- Manager selection, ID/source validation, installed-package checks, scan and mutation confirmations, administrator/operation gating, and package-manager behavior are unchanged. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, 37 referenced-key/three-locale/placeholder checks, duplicate-key scan, and `git diff --check` passed. No tests, GUI, WinGet/package-manager operation, or Windows target build was performed.

## 2026-11-14 App Store and Linux package UI localization

- The App Store and Linux package views now localize search/install/update controls, installed-package inventory, progress and empty states, authorization dialogs, and operation summaries in simplified Chinese, traditional Chinese, and English. App names, package names, versions, IDs, sources, and provider results remain data.
- App Store authentication/install rules, Linux manager detection, `pkexec` authorization, Pacman full-system-upgrade handling, package validation, and operation confirmation are unchanged. Review also filled a missing localized label for the App Store `Get` action. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, 50 referenced-key/three-locale/placeholder checks, duplicate-key scan, and `git diff --check` passed. No tests, GUI, App Store operation, Linux package operation, or Windows target build was performed.

## 2026-11-14 MacPorts package UI localization

- The MacPorts page now localizes source settings and previews, refresh/search controls, installed/outdated inventory, install queue, self-update, batch upgrades, and operation confirmation dialogs in simplified Chinese, traditional Chinese, and English. Port names, versions, source URLs, summaries, and provider diagnostics remain data.
- Source backup/preview and apply checks, administrator authorization, queue limits, per-operation confirmation, cache cleanup, and batch-upgrade planning are unchanged. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, referenced-key/three-locale/placeholder audit, duplicate-key scan, and `git diff --check` passed. No tests, GUI, MacPorts command, source modification, package operation, or Windows target build was performed.

## 2026-11-14 Homebrew package UI localization

- The Homebrew page now localizes runtime preparation/availability, metadata refresh, installed and outdated inventory, package selection, catalog search, Formula/Cask labels, operation progress, and per-package/batch/metadata confirmation dialogs in simplified Chinese, traditional Chinese, and English. Package names, versions, Homebrew output, and provider diagnostics remain data.
- Package validation, installed-inventory rechecks, operation-idle gates, update planning, `--zap`/`--greedy` behavior, and confirmation requirements are unchanged. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, 179 UI translation-key references, all 43 Homebrew entries' locale and placeholder checks, duplicate-key scan, scoped Homebrew formatting review, and `git diff --check` passed. The whole `packages_ui.rs` rustfmt check still reports pre-existing formatting differences in other package sections; those unrelated sections were not reformatted. No tests, GUI, Homebrew command, package operation, or Windows target build was performed.

## 2026-11-14 Windows software uninstaller UI localization

- The Windows software-uninstaller page now localizes inventory/search/sort labels, operation progress, selected-item summaries, uninstall confirmations, leftover categories and risk levels, quarantine/restore controls, relative launch dates, and async completion summaries in simplified Chinese, traditional Chinese, and English. Installed application metadata, paths, provider diagnostics, and risk reasons remain data.
- Inventory filtering, page limits, shared-component protections, exact high-risk confirmation tokens, standard-uninstaller invocation, leftover rechecks, restorable quarantine manifests, and restore behavior are unchanged. Validation: locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, referenced-key/three-locale/placeholder audit, duplicate-key scan, `rustfmt --check` on the three uninstaller modules, and `git diff --check` passed. No tests, GUI, uninstall/quarantine/restore operation, or Windows target build was performed.

## 2026-11-14 Windows 11 upgrade compatibility migration

- The legacy Win11 Upgrade page now has a unified Windows-only egui + app-material System navigation entry. It reuses the existing app-core contract and Windows registry provider for explicit read-only preflight, confirmed TPM/CPU compatibility-value apply, and confirmed restore by journal run ID. Apply still requires the exact `ALLOW-WIN11-COMPAT-BYPASS` phrase; restore still requires `RESTORE-WIN11-COMPATIBILITY`. Windows Update only opens after the setting is written and verified; no upgrade is installed or launched automatically.
- The page reports administrator status and the exact registry snapshot before the user requests it, retains provider outcome details and restore journal data, writes generic status-only Automation history, and participates in the Windows operation lock. Fixed labels, safety guidance, status, and history support simplified Chinese, traditional Chinese, and English. Windows-only UI/polling code is not target-compiled on this macOS host; no tests, registry mutation, Windows Update launch, or GUI run was performed.

## 2026-11-14 Windows battery lifecycle metrics

- Windows Monitoring now reads health and cycle count from the system battery device through SetupAPI and the documented read-only `IOCTL_BATTERY_QUERY_INFORMATION` interface. Health is calculated from `FullChargedCapacity / DesignedCapacity` only when the device reports absolute capacity values; a zero cycle count or unsupported field remains unavailable. Results are cached for 30 seconds. See [Microsoft battery-device enumeration](https://learn.microsoft.com/en-us/windows/win32/power/enumerating-battery-devices) and [`BATTERY_INFORMATION`](https://learn.microsoft.com/en-us/windows/win32/power/battery-information-str).
- Validation: targeted rustfmt, locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified`, and a temporary offline compile of the Windows battery module against the repository's `windows 0.48.0` bindings passed. The host has no Windows standard-library target, and no Windows device/runtime reading was performed. Wired/compressed memory classification remains outstanding.

## 2026-11-14 C 盘深度清理统一入口

- 将旧 Rust `app-ui` 的分阶段 C 盘清理面板接入统一 Cleanup Material 卡片，并复用 `app-core` 清理计划、审计、系统维护授权和 Windows provider。进入时启动 DryRun 预览，默认关闭 Unattended 和 Dev；候选默认不选中，阶段、系统命令和隔离动作继续逐项确认。运行结果进入统一 Automation 历史，面板参与全局清理操作锁。
- 清理面板的固定导航、说明、阶段、确认、动作和摘要新增简中/繁中/英语映射。macOS 主机端锁定离线 `cargo check --locked --offline --jobs 6 -p app-unified` 与 `git diff --check` 通过；Windows provider 工厂及 Windows 路由受目标平台条件编译，本机缺少 Windows Rust 标准库，未完成 Windows target 编译。未运行清理、测试或 GUI 验收；整体 Rust 功能迁移仍在进行。

## 2026-11-14 Kudu 全局设置统一入口

- 统一 System 页面现提供 Kudu 清理近期文件保护、清理前关闭浏览器、逐文件日志保留、计划任务回收站保护、全局排除规则、备份目录及注册表备份模式。继续复用现有加密配置 provider 和 core 校验；Cloud 威胁共享与本机通知已在 Security 页展示，不重复添加。
- 配置读取/更新在后台执行；坏配置不会以默认值替代或写入，目录选择验证现存绝对目录，排除项继续通过 core 校验。固定文案遵循简中/繁中/英语并使用统一 Material 卡片；编辑会等待清理、安全和软件操作结束。Windows 专属 provider/路由因本机缺少 Windows Rust target 未编译或运行。

## 2026-11-14 WIM/ESD 归档格式 Rust 迁移

- 统一 Archives 页新增 `.wim` 和 `.esd` 预览、解压，使用 `burnout-wim` 3.4.1 的 Rust XPRESS、LZX、LZMS 解码。归档内每个镜像分别写入 `Image-{序号}-{镜像名}` 子目录，保留多镜像内容；单卷/单文件、最多 64 镜像、100,000 条目、100 GiB 解压总量。
- 解码前检查资源偏移、分块表、分块大小及展开边界；元数据解析前预扫描条目数、路径深度和累计路径长度，限制解析器的内存放大。拒绝跨卷资源、重解析点、命名备用数据流、危险/重复路径及文件/目录路径冲突。错误和说明遵循共享 egui + app-material、简体/繁体/英语约束。macOS bundle 增加 WIM/ESD UTI 和 Finder 路由。
- 依赖与 MIT 许可已记录。锁定离线 macOS `cargo check --offline --jobs 6 -p app-unified` 通过；没有执行测试或实际 WIM/ESD 样例，也未完成 Windows/Linux 目标、GUI 或 Finder 验收。多卷、重解析点及命名备用数据流继续列为不支持的格式差异。

## 2026-11-14 ZIP/ZIPX AES 加密条目读取

- 统一 Archives 页为 ZIP/ZIPX/JAR 启用 `zip` 2.4.2 的 `aes-crypto`，支持 WinZip AES 解密；旧式 ZipCrypto 和多磁盘归档仍明确拒绝。密码复用现有 `Zeroizing<String>` 状态，不写入配置或 Automation 历史。ZIP AES 功能及依赖见 [`zip 2.4.2` feature flags](https://docs.rs/crate/zip/2.4.2/features) 和 [`ZipArchive::by_index_decrypt`](https://docs.rs/zip/2.4.2/zip/read/struct.ZipArchive.html#method.by_index_decrypt)。
- AES 解密输出先写入系统临时目录下的私有独占子目录；Unix 目录/文件权限分别为 `0700`/`0600`。完整读取到 EOF 并完成末尾认证后，才创建最终文件并发布；认证或读取失败时临时明文文件由清理器移除。因 `zip` 2.4.2 对零长度 AES 密文不执行末尾 HMAC 检查，预览会拒绝无加密载荷的 AES 条目。界面在 AES 密码框附近明确显示上游 caveat：该 API 的加密实现未经过正确性审查，密码可能泄露；错误和格式说明支持简中/繁中/英语。
- 相关依赖及版本、许可证和上游仓库已记录于 `LICENSES/ThirdPartyNotices.md`；Cargo license collector 会将这些 crate 自带的许可证文件收入 macOS app bundle。未修改上游源代码。
- 验证：定向 `rustfmt --check`、全部新增/引用的三语键检查、`git diff --check` 和锁定离线 macOS `cargo check` 通过。未运行测试、加密样例、GUI、Windows/Linux 目标编译或运行。AES 密码实现仍受上游未审查警告约束；LRZIP、RAR/WIM 多卷和未实现 ZIPX codec 仍未迁移。


## 2026-11-14 Rust Apple Archive 读取与解压

- Unified Archives 识别 `.aar` 并在 macOS 上通过运行时加载系统 Apple Archive 动态库执行流式预览和解压；Windows/Linux 与缺少系统框架或所需符号的 macOS 版本返回本地化的不可用提示。macOS bundle 注册系统 `com.apple.archive` document type，使已支持的 `.aar` 可进入 Finder 文件打开队列。
- 预览和解压共用条目计划并在执行前重新解析比对；限制条目、头字段、单条及累计路径、元数据 blob 和展开总量，按块读写并响应取消。只提取普通文件和目录，拒绝符号/硬链接、特殊条目、危险或冲突路径；忽略 ACL/xattr 等旁路元数据，不恢复属主和权限。
- 使用系统 Apple Archive stream API（macOS 11+），通过 `dlopen` / `dlsym` 在运行时检测，不为 Windows/Linux 链接 Apple 框架。错误和格式说明进入简体中文、繁体中文、英语词典，页面继续使用 egui + app-material、系统/浅色/深色主题和左对齐导航。
- 验证：锁定离线 macOS `cargo check --jobs 6`、定向 `rustfmt --check`、打包脚本 `bash -n`、两份内嵌 plist 解析和 `.aar` document type 检查、23 个 AAR 三语键引用、`git diff --check` 均通过；运行时 `ctypes.CDLL` 加载成功并找到全部 15 个所需符号。未运行测试、真实 `.aar` 样例、Finder/GUI 操作或 Windows/Linux 目标验证。全工程 Rust 迁移仍在进行。


### 2026-11-14 macOS 归档默认打开应用迁入 Rust

- 统一 Archives 页新增 macOS 专属“设为默认打开应用”操作，通过 `NSWorkspace.setDefaultApplicationAtURL` 逐项请求当前 Rust 已支持、且 bundle 已声明的 22 种归档 UTI；检测并跳过已由当前 app 处理的类型，逐项等待系统回调；未识别的 UTI 记为失败后继续，macOS 拒绝某项时停止后续确认并显示该格式。ISO 仍使用 alternate role，不加入默认处理程序列表。Windows/Linux 不显示该入口。
- 固定操作文案支持简体中文、繁体中文、英语；进度与结果只包含格式名称和计数。没有改动归档解析、解压、文件打开队列或默认类型声明。
- 验证与限制见同日 Rust integration logger；实际 macOS 系统确认、Launch Services 结果和 Finder 分派仍需在设备上验收。全工程 Rust 迁移仍在进行。

## 2026-11-15 Windows Kudu 计划任务迁入统一 Automation

- 统一 Automation 页接入旧 Kudu 本地计划存储、Windows 条件调度器和原工作流运行器。保留 10 项上限、9 类旧版可选任务、每周/每日/每月预设、清理子类别范围、AC/空闲/游戏模式/时间窗口/磁盘空间条件、错过运行策略、自动应用警告、启停/复制/编辑/删除/确认立即运行及运行状态刷新。计划仍仅在主程序进程运行时执行，且只使用已有 Windows provider 执行任务。
- 调度工作参与 Cleanup、安全、软件与系统操作锁；保存和运行请求在后台完成。新增面板使用 app-material 卡片，并将固定 UI、状态和执行器消息映射到简中/繁中/英语，动态名称与 provider 诊断保留原始数据。旧 runner 源码由统一入口直接复用，避免复制两份任务执行业务逻辑。
- 验证：新增面板定向 rustfmt、计划页面 112 个词典引用的三语/占位符静态审计、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。本机没有 Windows 标准库目标，因此 Windows 专属面板、路由和 provider 绑定未由本次 Cargo 检查覆盖；未运行测试、GUI、计划配置写入或实际维护任务。全工程 Rust 迁移仍在进行，Windows 发布入口仍需待整体功能对齐后再切换。


## 2026-11-15 统一版 Activity 操作记录页

- 统一侧边栏新增 Activity 入口，显示最多 40 条最新持久化操作摘要、目标、详情和时间，并保留 Automation 页面原有记录。
- 页面固定文案支持简中、繁中和英语；当 Automation 状态读取失败时显示现有错误信息。该入口当前复用统一版已记录的操作历史，不代表旧版所有后台任务都已接入统一的实时任务事件中心；功能对照仍需继续。

## 2026-11-15 WindowsClear 页面迁入统一 Cleanup

- WindowsClear 现以 Windows 专属 Rust Material 子标签接入统一 Cleanup，复用 `app-core::windows_clear` 与已有 `app-platform-windows` 扫描、迁移、设置及进程 provider。保留可编辑来源、并发复制设置、10% 一级目录候选筛选、扫描不完整状态、占用进程预览/受保护进程屏蔽、重新核验身份后结束进程树、迁移暂停/当前目录完成后停止、明确说明同路径覆盖及失败时目标部分更新风险的合并警告、精确迁移确认、历史单项/批次还原及精确删除确认。更改待结束进程选择会清除之前的处置确认。
- 扫描、迁移、还原、锁定扫描和进程处置均后台运行并参与 Cleanup/Security/Windows 软件操作互斥；操作状态在切换页面时仍持续轮询。候选或目标变化会清除相关过期确认；迁移期间的历史刷新会排队等待初次读取结束。
- 固定 UI 与错误框架支持简中、繁中和英语。原 `app-ui` 页面与 Windows 发行入口在整体功能对齐前继续保留。
- 验证：59 个面板词条及 2 个 Cleanup 子标签/概览词条的三语值与占位符静态审计通过；定向 `rustfmt`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过。另在临时去除模块平台 gate 并替换 Windows provider 构造器后，对面板 UI/状态逻辑完成 macOS 主机类型检查。该检查不覆盖 Windows provider 构造、`cfg(windows)` 子标签路由或 Windows API；本机没有 `rustup`/Windows target，未运行测试、Windows 构建、GUI或真实迁移/还原。

## 2026-11-15 Activity 任务事件流首批接入

- `app-unified` 新增基于 `app-core::event::TaskEvent` 的共享任务中心，在主循环接收开始、进度、完成和失败事件，刷新运行时长并保留最多 100 条本次会话内的完成快照；Activity 页展示最多 40 条任务，同时保留原有持久化用户操作历史。
- 跨平台已安装应用扫描及 WindowsClear 的候选扫描、目录占用检查、进程树处置、迁移、单项/批次还原现已上报任务事件；迁移进度按复制字节更新并限制重复事件频率。新增任务状态、阶段、耗时及摘要文案支持简中、繁中和英语。其余统一页面的后台操作尚未逐项接入；任务快照目前仅保留在当前进程会话中。
- 验证：31 个任务文案键的三语值和占位符静态审计、定向 `rustfmt`、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过。另临时解除 WindowsClear 面板平台门控并替换 provider 构造，完成该面板和任务事件接线的宿主类型检查；此检查不验证 Windows provider 或 Windows API。未运行测试、GUI或真实系统操作。

## 2026-11-15 归档任务事件接入

- Archives 页的归档预览、压缩输入预检、归档解压和 ZIP/TAR.GZ 创建现接入共享 Activity 任务流；预览结果显示条目/文件数量，解压和压缩从现有进度快照汇报百分比、阶段、运行时长及终态。任务轮询持续到完成，即使切换页面也会更新 Activity。
- 解压和压缩继续使用原页面取消令牌及原有安全执行路径。WinZip AES 支持、既有 API 风险提示、认证完成后发布输出和零长度 AES 条目拒绝行为均保留；本次未调整 AES 实现。
- 验证：27 个 Activity 任务词条的三语值和占位符静态审计、语言叶文件 `rustfmt --check`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。单体 `main.rs` 的 rustfmt 检查会格式化大量未改动模块，因此未对其执行全文件格式化；编译已覆盖本次主程序改动。未运行测试、GUI、归档样例或真实压缩/解压。

## 2026-11-15 Hosts Activity 任务事件接入

- Hosts 来源预览、系统 Hosts 更新和托管区块完整性检查现报告开始、阶段、运行时长和终态；预览摘要复用现有冲突/应用/替换计数。完整性发现状态会按简中/繁中/英语显示，并保留为成功完成的检查结果。
- 更新操作继续复用原备份、权限授权、内容复核与写入实现；没有改变系统 Hosts 处理逻辑。worker 意外断开时，Hosts 面板和 Activity 均收到三语错误状态。
- 验证：35 个 Activity 任务词条的三语值和占位符静态审计、语言叶文件 `rustfmt --check`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI、真实 Hosts 下载或系统文件更新。

## 2026-11-15 Activity 任务取消控制

- Activity 为带有实际共享取消令牌的运行中任务提供“取消任务”按钮；目前覆盖归档解压/压缩和 WindowsClear 迁移/目录占用检查。取消请求状态在操作响应前持续显示，任务完成或失败时从注册表移除令牌。无取消令牌的任务不再声明可取消。
- Archives 复用 `app-core::CancellationToken`，WindowsClear 沿用同一令牌实现；各业务操作仍通过原来的检查点处理取消，Activity 只发出请求，不执行文件或系统更改。
- 验证：37 个 Activity 任务词条的三语值和占位符静态审计、相关叶文件定向 `rustfmt --check`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未从 GUI 发起取消或运行测试。

## 2026-11-15 Sparkle 更新 Activity 接入

- macOS 签名应用更新安装现向共享 Activity 任务流报告开始、百分比进度、运行时长和成功/失败终态；保留原应用页的进度与日志显示。
- Activity 摘要只包含通用任务名称和结果，不包含安装路径、更新日志或错误详情。任务标题、阶段和终态文案支持简中、繁中和英语。
- 验证：4 个新增任务词条均有三语值；Sparkle 安装/轮询方法片段及语言叶文件的 `rustfmt --check`、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。主程序全文件格式化会重排大量与本次无关的旧代码，因此仅格式检查本次方法片段。未运行测试、GUI或真实更新安装。

## 2026-11-15 Homebrew Cask 更新扫描 Activity 接入

- macOS Homebrew Cask 更新扫描现进入共享 Activity，报告开始阶段、运行时长、检查/更新/错误计数及成功、部分完成或失败终态；原应用页扫描结果和诊断保持不变。
- Activity 仅显示计数，不复制 Homebrew 错误输出、应用路径或 Cask 名称。固定任务文案支持简中、繁中和英语。
- 验证：3 个新增任务词条的三语值和占位符审计、Activity 启动/完成方法片段与语言叶文件 `rustfmt --check`、`git diff --check` 及锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 均通过。未运行测试、GUI或 Homebrew 命令。

## 2026-11-15 Sparkle 更新源扫描 Activity 接入

- macOS Sparkle 更新源扫描现进入共享 Activity，报告开始阶段、运行时长，以及已检查、当前版本、可更新、失败和跳过数量；按有效检查与跳过结果区分成功、部分完成和失败。
- Activity 只记录数量摘要，不包含应用名称、更新源 URL、错误原因或下载链接。更新页原有报告和错误详情不变。
- 验证：3 个新增任务词条均通过三语占位符审计；Sparkle 检查/轮询方法片段和语言叶文件 `rustfmt --check`、`git diff --check` 及锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI或实际更新源请求。

## 2026-11-15 Homebrew 元数据更新 Activity 接入

- 用户确认启动 Homebrew 元数据更新后，操作现进入共享 Activity，显示阶段、运行时长和成功/失败终态；worker 意外断开也记录失败。
- Activity 不复制 Homebrew 命令输出或诊断；原软件包页继续显示命令结果并在结束后刷新清单。任务文案支持简中、繁中和英语。
- 验证：4 个新增任务词条通过三语值/占位符审计；Homebrew 更新/轮询方法片段与语言叶文件 `rustfmt --check`、`git diff --check` 及锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI或 Homebrew 更新命令。

## 2026-11-15 Homebrew 软件包操作 Activity 接入

- 经确认的单项安装/升级/卸载、批量升级和批量卸载现进入共享 Activity，显示本地化操作类型、执行阶段、耗时与成功/失败终态；worker 意外断开也结束任务。
- Activity 不写入软件包名、Homebrew 命令输出或诊断。原软件包页结果和操作后清单刷新保持不变。
- 验证：8 个新任务词条三语值审计、定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；仅有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI或软件包操作。


## 2026-11-15 Unified multi-volume RAR extraction

- Expanded the existing Rust Archives reader using the already pinned `rars` 0.12.4 API. It accepts `.part1.rar` sets and legacy `.rar` plus `.r00` naming; select the first part and keep all parts beside one another. The upstream project documents volume archive naming in its [RAR volume example](https://github.com/bitplane/rars#install).
- The volume set is capped at 64 files and 1 TiB of combined input. Header count and bytes are divided across the detected set, preserving the existing 200,002 header / 16 MiB aggregate ceilings; decoded output remains capped at 100 GiB. Missing, out-of-order, incompatible, unsafe, or non-regular parts are rejected.
- Split fragments are folded into logical entries through `rars::volume_members`; the existing path, duplicate, link/redirection, special-file, encryption, progress, cancellation, and exclusive-output checks apply to the combined entries. Extraction reopens and revalidates the volume paths and manifest before writing. Volume-based output folders use the common archive basename.
- Password handling is unchanged. WinZip AES remains enabled under the user's accepted current `zip` API risk, with its existing warning, staging, authentication-before-publication, and empty-payload rejection behavior.
- Validation: targeted `rustfmt --check` for the archive/provider leaves, a three-language audit of all 17 referenced RAR error keys, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, sample RAR extraction, GUI, or Windows/Linux target validation was run.

## 2026-11-15 Windows App Space localization

- Complete the unified Windows application cache page's fixed interface, progress, result, receipt, and native-maintenance impact text in Simplified Chinese, Traditional Chinese, and English.
- Keep application names, target names, file paths, provider diagnostics/output, and the exact provider-required confirmation phrase intact as runtime data.
- Report application-cache scanning, recycling, and native maintenance through the shared Activity task stream. Scanning and maintenance retain their existing cancellation tokens; activity summaries contain counts/bytes rather than paths or provider output.
- Validate all referenced locale keys and placeholder sets, format the touched Rust leaves, run `git diff --check`, and compile the host-supported `app-unified` target. Windows UI compilation and runtime appearance remain unverified on this macOS host.

## 2026-11-15 Windows Process Management Activity integration

- The unified Process Management page reports process/open-resource searches, confirmed process-tree termination, high-resource scans including candidate-directory/persistence-reference previews, and confirmed candidate remediation to the shared Activity stream. Tasks show localized stages, elapsed time, terminal status, and count-only summaries.
- Search shares its existing cancellation token with Activity. High-resource scans use a shared token for directory previews and forward Activity cancellation to the scanner's existing `cancel()` API while sampling. Process termination and confirmed remediation remain non-cancellable because their providers expose no cancellation handle; existing confirmations, identity checks, and protected-process handling are unchanged.
- Activity summaries contain counts only and exclude search terms, process names, paths, persistence-reference locations, and provider diagnostics. Remediation summaries report terminated processes, removed references/directories, and failed steps.
- Validation: 16 process-management task keys have three translations with matching placeholders; targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The cross-platform panel modules were type-checked by this host build; Windows-only routing, concrete providers, and runtime behavior remain unverified. No tests or process operations were run.

## 2026-11-15 Windows Release GUI entry

- `BuildRust.ps1 -Action Release` and the Rust deployment orchestrator now compile `app-unified` with `app-cli`; the deployer still publishes the GUI as `AntiDefender.exe`. The unified Windows window title, release subsystem setting, and MinGW `windres` icon resource are configured in `app-unified`.
- The legacy `app-ui` crate remains available for source comparison and Android old-data compatibility review, but is no longer the Windows Release GUI target.
- Validation: locked offline macOS `cargo check -p app-unified` passed; `cargo build --release -p app-unified -p finder-uninstall-extension` passed and produced both binaries. `cargo check -p app-unified -p app-cli` was also attempted, but the host build failed inside `app-platform-windows` on existing Windows-only APIs and a duplicate host-visible function; it does not validate the Windows target. This machine has no `x86_64-pc-windows-gnu` Rust target. Windows Release compilation, deployment, GUI behavior, and tests remain unverified.

## 2026-11-15 Unified source ownership cleanup

- Moved the Kudu engine-preference model from the legacy UI crate into `app-core`; both UI crates now consume the same core contract.
- Moved the Kudu schedule runner's canonical Rust source into `app-unified`; the legacy `app-ui` crate references that same file for source compatibility. `app-unified` no longer imports any source file from `app-ui`.
- Validation: targeted formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. Windows-only schedule-provider wiring and the legacy Windows crate are not compiled on this host; no tests or schedule operations were run.

## 2026-11-15 Legacy source cleanup scope

- Removed the unreferenced C# launcher/terminal source group (`AntiDefenderEngineLauncher`, its PowerShell bootstrap, ConPTY host, terminal control, and generated assembly attributes). The active Windows release path builds and deploys the Rust `app-cli` release tool; no C# project or solution is tracked.
- Kept the C# sources still loaded by PowerShell process-management compatibility flows: `AntiDefenderOpenFileResourceEnumerator`, `AntiDefenderTheme`, `AntiDefenderMaterialForm`, and `AntiDefenderMaterialDialog`.
- As of 2026-11-16, the retired Swift app entry point and completed Cleanup, Downloads, Hosts, Screenshots, Archives, self-update, Applications UI, standalone ClamAV UI, and BeagleX/ClamAV security scan chain have Rust replacements. Applications, MacPorts, Monitoring, and Automation still retain Swift models/services with references from unfinished legacy call paths; continue removing them file by file after their callers migrate. The Swift `BeagleXAlertEvent` compatibility model remains referenced by the legacy Automation manager. No product Xcode project/workspace is tracked; the tracked Xcode fixture is inside Cargo's vendored test sources. The three tracked Cleaner Plus Python files remain while its full workflows undergo parity migration; the Rule Store, rule management, and rule-driven cleanup are now in Rust. No product C# source remains. Three Swift examples under `runtimes/toolchains` are vendored third-party test fixtures, not product code.

## 2026-11-15 Kudu Malware Protection localization

- Localized the Windows Kudu Malware Protection panel's fixed controls, scan/quarantine/allowlist descriptions, confirmation dialogs, severity and detection-source labels, and result summaries for Simplified Chinese, Traditional Chinese, and English.
- Kept exact confirmation phrases, filenames, paths, and scanner/provider diagnostics intact. The locale catalog covers all referenced fixed-copy keys with matching placeholders.
- Validation: targeted `rustfmt --check`, `git diff --check`, a 103-key three-locale placeholder audit, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The shared panel module compiled on macOS; Windows-only route/provider wiring remains target-unverified. No tests, scans, or quarantine operations were run.

## 2026-11-15 Windows System Audit unified integration

- Reconnected the existing Windows read-only system audit providers and report writer to the unified egui overview. Users can run an inspection without writing reports or explicitly choose a second action that saves JSON, Markdown, and installed-application CSV reports under the existing report root.
- The unified panel presents system resources, Defender and Windows version status, installed-application migration counts, cleanup-candidate counts/bytes, scan diagnostics, and bounded detail lists (500 installed applications; 200 migration candidates and cleanup files). App install locations and migration source/target paths reuse the core user-profile redaction. The audit only reads system state; cleanup candidates remain previews and no files are moved or deleted. Activity receives localized task title, stage, and terminal outcome without report paths or candidate details.
- Added Simplified Chinese, Traditional Chinese, and English fixed panel and Activity copy. Provider diagnostics and category identifiers remain dynamic data.
- Validation: 67 UI locale references were checked for three variants and matching placeholder sets; targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The shared panel compiled on macOS, but Windows-only provider wiring and report output were not target-compiled or run. No tests, audit scan, report write, or GUI interaction was performed.

## 2026-11-16 已迁移 Archives Swift 源码清理

- Rust `app-unified` 已提供归档预览、解压与压缩、取消、默认打开处理及现有格式支持；删除仅在旧 Swift Archives 模块内部互相调用的 5 个模型/服务源文件。静态检索未发现产品代码中的旧 `OSXUnzip*` 类型引用。
- 清理后产品源码为 80 个 Swift、3 个 Cleaner Plus Python、0 个 C#。Cleaner Plus 整套旧 UI/工作流仍有未迁移部分；Cargo 工具链中的第三方 Python/Swift 文件不是产品源码。
- 验证：删除范围和产品源码引用静态检查、`git diff --check` 通过；未运行构建、测试、GUI、归档样例或跨平台实机验收。

## 2026-11-15 Windows Rootkit Audit Activity integration

- The unified Windows Rootkit Heuristic Audit now publishes a localized Activity start/stage and a typed terminal status. The shared Activity page reports its running state and elapsed time while the existing read-only scan runs.
- The provider returns one synchronous aggregate result and has no incremental progress or cancellation contract. Activity therefore reports a fixed stage and a count-only summary for checks/findings; it excludes finding names, paths, descriptions, and provider diagnostics. Detailed findings remain on the Security page, and the existing Automation action behavior is unchanged.
- Added Simplified Chinese, Traditional Chinese, and English Activity labels. Windows-only imports remain target-gated.
- Validation: the four new Activity keys have three translations with matching placeholder sets; targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. The cross-platform panel source compiled on macOS, but Windows-only route/provider wiring and runtime behavior were not validated. No tests or rootkit scan were run.

## 2026-11-15 pi-rust chat theme persistence

- Persist the selected pi-rust Markdown theme name in the existing cross-platform UI preferences file, restore it when that theme is discovered in chat, and keep the Material choice independent from the app's System/Light/Dark appearance.
- If a saved theme is unavailable, retain the preference and show a localized notice while rendering with Material. Report local preference write failures without hiding the in-session selection.
- Simplified Chinese, Traditional Chinese, and English cover both unavailable-theme and save-failure notices. Windows/Linux file-theme runtime behavior remains to be verified on those platforms.
- Validation: targeted `rustfmt --check`, a three-locale key audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, file-theme runtime, or Windows/Linux builds were run.

## 2026-11-15 pi-rust HTTP proxy setting

- Expose the pinned `httpProxy` session setting in Material Agent Settings, validate it through pi-rust's HTTP client-builder path, and allow clearing it. The field masks credentials by default and documents that proxy credentials are stored in the local pi-rust settings file.
- Honor pi-rust's protocol-specific environment-variable precedence and explain that changing the saved proxy requires an app restart because the upstream session applies it through process environment variables.
- Localize the proxy controls and status in Simplified Chinese, Traditional Chinese, and English. Windows/Linux runtime behavior and real proxy connectivity remain unverified.
- Validation: targeted `rustfmt --check`, a seven-key three-language audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, proxy connection, or Windows/Linux builds were run.

## 2026-11-15 pi-rust Bash command prefix setting

- Expose the pinned `shellCommandPrefix` setting in Material Agent Settings. The value is prepended to each Bash tool command by pi-rust; saving persists the setting and asks the app to reconnect or start a new session before it takes effect.
- The UI supports multiline shell setup, clearing the value, and Simplified Chinese, Traditional Chinese, and English. It allows upstream-supported content without an application-specific length/control-character limit; NUL is rejected because it cannot be represented in an operating-system process argument.
- The card warns that the text executes with every approved Bash call. The existing per-command approval boundary still applies, and this setting does not grant Bash access by itself.
- Windows/Linux behavior and interactive GUI use remain unverified.
- Validation: targeted `rustfmt --check`, `git diff --check`, a six-key three-language audit, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, Bash execution, GUI interaction, or Windows/Linux builds were run.

## 2026-11-15 pi-rust theme discovery diagnostics

- Preserve diagnostics returned by the pinned `ThemeRegistry::discover` API and report rejected or unreadable theme files through the chat session snapshot. The Material theme panel shows them after startup, resource reload, and session fork.
- Discovery diagnostics are capped at eight entries and 512 characters each, with control characters removed. When a selected theme fails upstream JSON parsing or conversion, the Material panel now displays the upstream reason, capped at 512 characters with control characters removed, then falls back to the Material theme.
- Validation: targeted `rustfmt --check`, `git diff --check`, a three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, theme directory failure injection, GUI interaction, or Windows/Linux builds were run.

## 2026-11-15 macOS pinned screenshot Spaces behavior

- The unified screenshot preview already uses an always-on-top egui viewport on all desktop targets. On macOS, the Rust window now joins all Spaces and full-screen Spaces, remains stationary, and stays visible when OSXUtility loses focus, matching the legacy AppKit pinned panel behavior.
- Windows/Linux continue using the cross-platform always-on-top viewport with their native desktop/workspace semantics.
- Validation: targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No GUI or live Spaces/focus behavior was exercised; Windows/Linux builds and runtime behavior were not verified.

## 2026-11-16 C Cleaner Plus 规则商店
- Windows 统一 Cleanup 增加规则商店 Material 页面：后台加载与刷新远程索引；显示规则包名称、来源、说明、文件名和详情；支持下载并导入自定义清理规则、有效本地缓存/内置包回退、停止请求；缓存管理可打开目录、刷新列表、逐包确认删除或确认清空有效缓存。
- 规则导入沿用旧版精确 `(名称, 路径, 类型, 规范化 glob)` 去重，统计跳过数量，应用可识别的规则状态/顺序，并把自定义规则原子保存到用户数据目录；导入后刷新规则估算页的数据。初始列表加载时右侧详情面板显示 loading。
- 固定界面、加载状态、确认、结果和导航文案支持简中、繁中、英语。验证：macOS host 锁定离线 `cargo check`、定向 `rustfmt --check`、39 个翻译键静态审计及 `git diff --check` 通过。Windows target 编译、Windows UI/缓存实机行为、测试和 GUI 尚未验证。

## 2026-11-16 OSXUtility 自更新迁入 Rust

- Rust Applications 页加入 OSXUtility 自更新偏好、每日一次自动检查、stable/beta/nightly 频道、手动检查、版本/发行说明展示和明确的“安装并重启”操作。旧 Swift UserDefaults 的自动检查和频道设置在首次读取 Rust 偏好时按字段迁入；自动检查只提示更新，不静默安装。
- 复用现有 Rust Sparkle appcast 与 installer：HTTPS 下载 ZIP/DMG、EdDSA archive signature 校验、bundle id/version/code-signature 复核、暂存原子替换、恢复备份和重新启动。自更新 helper 在主 app 退出后运行，避免放宽 installer 的“目标 app 正在运行”保护。
- macOS 打包脚本从 Cargo workspace 版本设置 `CFBundleShortVersionString`/`CFBundleVersion`，写入 update feed 与 `SUEnableAutomaticChecks`；公钥由 `OSXUTILITY_SPARKLE_PUBLIC_ED_KEY` 提供，空值允许本机预览包生成但不会启用更新。安装目录需要当前用户有写权限；此实现不做管理员提权。Windows/Linux 显示 macOS-only 说明，不在本条实现自更新 provider。
- 删除旧 Swift `OSXUtilityUpdateManager` 与更新偏好视图，清除旧 Monitoring Preferences 中的依赖。旧 Swift 更新源与 Rust 逻辑不再双重维护。
- 渠道筛选遵循 Sparkle 默认频道与 `sparkle:channel` 约定；自动检查间隔沿用 Sparkle 的每日默认值。参考：[Sparkle appcast publishing](https://sparkle-project.org/documentation/publishing/) 与 [Sparkle customization](https://sparkle-project.org/documentation/customization/)。
- 验证：定向 `rustfmt --check`、更新文案三语静态检查、`bash -n scripts/package_unified_macos.sh`、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、联网 appcast、GUI、真实更新/重启、Release `.app` 打包或 Windows/Linux 构建。

## 2026-11-16 OSXUtility About 页面

- `app-unified` 新增跨平台 egui About 页，展示仓库图标、Cargo 版本/构建信息、作者、产品说明、GitHub 链接及版权信息；界面文案覆盖简中、繁中和英语。
- 用户点击 GitHub 链接由 egui 系统链接处理器打开默认浏览器。About 作为统一导航页提供，不再依赖 SwiftUI 弹窗。
- 已删除只定义该页面的旧 Swift `AboutView.swift`；产品源码引用检查确认除旧文件自身 Preview 外没有调用点。
- Cleaner Plus 的规则编辑/持久化和执行流程仍由 Python 主程序负责，规则商店迁移并不代表 Python 主程序及测试可删除。下一迁移切片先补 Rust 规则管理与执行契约。


## 2026-11-16 Applications 与 ClamAV 界面源码清理

- 删除已由 Rust 统一入口承接的 5 个 Applications SwiftUI 页面及独立 ClamAV SwiftUI 页面。Applications 服务/模型和 ClamAV manager 仍存在于旧 Swift 调用链中，本次不删未完成迁移或仍被调用的后端文件。
- 规则商店、规则管理和规则驱动清理已迁入 Rust；Python 主程序及其两个测试仍保留，因为其它 Cleaner Plus 界面/工作流尚未全部达到对等。当前受跟踪产品源码为 53 个 Swift、3 个 Cleaner Plus Python、0 个 C#；Cargo toolchain/vendor 下的第三方源码不计入产品源码。

## 2026-11-16 Cleaner Plus 规则执行迁移进度

- 规则编辑/保存、内置与自定义规则状态、导入导出和规则商店现由 Rust Windows Material 页面承接。规则驱动清理也已接入统一 Cleanup：仅扫描已保存且启用的规则；完整无错误扫描后才能复核；二次确认固定候选选择、删除模式、可选系统还原点和风险确认。执行前按规则路径、候选类型、大小/修改时间与重解析点重验，支持 Windows 回收站/永久删除、逐项进度、取消、结果和 Automation 汇总。
- 永久目录删除有递归深度、项数和时间上限；worker 意外退出时将逐项结果标为未知，避免伪造成功/失败计数。固定文案支持简中、繁中、英语。
- Python 主程序及其两个测试仍包含其它 Cleaner Plus 界面/工作流，当前不能删除；本次只完成规则管理与规则执行切片。当前受跟踪产品 Swift 源码为 53 个，Cleaner Plus Python 源/测试为 3 个，C# 为 0 个。Cargo toolchain/vendor 下的第三方源码不计入产品源码。
- 验证：定向 `rustfmt --check`、文案键静态检索、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。当前机器缺少 Windows Rust target 标准库，本次没有编译 Windows 专属代码，也未运行测试、GUI、真实清理或 Windows/Linux 实机验收。

## 2026-11-16 MacPorts 管理员密码与监控偏好 Swift 清理

- Rust MacPorts 页面现可验证、保存、更新和忘记 macOS 管理员密码，沿用旧 generic-password Keychain service `com.yumore.OSXUtility` 与当前用户账户，兼容已有钥匙串项目。MacPorts 安装、卸载、队列安装、批量升级、自更新及源同步统一读取保存密码；未保存时仍由系统弹出管理员授权。密码仅经 `osascript` 标准输入传递，授权错误输出会过滤密码文本。
- Rust Monitoring/Settings 和 Packages 页已承接旧 `MonitoringPreferencesView.swift` 的主题、语言、App Store storefront、菜单栏指标、自动 purge、桌面浮窗、安全扫描计划、登录项、MacPorts 来源与密码设置。对应删除该视图及旧 `MenuBarAgentService.swift`、`LocalMenuBarAgentService.swift`、`BeagleXDesktopOverlayManager.swift`、`BeagleXDesktopOverlayView.swift`；仍有 Swift 调用点的共享指标/采样源继续保留。
- 清理后产品 Swift 46 个，Cleaner Plus Python 源/测试 3 个，受跟踪 C# 0 个。Python 页面/测试仍未整文件完成 Rust 对等；C# 无可删源码。
- 验证：锁定离线 macOS `cargo build --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 和新凭据模块 `rustfmt --check` 通过；删除符号活动源码检索为空。未运行测试、钥匙串实际读写、管理员授权、GUI、Release 包或 Windows/Linux 目标构建。

## 2026-11-16 已迁移安全功能 Swift 源码清理

- Rust `app-unified` 已接管旧 BeagleX/ClamAV Swift 安全链中的扫描、签名库管理、综合审计、隔离与计划任务；综合审计包括 ClamAV、启动项、网络进程、敏感权限、已知路径标记、进程可见性、Hosts 和 MIT Machunt。macOS 综合审计及单目标 ClamAV 扫描分别支持关闭/每日/每周计划，设置与旧 UserDefaults 数据已兼容导入自动化状态。
- 删除已迁移且无外部调用的 15 个 Swift 实现/展示文件，并清除只服务于旧安全视图的 `AppTheme.swift`。Rust 隔离仅对 ClamAV 确认的命中开放，执行前复核文件指纹并单项复扫；旧路径标记直接移入废纸篓的宽松操作不再保留。
- macOS 社区签名目录会兼容读取旧 `ClamAV.communityDatabaseDirectory` 偏好；Rust 校验路径必须位于原 TwinClams 版本目录之下、拒绝符号链接并检查数据库文件后才使用，因此旧 Swift 已下载的有效签名库仍可被复用。
- 当前受跟踪产品源码为 31 个 Swift、3 个 Cleaner Plus Python 源/测试、0 个 C#。Cleaner Plus 尚有未迁移工作流；`BeagleXAlertEvent.swift` 继续由旧 Automation manager 使用。Cargo/toolchain/vendor 内第三方语言源码不计入。
- 锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试、GUI、安全操作、Release 打包或 Windows/Linux 构建，不能据此认定跨平台实机行为已验收。

## 2026-11-16 剩余 Swift 功能 Rust 迁移设计

### 目标与范围

- 将 `OSXUtility/` 中剩余 31 个第一方 Swift 源文件承载的产品行为迁入现有 Rust 工作区。Cleaner Plus Python 主程序与测试、Cargo/toolchain/vendor 中的第三方源码不属于本轮范围。
- 目标是功能对等并退役遗留 Swift 源，不按文件逐行翻译。Rust 已有功能优先作为唯一实现；只有静态行为和调用关系审计确认存在缺口时才新增 Rust 逻辑。
- 每个旧源文件必须有可追溯结论：行为由哪个 Rust 模块承接，或为何确认没有产品调用及无需迁移。

### 架构与职责

- `app-unified` 继续承载 egui + Material 用户界面与应用级流程；现有 `features/monitoring`、`features/automation`、`features/applications`、`features/packages` 是对应业务的首选 Rust 归属。
- 监控采样产生 Rust 快照，Automation 消费快照并维护告警、操作历史和兼容设置；应用清单与 OSXUtility 自更新归 Applications；Homebrew、MAS、MacPorts 操作按现有职责归 Packages。将旧 `PortsManager` 的混合职责拆分映射到这些现有模块，不复制成单一大型服务。
- 工作区、语言、操作日志等共享 Swift 服务先核实仍需保留的行为和实际 Rust 调用点，再复用或扩展现有公共模块；不因旧文件存在而新建抽象层。
- 系统专属能力留在 Rust 的目标平台适配代码中。跨平台 UI 对当前平台不可用的能力应说明状态，不静默执行替代操作。

### 迁移顺序与切换

1. 审计 31 个 Swift 源的类型、调用点、持久化格式、用户可见行为及对应 Rust 页面/服务，记录缺口和依赖；标记已被 Rust 完整覆盖或没有产品调用的文件。
2. 先处理 Monitoring 与共享数据，再处理 Automation，然后审查 Applications 和 Packages（含 Homebrew、MAS、MacPorts、自更新）。每组只实现已核实的差异，并沿用 Rust 现有 UI、配置和错误呈现方式。
3. 需要旧设置或历史数据迁入时，复用已存在的一次性兼容迁移；先确认迁移是否已经实现，防止重复覆盖用户数据。
4. 每组的 Rust 调用全部切换、功能映射无遗漏、旧类型无产品引用后，再删除该组 Swift 源。只有无法确认功能对等时才保留并记录具体缺口，不扩大清理范围。

### 安全与失败处理

- 安装、卸载、清理、内存 purge、登录项变更和其他系统状态写入继续要求明确的用户操作与确认；迁移不扩大权限，也不把用户授权变为自动执行。
- 管理员凭据沿用 Rust 现有凭据存储和调用边界，不写入日志或界面历史。操作失败须保留可理解的错误和部分成功状态，不以泛化成功提示掩盖。
- 对无法读取的旧数据或不支持的平台行为采取保守处理，报告原因，不静默丢弃或伪造完成状态。

### 完成与验证标准

- 所有 31 个第一方 Swift 源文件均有审计结论，所有仍需支持的行为都有 Rust 实现或明确的平台限制；`OSXUtility/` 不再包含第一方产品逻辑 Swift 源。
- 每组至少进行定向 Rust 格式检查、可用目标的 Cargo 编译检查、旧类型/调用点静态检索和独立改动审查。验证结果只覆盖实际运行的目标；静态检查或编译不等于 macOS 实机、GUI 或系统操作验收。
- `documents/` 下的设计、计划和日志仅作本地记录，不加入 Git 暂存或提交。

## 2026-11-16 Cleaner Plus 系统托盘行为迁移

统一 egui UI 的用户偏好现支持跨平台托盘启用与启动后隐藏。托盘创建成功后，关闭/最小化主窗口转为隐藏；托盘单击或菜单可恢复窗口，菜单可退出；初始化失败时自动关闭托盘偏好并保持主窗口可见。菜单文案支持简中、繁中和英语，并通过有界共享事件队列与 macOS 菜单栏监控共存。Windows/macOS 使用既有 `tray-icon` crate；Linux 采用该 crate 的 KSNI 后端，新增依赖 `ksni` 0.3.7（Unlicense），已登记在 `LICENSES/ThirdPartyNotices.md`。

2026-11-17 复核：Windows Rust `UserPreferences` 在对应字段缺失时通过有界旧配置 resolver 导入 Cleaner Plus 的主题、语言、更新通道、托盘启用和启动后隐藏设置；配置定位文件中的自定义目录也参与查找。Cleaner Plus 主 Python 程序和两份回归测试仍有其它未迁移 UI/设置行为，继续保留；产品 Swift/C# 跟踪文件已为零。Windows/Linux 编译、托盘运行和 GUI 行为仍待目标平台验证。

## 2026-11-18 Cleaner Plus 旧配置定位与偏好导入

Windows 端共用旧配置 resolver 读取 `cdisk_cleaner_bootstrap.json`、全局设置、内置规则状态与自定义规则文件。定位支持 `%ENV_VAR%` 展开及旧安装器默认目录；文件读取有大小和链接/重解析点约束。Rust 仅在对应新字段/文件缺失时导入主题、语言、更新渠道、托盘设置、规则启停/排序、保护偏好/删除 tombstone 和自定义规则；Rust 已有设置始终优先，旧文件只读保留。

自定义规则的旧 JSON 已映射到 Rust 规则类型；首次从旧文件导入时也会恢复旧状态文件中的自定义项启用状态和自定义项相互顺序。Rust 现以持久化的类别序列保留内置与自定义规则的交错顺序，并用于规则管理表、导入/导出、估算和执行；旧版混排顺序会在 Rust 规则存储尚未接管时导入。Cleaner Plus 手动更换配置目录已迁入；诊断导出按规则清理、计划清理、下载整理、软链接和缓存迁移分组包含现有操作历史摘要，并已加入 Rust Activity 当前会话事件流。迁移配置时若删除旧文件失败，Rust 结果现保留逐文件名和原因（最多 8 条、每条最多 1,024 字符），可在迁移窗口展开查看；Activity 仍只记录计数摘要。旧页面文本框逐行日志和未经过 Activity/操作历史记录的会话消息仍未完整迁入。其它全局设置和页面工作流仍待复核。产品 Swift/C# 跟踪源码为零；Python 主程序及两个回归测试因仍有未迁移行为继续保留。macOS app-unified 检查和隔离模块检查只覆盖 macOS host 可编译代码，Windows target/runtime 验证仍待 Windows 环境。

本轮定向 `rustfmt --check`（统一迁移界面和三语词条）、`git diff --check` 及锁定离线 macOS app-unified `cargo check` 通过。provider 与导出文件的格式检查报告已有导入顺序/旧 Windows 代码差异，本次没有批量重排；macOS host 构建不编译这些 Windows 条件分支。未运行测试、Windows 构建或实际迁移。

## 2026-11-17 Cleaner Plus 配置目录选择与旧源码复核

- Windows Material 顶栏新增 Cleaner Plus 数据目录菜单，可选择已有文件夹或恢复 `%LOCALAPPDATA%/AntiDefender` 默认目录。路径选择保存在 `%APPDATA%/OSXUtility/ccleaner-config-directory.json`（缺少 `%APPDATA%` 时回退到 `%LOCALAPPDATA%`）；规则状态、自定义规则、管理器偏好、规则包缓存和清理审计统一读取当前目录。
- 切换前仅迁移受支持 Rust 状态文件和经格式校验的规则包缓存；每个状态文件有字节上限，规则包缓存迁移另有限额。目标已有普通文件优先保留，源目录不删除；目录指针在迁移完成后原子更新。切换会重载规则管理、估算、执行和商店面板；后台规则操作运行时禁用切换，待保存规则会先写入旧目录，保存失败则中止切换。
- 旧 `cdisk_cleaner_*` 配置读取器优先检查当前选择目录，兼容旧版手动配置目录中的设置/规则数据。Rust 诊断导出单独分组展示规则清理、计划清理、下载整理、软链接及缓存迁移操作摘要，兼容旧规则清理历史标记；并以有界 Activity 事件流提供当前运行会话记录。旧页面文本框逐行日志和未进入 Activity/操作历史的会话消息仍未完整迁入。Python 主程序仍有其它页面、日志、设置和工作流没有 Rust 对等实现，因此保留其主程序和两个上游测试。
- 当前受跟踪产品源码为 Swift 0、C# 0、Python 3；此前已迁完的 Swift、C# 与许可证收集 Python 工具源码已不在跟踪清单中。Cargo 工具链/依赖目录中的第三方源码不计入。没有发现可进一步删除的整文件。
- 2026-11-17 Cleaner Plus 空文件夹扫描和移入系统废纸篓/回收站现写入共享 Activity：摘要只含结果数与跳过目录数，不含目标路径或 provider 原始错误；扫描出现不可读目录时标记部分完成，处置工作线程异常断开时标记结果未知。成功处置后的自动复扫单独记为扫描任务。该子功能的操作日志已迁移，Python 主程序其余页面日志/设置/工作流仍未完成对照，因此暂不删除剩余 Python 主程序和两份上游回归测试。
- 2026-11-17 Windows 无效快捷方式扫描与隔离现接入 Activity：扫描复用现有取消令牌，摘要仅包含候选/错误计数；隔离摘要仅含移动/失败数量。确认/权限/执行器错误标为失败；panic 或工作线程断开标为结果未知。当前执行器会将逐文件处置错误放入结构化结果，顶层错误均早于源文件移动。路径与诊断仍显示在清理页/既有自动化历史；该 Windows 条件模块尚未目标编译。
- 验证：语言表 `rustfmt --check`、本次 `main.rs` 区段格式复核、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。`main.rs` 全文件 rustfmt 检查仍报告未修改区段的既有格式差异，未重排无关代码。Windows `cargo check --target x86_64-pc-windows-msvc` 因目标标准库缺少 `core` 失败，因此 Windows 专属 UI/API 分支未编译；未运行测试、GUI 或 Windows 实机行为。

## 2026-11-17 Windows 软件卸载强制复核迁移

统一 Windows 软件卸载页新增单项强制卸载与后续残留扫描。该流程复用现有 `run_ccleaner_force_uninstall_review` provider，禁止 Critical 目标，风险目标要求精确短语，支持可取消运行、静默偏好和 1–240 分钟超时；扫描结果进入已有候选逐项审核与可还原隔离，不会自动处置。provider 返回的残留扫描错误与清单刷新状态分开展示。固定 UI 文案支持简中、繁中和英语。

锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；该检查不编译 Windows 专属运行路径。未运行测试、Windows 构建、GUI 或实际卸载/隔离操作。

## 2026-11-17 Cleaner Plus 恢复默认规则迁移

统一规则管理页新增“恢复默认规则”操作，二次确认后从冻结内置目录重新加载初始规则状态，清空自定义规则及隐藏规则记录、恢复默认保护设置并重置混合排序。规则变更通过既有保存 provider 写入当前 Cleaner Plus 配置目录；保存失败保留待保存状态和重试入口。该操作只重置 Cleaner Plus 规则，不清除主题、语言或其他应用偏好。简体中文、繁体中文和英语文案齐备。

## 2026-11-17 Cleaner Plus 应用开机自启迁移

Windows Startup 页新增注册当前 Rust 应用的登录计划任务入口，沿用旧 Cleaner Plus 任务名，登录时启动当前可执行文件并使用最高权限；固定界面文案支持简中、繁中和英语，创建前显示影响说明并要求用户确认。注册前完整扫描 Windows 启动项并查询精确任务名，扫描不完整或存在警告时拒绝创建；同名任务不覆盖。创建命令不使用强制覆盖参数，完成后按任务路径和目标命令验证。Windows 专属 provider/API 路径尚未在 Windows 目标编译或实机运行，后续需 Windows 构建与 UI 验收。

2026-11-17 MFT helper 的 NTFS parser 已迁入 Rust `app-fast-ntfs` 库。统一 Windows 大文件 provider 现直接调用库；不可用、非 NTFS 或权限不足时回退 Rust 目录遍历。旧 Python UI 保留 JSON-lines helper wrapper 和原有扫描回退。Windows 目标编译和实机扫描仍待验证。

全盘大文件扫描接入共享 Activity：启动后显示本地化任务阶段、运行耗时，并允许从 Activity 发出相同的扫描取消信号；NTFS MFT 读取每累计检查 4096 条记录、目录遍历每检查 256 个条目时发送计数进度，结束时记录候选/问题计数和终态。Activity 不记录磁盘路径或原始错误，进度百分比未知时显示已检查条目数。Windows 目标编译和实盘扫描仍待验证。

确认后的回收站/永久删除操作也会建立 Activity 任务，按所选、处理数量和结果区分成功、部分完成或失败；操作不可取消，因为现有 provider 不提供取消接口。活动记录不含候选路径或 provider 原始错误。

Rust Activity 现在在任务详情中按序保留开始、进度、日志和终态消息（每任务最多 200 行/50 KB），并把这些事件汇总到内存会话日志、在诊断导出中作为独立章节输出。会话缓冲最多保留 1200 行、200 KB，单行最多 4096 字符；导出沿用用户目录路径裁剪。日志仅覆盖经过 Activity 的事件，不持久化，也不代表旧 Cleaner Plus 各页面文本框日志已全部迁入。

## 2026-11-17 Cleaner Plus 定时标准卸载目标选择

统一计划任务面板现可异步读取 Windows 已安装应用清单，按名称/发布者筛选并选择标准卸载目标；同一流程迁入旧版静默卸载偏好和单应用 1–120 分钟超时。目标继续写入兼容的 `scheduled_task_presets.json` 格式，旧任务配置在用户未替换时保留。系统组件与极高风险项不能新选；已保存目标若当前被识别为此类风险，可在界面取消选择。保存前由 Windows provider 限制目标数量、卸载注册表根、名称和重复项；计划执行时仍会复核当前应用身份及风险，不匹配或风险目标会跳过。创建/迁移任务仍要求管理权限和确认短语，计划任务本身保持无人值守触发语义。

`rustfmt --edition 2021 --check` 与锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过；本机检查不编译 Windows 专属 API。尝试同时检查 `app-cli` 时，构建在未修改的 Windows 平台源码中失败（包括 Windows 标准库 API 在 macOS 目标不可用及 `kudu_recovery.rs` 的重复函数）；未运行测试、Windows 构建、GUI 或卸载操作。

## 2026-11-17 Cleaner Plus 卸载 Activity 日志

统一 Windows 卸载页的清单扫描、标准卸载、强制卸载、残留扫描、隔离和还原操作均接入共享 Activity。Activity 显示本地化操作名、开始/结束状态和不含目标信息的计数摘要；卸载、强制卸载、残留扫描和隔离沿用原操作的取消令牌，Activity 中的取消与页面取消一致。失败时 Activity 只显示通用提示，软件名称、路径、清单位置和逐项错误继续保留在卸载页。

定向 rustfmt、差异空白检查和锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过。Windows 专属面板没有在 macOS 条件编译中参与 cargo 检查；未运行测试、Windows 构建、GUI 或卸载/隔离操作。

## 2026-11-17 Cleaner Plus 自动保存偏好迁移

Windows Rust 偏好新增 Cleaner Plus 规则自动保存开关，首次读取旧配置时导入旧 `auto_save` 值，默认开启。开启时规则编辑、启用状态和排序立即保存；关闭时保留当前会话内改动，提供显式保存按钮，并在未保存时禁止估算与执行。关闭状态退出不写入待保存更改；切换配置目录前会先把待保存规则写入旧目录，再按既有迁移流程复制和重载。规则商店显式导入仍立即保存，与旧行为一致。简中、繁中、英语文案已补齐。

定向 Rust 格式与差异检查通过，锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过；该检查不编译 Windows 条件分支。未运行测试、Windows 构建、GUI 或实际 Cleaner Plus 配置迁移。

## 2026-11-17 Cleaner Plus 规则清理 Activity 日志

规则清理扫描和执行现在会在 Activity 中记录任务开始、计数进度、耗时、终态和摘要；Activity 取消复用页面任务的同一取消令牌。摘要只包含候选数、访问项数、成功/失败数和释放大小，不记录目标路径或 provider 原始错误。完整错误和候选明细仍在 Cleaner Plus 当前页面供用户复核；其余旧页面文本框日志和完整旧版多区段导出仍待迁移。

Windows 面板代码通过定向 `rustfmt` 与静态差异审查；本机没有 Windows Rust 标准库目标，macOS `cargo check` 不能编译这些 Windows 条件分支。未运行测试、Windows 构建、GUI 或清理操作。

## 2026-11-17 Cleaner Plus 重复文件 Activity 日志

统一清理页的重复文件扫描与确认后移入废纸篓操作现在接入共享 Activity。扫描阶段报告目录条目遍历、候选组快速指纹和完整哈希核验进度；只记录计数与本地化阶段，不包含候选路径或哈希值。扫描摘要包含扫描文件数、重复组数、跳过目录数和哈希失败数；扫描有跳过项或哈希失败时标为部分完成。移入废纸篓的 Activity 只写本地化成功/失败，原详情仍显示在清理页和已有操作历史中。成功移动后，自动复扫作为独立 Activity 任务记录。后续实现已为重复文件扫描接入任务中心取消令牌，遍历和两轮哈希阶段都会检查取消并丢弃部分结果；先前“provider 不支持取消”的描述已过时。

定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过。未运行测试、GUI 或实际扫描/移动操作。

## 2026-11-18 Cleaner Plus 空文件夹扫描取消迁入 Rust

统一清理页的空文件夹扫描现在通过 Activity 任务中心取消。工作线程在目录遍历期间检查共享取消令牌，按 500 个目录项目报告进度；用户取消后丢弃部分结果，并以三语取消状态结束任务。原有 200,000 项、30 秒和结果数限制保持不变；空文件夹逐项确认、复核后移入废纸篓流程不变。

本次源码对照也确认重复文件扫描早已通过 Activity 令牌支持取消，取消会中止遍历/哈希并丢弃部分结果；现已更正上方旧记录。锁定离线 macOS unified-app Cargo 检查、翻译键静态对照和 `git diff --check` 通过。新增 Rust 片段已按 formatter 输出核对；整文件格式检查同时报告已有格式差异，未整理无关代码。按工作约束未运行测试；Windows/Linux 编译、GUI 和大目录实际取消行为尚未验证。

## 2026-11-18 非 Rust 源码初步盘点

按 `git ls-files` 统计，当前受跟踪文件中有 676 个 `.rs`、169 个 `.ps1`、3 个 `.py`，Swift、C#、Java 和 Kotlin 源文件均为 0；Rust 数量包含上游工具源码，不能当作第一方代码数量。3 个 Python 文件是 Cleaner Plus 上游主程序及两份回归测试；主程序仍留有未逐项对齐的会话诊断和待完成工作流。

169 个 PowerShell 文件中有 118 个位于 Win11Debloat 上游目录。当前 Rust 发行包过滤 `Win11Debloat.ps1`，并只选择性带入功能目录和注册表资源；其余 PowerShell 文件还包括上游、历史备份、测试、诊断、兼容入口及构建/发布脚本，尚未逐项判定是否属于运行时、开发流程或仅供溯源。因此本轮不删除任何非 Rust 文件，待第一方运行时和构建入口完成审计及行为迁移后再清理。

## 2026-11-17 Windows 注册表清理 Activity 日志

Windows 注册表候选扫描和已复核修复现在进入共享 Activity。修复任务把现有 provider 进度映射为本地化阶段与项目计数，忽略可能包含目标信息的 provider 标签；终态只记录应用/失败数和必要的历史记录警告。Activity 取消通过面板轮询桥接到现有 `cancel_scan` / `cancel_fix` provider 接口，页面取消按钮继续使用相同流程。修复工作线程异常断开时 Activity 使用“结果待确认”，页面保留重新扫描提示。

定向 rustfmt、差异检查和锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过；该主机检查不编译 Windows 条件分支。未运行测试、Windows 构建、GUI 或注册表扫描/修复操作。

## 2026-11-17 Cleaner Plus 缓存迁移 Activity 日志

统一 Cleanup 的常用缓存扫描与批量迁移现在接入共享 Activity。任务进度只记录本地化阶段和项目计数；扫描摘要只包含候选数及读取/估算异常数；迁移摘要只包含成功、失败、跳过和未完成项数。Activity 取消复用页面现有取消令牌。源/目标路径、预设名和 provider 错误仍只显示在原缓存迁移页面；迁移线程异常断开时 Activity 使用“结果未知”并要求重新扫描。

缓存迁移面板现可在非 Windows host 条件编译下进行类型检查，实际导航和 Windows provider 仍保持 Windows 限定。定向 rustfmt、差异检查和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；本机检查未编译 Windows 路由/provider，也未运行测试、GUI 或实际缓存扫描/迁移。

## 2026-11-17 Cleaner Plus 磁盘空间 Activity 日志

磁盘空间扫描、确认后的回收站/永久删除、打开所选位置现在接入共享 Activity。扫描和处置复用页面的取消令牌；进度与终态仅记录扫描/处置计数，不包含根目录、候选路径和 provider 原始错误。扫描无可访问根目录时标记失败；部分访问、跳过或受限扫描标记为部分完成。处置异常断开时标记结果未知并清除旧扫描预览；成功处置后的自动复扫作为单独 Activity 任务记录。路径和逐项错误仍保留在磁盘空间页面。

定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。Windows 专属 provider/路由与实际扫描、处置及 UI 未验证；未运行测试。

## 2026-11-17 Cleaner Plus 计划清理页 Activity 日志

计划清理页的列表刷新、卸载应用清单读取、任务创建/更新、旧任务迁移、删除和立即触发现在接入共享 Activity。Activity 标题对应操作，终态仅记录任务/应用数量或通用结果，不写入自定义任务名、应用名和 provider 错误；卸载清单的扫描问题和省略项会将结果标记为部分完成。平台接口没有取消句柄，因此这些操作不声明可取消；变更操作返回错误或工作线程异常断开时标记结果未知，因为创建/删除可能已经产生部分系统或配置更改，并要求刷新后复核。计划任务各次运行产生的既有日志文件仍在页面以只读方式查看。

定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；主机编译不包含 Windows 条件编译的计划清理面板/provider。未运行测试、Windows 构建、GUI 或计划任务操作。

## 2026-11-17 Cleaner Plus 旧配置手动迁移

Windows Cleaner Plus 数据目录菜单新增手动检查和迁移旧版配置入口，处理 `%LOCALAPPDATA%` 根目录中的全局设置、规则状态和自定义规则三个文件。启动时无 Activity 地异步检查这些旧文件；存在可迁移文件且尚未确认时自动打开面板。复制前显示源/目标路径和目标覆盖提示；文件需满足现有大小上限且为普通文件，拒绝符号链接/重解析路径。逐文件以同目录临时文件原子替换 Rust 目标；可选在全部复制完成后删除旧文件，删除前重新读取并比较内容，删除失败会单独显示为部分完成。共享 Activity 仅记录文件数量，不记录路径或原始错误。成功迁移或选择“不再提示”会将确认状态保存到 Rust 偏好；关闭面板不确认，下次启动仍会提示。首次读取偏好时兼容导入旧启动定位文件中的跳过/确认标记。窗口提示重启后按兼容优先级读取旧文件；已有 Rust 原生配置可能优先。该功能覆盖旧配置提示与迁移流程，但 Python 主程序仍有其他未迁入行为，不能删除 Python 主程序或测试。

定向格式检查、三语文案键/占位符审计、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 验证通过后记录。macOS host 不包含 Windows provider 与路由；当前环境无 Windows 标准库 target，未做 Windows 编译、运行、GUI、真实文件复制或测试。

## 2026-11-17 第一方旧语言源码复核

当前 Git 跟踪的 Swift 与 C# 产品源码均为 0；Python 仍跟踪 3 个文件：Cleaner Plus 主程序 main.py（14,978 行）及两份上游回归测试（111 与 1,055 行）。Python 主程序仍含计划任务、清理/卸载/大文件/更多清理/工具箱、设置、全局会话日志和页面文本日志等实现。Rust 已迁入多个对应页面，但这次复核只确认计划清理操作日志迁入 Activity，不等于这些页面及设置均已逐项完成行为对照；保留 Python 主程序和测试，后续按工作流继续审计并迁移。

## 2026-11-17 Cleaner Plus Activity 日志历史访问

Activity 页和诊断导出现在最多展示/包含任务中心保留的 100 个近期任务快照（每任务日志仍受 200 行/50 KB 上限约束），不再只暴露最近 40 个。日志仍是当前会话内存数据；这扩大了已经迁入 Activity 的页面操作日志访问范围，不代表旧 Python 全局会话日志和全部页面文本框日志已逐项完成行为对照。

定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过后记录；未运行测试或 GUI。

## 2026-11-18 Cleaner Plus Settings 与旧更新源复核

旧 Settings 中的自动保存/内置规则保护已迁入规则管理偏好；Windows 开机自启在 Startup 页，托盘及启动后隐藏、主题和语言在统一偏好；磁盘类型缓存刷新移到 Cleanup 大文件扫描页并按当前扫描目录重新检测；旧配置检查、恢复默认和配置目录切换已迁入 Rust；日志导出已合并到 Activity 诊断导出。横向侧边栏选项由用户要求的固定左侧导航取代。

逐项诊断复核确认，缓存、设置持久化、启动状态、工具箱任务、配置迁移、计划清理日志和退出等待已分别由 Rust 页面错误、Activity 任务终态或限频会话诊断承接；未再发现需要单独保留 Python UI 的日志控件行为。剩余差异是旧 Cleaner Plus 的 stable/beta 版本检查器：它读取 `https://gitee.com/kio0/c_cleaner_plus/raw/master/update.json`，筛选版本后只打开 `url` 下载地址，不会自行安装。2026-11-18 的只读 GET 返回 C Cleaner Plus `0.8.4`，下载地址为该产品的 GitHub Releases 页面；它不是 OSXUtility 的发布源。统一 Rust app 的签名自更新仍是 macOS Sparkle，仓库尚无 Windows/Linux 统一 app 更新 feed、安装包格式和替换契约。没有把旧产品更新源接到 OSXUtility；更新检查是否退役或改接新的 OSXUtility feed 待用户决定。

## 2026-11-17 Activity 页面日志类别筛选

Activity 任务卡片新增类别筛选，来源为当前保留任务快照中的类别；默认显示全部类别，选择后只显示对应类别的运行中与最近任务。诊断导出也按相同类别分组展示最多 100 个任务快照。任务顺序、输出明细和上限不变，当前类别没有保留任务时自动回到全部。筛选/分组只作用于已进入 Activity 的操作，不会补回旧 Python 中未进入 Activity 的页面文本框或会话消息。

简中、繁中、英语各新增两个文案；定向 rustfmt、差异检查及锁定离线 macOS cargo check 通过。未运行测试或 GUI。

## 2026-11-17 Windows 文件关联恢复 Activity

Windows 文件关联恢复操作现在进入共享 Activity，记录开始、运行阶段及 Success、Partial、Failure 或 Unknown 终态。关联写入完成但 Explorer 刷新通知失败时标记为部分完成；提供方失败和后台线程意外断开分别标记为失败与结果未知。摘要使用三语固定文案，不包含注册表路径、系统诊断或提供方错误；页面详细错误和既有 Automation 历史保持原有行为。该修改补齐旧 Cleaner Plus 文件关联恢复操作的 Activity 生命周期日志，不代表 Python 主程序其它逐行日志已全部迁入。

定向格式检查、词典键/占位符核对、差异检查和锁定离线 macOS Cargo 检查通过后记录；未运行测试、Windows 构建、GUI 或真实关联恢复。

## 2026-11-17 Windows 右键菜单 Activity

Windows 右键菜单扫描和禁用/启用/删除操作现在进入共享 Activity。扫描阶段与逐项操作进度仅记录计数，不写入扩展名、注册表路径或 provider 的动态标签；扫描摘要按当前 Rust provider 的来源分类汇总总数、系统来源、第三方来源、未知来源和耗时。扫描取消/失败/线程断开及应用操作成功、部分完成、失败、取消、结果未知分别映射到任务终态。Activity 取消与页面现有扫描/应用取消令牌共用；页面逐项详情和原 Automation 操作历史仍保留。

固定文案支持简中、繁中、英语。定向格式、67 个右键菜单引用词条三语值和占位符核对、差异检查及锁定离线 macOS Cargo 检查通过；Windows 条件编译的入口/provider、GUI、真实注册表扫描或修改未验证，未运行测试。

## 2026-11-17 Cleaner Plus 重复文件系统盘保护

重复文件移入废纸篓前会检查候选项是否位于当前 Windows 系统盘；运行时同时读取并核对 `SystemDrive` 和 `SystemRoot`，覆盖系统盘不是 C: 的安装。界面禁用受保护项，无法明确识别盘符时也会禁用；执行函数在真实处置前再次检查，扩展卷 GUID 路径或配置冲突按无法确认处理。macOS/Linux 不受此 Windows 限制影响。拒绝操作以本地化的“已跳过”结果显示和记入 Activity；原有扫描指纹、保留副本及执行前复核保持不变。

新增保护提示支持简中、繁中、英语。定向格式、三语键/占位符审计、差异检查和锁定离线 macOS Cargo 检查通过；当前主机未编译 Windows 目标，未运行测试、GUI 或真实废纸篓操作。

## 2026-11-17 Cleaner Plus 软链接 Activity 日志

软链接 Toolbox 的推荐扫描、迁移方案分析、内容迁移、历史读取和撤销现在接入共享 Activity，记录本地化的开始阶段、计数进度和终态；Activity 取消与页面操作共用同一取消令牌。摘要只包含候选数、问题数、历史记录数或固定结果，不包含源/目标路径、候选名称或 provider 原始错误。迁移和撤销未完成时提示复核保留内容与断点；工作线程断开时记为结果未知并提示刷新历史。页面内的详细结果、迁移历史和既有 Automation 操作记录仍可查看；旧 Python 主程序的其余页面文本日志和全局会话消息尚未逐项迁完，不能据此删除 Python 主程序与回归测试。

定向 rustfmt、词条三语值/占位符核对、差异检查和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；为补充类型检查，曾临时在 macOS 构建中纳入平台无关的软链接面板代码。该检查仍未编译 Windows 路由/provider；未运行 Windows 构建、测试、GUI 或真实迁移/撤销。

## 2026-11-17 Cleaner Plus 下载整理 Activity

下载整理扫描、候选定位和回收站/永久删除进入共享 Activity，摘要仅包含数量、固定结果和进度，不包含下载路径、文件名或 provider 原始错误。页面取消与 Activity 共用同一令牌；删除后复扫作为单独任务，worker 中断按结果未知处理并要求重新扫描。此项补充 Rust 操作记录，不表示 Python 页面日志已全部迁移。

## 2026-11-17 Cleaner Plus 规则清理还原点结果

规则清理请求创建 Windows 系统还原点后，Rust 结果页及 Activity 现在区分成功和失败；失败仍显示本地详细错误并按旧行为继续已确认的清理。三种语言均有固定文案，Activity 不记录系统诊断或路径。

## 2026-11-17 Cleaner Plus 重复文件扫描取消

重复文件扫描现在通过共享 Activity 取消令牌中断目录遍历和分块哈希。取消会丢弃已收集的部分结果，并以简中、繁中或英语显示取消状态；既有扫描上限和正常结果处理保持不变。

## 2026-11-18 Windows 卸载注册表残留页

统一 Cleanup 增加 Windows 专属“残留卸载项”页，扫描 HKLM 64 位/WOW6432Node 与 HKCU 卸载记录，仅列出 `InstallLocation` 非空且对应目录缺失的条目。扫描可取消并丢弃部分结果；简中、繁中、英语均提供页面和 Activity 文案。

删除仅处理用户选择的键。执行前重新扫描；若重扫有错误则整批停止，若选中条目已变化或消失则跳过。删除前要求输入精确确认短语，界面明确提示注册表键及子项将被永久删除且应用不创建备份。Windows provider 限制路径为三个卸载根目录下的单个直接子键；Activity 只保留数量摘要，不写注册表路径。

定向格式检查、`git diff --check`、三语词条/占位符静态核对及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。Windows 条件编译 provider、Windows 构建、GUI 与真实注册表操作未验证；未运行测试。

## 2026-11-18 Cleanup 结果路径菜单

统一 Cleanup 的大文件、重复文件（包含保留副本）、空文件夹及 macOS 残留候选路径支持右键操作：复制路径、打开文件、在系统文件管理器中定位文件或文件夹。命令使用独立参数启动，不经过 shell；“打开文件”遇到已消失路径会显示错误，“定位”遇到已消失路径会尝试打开其现存父目录。复制成功提示和操作失败提示留在页面，不写入 Activity 或 Automation。

右键菜单文案支持简中、繁中和英语。新路径操作模块格式检查、`git diff --check`、五个文案键三语/占位符核对及锁定离线 macOS unified-app Cargo 检查通过。macOS 主机未验证 Windows/Linux 文件管理器进程行为，也未运行 GUI、测试或实际打开文件。

## 2026-11-18 pi-rust 集成缺口复核

当前 Rust Material chat 已接入 pi-rust 的 `SetStatus`、`UiComponent` 扩展面板和 `SetEditorText`，更新经过长度/控制字符限制，并沿用 UI 唤醒与草稿发送策略。

仍未接入的是可选 SQLite 会话 journal 与扩展加载诊断。Pinned `rpi-harness` 的 SQLite writer 与 JSONL transcript store 分开；安装 writer 不会自动同步常规 session mutations。接入前须定义完整双写、恢复和保留策略。Pinned `rpi-cli::session::prepare_extensions` 将 loader diagnostics 固定为 `NullDiagnostics` 且不公开注入点；绕过 CLI 另行加载扩展会造成生命周期和 action bridge 不一致，暂不能声称诊断已迁移。上游 `rpi-server` 是单独扩展，本工程不应另造一份协议服务端。

这些接口限制已记录为未完成项；不影响已集成的扩展状态、面板和编辑器文本行为。当前没有新增运行验证。


## 2026-11-18 Cleaner Plus 操作日志迁移复核

旧 Python UI 的五个页面日志区对应清理规则、大文件、卸载、计划任务和 More Clean 操作。统一 Rust Material UI 将这些操作移到 Activity：页面显示各自候选与详细结果，Activity 按任务保留阶段、计数、状态和结果，诊断导出纳入最多 100 个近期任务并按类别分组。任务中心另保留最多 1,200 条会话事件；每任务最多 200 行/50 KB，会话最多 200 KB。

该结构替代页面内自由文本日志控件，保留可审阅的操作过程和结果，不复制旧版可能含路径或原始异常的整段文本。候选路径与详细错误仍留在对应页面。此复核关闭“页面操作日志”迁移项；Python 主程序中的非操作会话诊断、更新/语言包行为及其余用户工作流仍未全部迁完，所以本次不删除 Python 主程序或两份上游回归测试。

本次为源码及需求记录复核，未修改功能代码，未运行测试、构建或 GUI。

## 2026-11-18 Cleaner Plus 设置与计划任务源码审计

对照 Python `SettingPage` 和 `SchedulePage` 后，确认其主要本地设置已迁入 Rust：规则自动保存与内置规则保护在规则管理中；开机自启在 Startup；托盘及启动后隐藏、主题和三种界面语言在统一偏好；扫描缓存刷新在大文件清理；旧配置迁移、恢复规则默认值和配置目录切换在 Settings；诊断导出在 Activity。旧横向/纵向导航选项由用户要求的左侧对齐导航取代。计划任务支持每天、每周、每小时、分钟间隔及登录时触发，并保留计划卸载设置。

进一步复核发现语言选择器还暴露意大利语、西班牙语、法语、德语、葡萄牙语、日语和韩语，与三语要求不符。现已将选择器限制为跟随系统、简体中文、繁体中文和英语；系统检测到上述额外旧语种时回退英语，旧设置仍可反序列化并会迁移为英语。未识别的系统 locale 继续使用原有平台默认回退。

该次设置审计还发现两项 Python 专属更新差异：动态语言包的在线覆盖，以及针对 Python 产品的旧稳定版/测试版更新器。动态英语覆盖现已按下文迁入 Rust；旧更新器仍不适用于 Rust 产品。Rust 自更新目前使用 macOS Sparkle，仓库尚未定义 Windows/Linux 统一应用的更新 feed、安装包格式和替换流程，不能复用旧 Python 更新地址。

这些设置与计划触发项无需重复开发。Python 主程序的非操作会话日志和剩余页面行为仍需逐项审计；在完成剩余行为取舍前，保留 Python 主程序及两份上游回归测试。此轮为源码/API 对照，没有修改功能代码，也未运行测试、构建或 GUI。

## 2026-11-18 三语选择器修正

统一 UI 原先还允许选择意大利语、西班牙语、法语、德语、葡萄牙语、日语和韩语。现将菜单收敛为跟随系统、简体中文、繁体中文和英语；系统自动检测到上述额外旧语种时使用英语。已有设置文件仍可反序列化，加载时将这些值规范化为英语并尽力保存；若保存失败仍以规范化后的内存值继续启动。

此修正落实用户指定的三种 UI 语言，不移除旧 serde 标识或翻译表，以便兼容历史设置。`rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试、GUI、Windows/Linux 编译或运行。

## 2026-11-18 Cleaner Plus 英语语言包迁入 Rust

统一 Rust UI 现从现有三语词典加载 Cleaner Plus 上游英语覆盖包。英文偏好首次使用时，后台先读取版本最高的内置/缓存包并刷新 UI，再异步查询远程 manifest 和英语 JSON；上游失败时沿用本地版本。缓存位于应用偏好目录的 `i18n/` 子目录，采用同目录临时文件原子替换。请求限定 HTTPS `raw.githubusercontent.com`、固定上游路径、无重定向，manifest 最多 64 KiB、语言包最多 512 KiB，并校验语言代码、版本、字段数量和文本长度。覆盖仅影响与 Rust 简体中文词条相匹配的英文界面项，简中/繁中仍使用内置词典。

数据来源为 [Kiowx/c_cleaner_plus](https://github.com/Kiowx/c_cleaner_plus) 的 `i18n/manifest.json` 与 `i18n/en_us.json`；仓库内版本 9（2026-08-02）作为离线包，在线地址由 manifest 给出。上游 Apache-2.0 声明继续保留于 `scripts/cCleanerPlus/upstream/LICENSE` 和 `licenses/third-party/C-Cleaner-Plus-Apache-2.0.txt`。Rust 改动仅重写加载、校验、缓存和词条映射，不修改上游 JSON。静态词条扫描发现 1,207 个上游键中至少 199 个与 Rust 文件中的字符串字面值精确重合；这不是全词条覆盖验证，未匹配旧文案仍不算完成迁移。

定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、网络端到端、Windows/Linux 构建或设备验证。该项迁入不替代旧 Python 更新器；统一 Windows/Linux 应用更新 feed 与安装替换契约仍未定义。Python 主程序和两份测试继续保留。

## 2026-11-18 Cleaner Plus 非操作诊断事件迁入 Rust（进行中）

2026-11-18 后续补齐：Cleaner Plus 缓存迁移、下载整理和磁盘占用面板的显式“定位”操作，现在也会在文件管理器启动失败时写入限频、固定且不含路径的会话诊断；候选过期、路径不存在和平台不支持等错误只保留在页面，不作为启动故障记录。三处 Rust 文件定向格式检查、差异检查和锁定离线 macOS app-unified Cargo 检查通过；未运行测试、GUI、Windows/Linux 目标编译、文件管理器操作或实际导出。

Activity 事件通道现在也接收应用级会话诊断，与任务事件按单一队列顺序写入现有会话缓冲，并由现有诊断导出读取。已接入 UI 偏好与软件包操作队列启动读取错误、托盘/系统主题/商店地区等统一偏好保存错误、Windows Cleaner Plus 自动保存规则错误、统一应用更新错误、英语语言包加载来源和远程刷新不可用状态。采样错误按上下文限频；单条上下文/消息长度受限，导出继续过滤控制字符、裁剪总量并对常见用户目录做脱敏。

Rust 已将 Agent 资源发现、系统提示词、请求超时和扩展主题的偏好保存失败接入同一会话诊断导出，并保留各设置原有的页面错误提示；资源发现、系统提示词和请求超时继续按原逻辑回滚失败写入。Python 仍有大量 Cleaner/计划任务/工具箱后台异常记录点，Rust 尚未逐个映射；Python/PySide 版本字段及各页面原始自由文本日志也未逐项对齐。页面操作记录已由先前 Activity 切片承接。此项未完成全量会话诊断对等，故保留 Python 主程序和两份回归测试。

锁定离线 macOS unified-app Cargo 检查和差异检查通过；未运行测试、GUI、Windows/Linux 编译或实际导出。

## 2026-11-18 Cleaner Plus Windows 工作集整理迁入 Rust

旧 Python 在常规清理、大文件、应用卸载等页面完成后调用 `gc.collect()` 和 Win32 `EmptyWorkingSet`。Rust 现于 Cleanup/Applications 类 Activity 完成时异步调用当前进程的 Win32 `EmptyWorkingSet`；同一时刻最多运行一个整理任务，失败通过会话诊断采样记录。macOS/Linux 编译为无操作。Rust 没有 Python 循环垃圾回收器，因此不模拟 `gc.collect()`；此处只迁移可移植到 Rust 进程的 Windows 工作集整理行为。

本机锁定离线 macOS unified-app Cargo 检查和定向格式检查通过。Windows API 名称与 workspace 已启用的 `Win32_System_ProcessStatus` / `Win32_System_Threading` 绑定做了源码核对，但 macOS 检查不编译该 Windows 分支；Windows 构建、真实工作集变化、UI 和测试未验证。此项为小型运行时整理行为迁移，不代表 Cleaner Plus 其余功能已迁完。

## 2026-11-18 Cleaner Plus 规则范围勾选迁入 Rust

统一 Cleanup 的 Cleaner Plus 规则管理页现支持 Shift 点击规则启用框，将锚点与目标之间当前可见的规则统一设为锚点状态。锚点按规则稳定身份记录，规则重新排序后仍指向原规则；搜索过滤或已删除项不参与范围操作，锚点被过滤、删除或因规则集导入/重载/恢复默认失效时，Shift 点击只切换当前项并建立新锚点。普通点击仅更新锚点；现有“全部启用/停用”、规则排序、过滤和持久化流程保持不变。

该行为对照 Cleaner Plus 上游 `test_clean_table_interaction.py` 中隐藏行跳过、排序/移动后保持锚点和重载后锚点失效的约定实现。定向 `rustfmt --check`、`git diff --check` 及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。按当前工作约束未运行测试或 GUI；Windows/Linux 目标构建与桌面输入验证未执行。该切片不代表剩余 Python 会话诊断、更新边界和全工程源文件审计已经完成。

## 2026-11-18 Cleaner Plus 规则表列宽调整迁入 Rust

统一 Cleanup 的 Cleaner Plus 规则管理页改用 `egui_extras::TableBuilder`，六列（启用、名称、路径、类型、备注、操作）均可拖动调整宽度。初始宽度合计约 739 点，列间距另计；名称、路径和备注列均可悬停查看全文。每列设置最小宽度，操作列至少 180 点。表格仍保留 420 点垂直滚动、交替行、筛选、排序、操作按钮及 Shift 范围勾选。当前依赖为 crates.io `egui_extras` 0.33.3，来源仓库 `https://github.com/emilk/egui`，许可证 `MIT OR Apache-2.0`；无 vendored 上游源码修改。Cargo 锁文件固定依赖解析结果，发行许可证采集沿用既有 Rust Cargo 工作区流程。

定向格式检查、差异检查及锁定离线 macOS unified-app Cargo 检查通过；未运行测试或 GUI。当前 egui_extras 表格未启用水平滚动，因此极窄窗口低于各列最小宽度总和时仍可能裁切；窄窗口实机布局和列宽拖动尚未做 GUI 验证。Python 上游用例覆盖列宽拖动，但本次没有执行该用例。其他 Python 工作流和全工程旧语言审计仍未完成，不据此清理遗留源码。

## 2026-11-18 Cleaner Plus 规则表拖动排序迁入 Rust

统一规则表现支持从名称、路径、类型或备注列拖动规则，并可在目标行上半部/下半部插入到该行之前/之后；启用复选框不作为拖动起点，但整行各列都可作为放置目标。拖动载荷使用稳定规则身份，落点索引按完整的内置/自定义混合顺序计算，因此筛选隐藏项仍留在原有相对次序中。移动后重新生成混合顺序并复用现有自动保存/手动保存流程；上下箭头仍保留原有相邻交换行为，Shift 范围锚点按身份继续有效。

实现对照上游 `CleanRulesTableView._move_row_by_pos` 与 `CleanRulesTableModel.moveRows` 的前/后插入和无操作边界。拖动载荷有效时屏蔽复选框、箭头、编辑和删除动作，避免释放拖动时误触操作。定向 rustfmt、`git diff --check` 和锁定离线 macOS unified-app Cargo 检查通过；按工作约束未运行测试或 GUI，Windows/Linux 目标与桌面拖放尚未验证。

## 2026-11-18 Cleaner Plus 规则配置诊断迁移

启动和切换 Cleaner Plus 配置目录期间，内置规则、自定义规则及旧版规则类型顺序加载失败现写入有界 Activity 会话诊断，并保留规则页原有错误提示和默认回退行为。诊断通过共享事件通道排序、限长和采样，并沿用导出阶段的路径脱敏。

这只补齐规则配置读取诊断；Python 主程序仍有计划任务、工具箱、配置持久化等后台错误记录与剩余工作流待审计。Python 主程序及两份回归测试继续保留，不据此判定可以清理。

锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过，`git diff --check` 通过；新增代码片段未出现在 rustfmt 格式差异中。整文件 rustfmt 检查仍报告仓库已有的大量无关格式差异，未运行测试、GUI或 Windows/Linux 编译。

## 2026-11-18 Cleaner Plus 软链接历史与断点持久化诊断

软链接历史后台读取失败现同时保留页面错误和 Activity 失败状态，并写入限频会话诊断，供当前会话的诊断导出查阅。迁移/撤销过程中的历史保存、断点解析及原子写入失败也会记录到同一诊断通道；成功完成数据迁移但历史保存或断点清理失败时，保留原有结果提示并记录对应持久化错误。诊断文本沿用共享长度限制和导出脱敏；不会加入历史记录中的源/目标路径。

此项补齐软链接历史/断点持久化异常诊断，但未覆盖 Python 中计划任务与其它工具箱后台异常。旧 Python 主程序及回归测试继续保留。

锁定离线 macOS unified-app Cargo 检查和 `git diff --check` 通过；该检查不编译 Windows provider，本机没有 Windows Rust target。未运行测试、GUI或 Windows/Linux 构建。

## 2026-11-18 Rust 计划任务保存按钮三语补齐

统一 Kudu 计划任务编辑器使用的 `save` 翻译键原先没有字典项，语言切换时会显示内部键名。现补齐简体中文、繁体中文和英语标签“保存 / 儲存 / Save”。此项修复只针对 Rust 界面文案，不代表遗留 Python、PowerShell 或 Swift 组件已完成整体功能审计；未清理非 Rust 源码。

锁定离线 macOS unified-app Cargo 检查、`git diff --check` 和翻译键静态对照通过。未运行测试、GUI或 Windows/Linux 构建。

## 2026-11-18 Cleaner Plus 大文件扫描取消迁入 Rust

统一 Cleanup 的并行大文件扫描现接受 Activity 任务中心的取消令牌。目录队列和每项遍历均检查令牌；用户取消后丢弃工作线程的部分批次，不展示部分候选结果。扫描每检查约 500 个目录项目报告一次计数进度，结束时 Activity 记录符合条件数量和跳过目录数；旧有 200,000 项、30 秒和最多 500 个候选上限保留。

此切片还迁入旧版默认开启的系统/虚拟机大文件过滤选项，并复用 `app-core` 已有的 Rust 过滤规则；扫描进行时禁用该选项，避免当前扫描参数与界面状态不一致。Cleaner Plus Windows Fast MFT 路径此前已由 `app-fast-ntfs` 和专用全盘大文件页接入 Rust，并保留目录遍历回退；本切片改动的是接受任意路径的通用扫描器，继续使用目录遍历。其余 Python 页面与运行时审计仍未完成，不能据此清理 Python 主程序。锁定离线 macOS unified-app Cargo 检查、三语键静态对照和 `git diff --check` 通过；未运行测试、GUI、大目录取消实测或 Windows/Linux 构建。

## 2026-11-18 Cleaner Plus 配置目录切换诊断

配置目录切换前保存未提交规则失败、或 Rust 配置目录 provider 拒绝切换时，除设置页原有错误提示外，也写入有界 Activity 会话诊断，供当前会话诊断导出查看。忙碌状态仍仅显示页面提示；配置目录成功后的规则重载错误沿用已有诊断路径。

锁定离线 macOS unified-app Cargo 检查和 `git diff --check` 通过；新增逻辑位于 Windows 专属分支，本机无 Windows target，故未编译该分支。未运行测试或 GUI。

## 2026-11-18 Cleaner Plus 软链接历史跟随 Rust 数据目录

软链接历史与迁移日志现在写入 Rust 当前 Cleaner Plus 数据目录，不再直接读取旧 Python 启动定位文件决定运行目录。首次访问及切换目录前，会从旧 Python 配置目录复制缺失的两份普通文件；历史上限 1 MiB、迁移日志上限 4 MiB。选择新目录时继续采用“目标已有文件优先”的保留策略，旧目录文件不删除。

定向 `rustfmt --check` 与 `git diff --check` 通过。临时 Cargo harness 用 stub 重解析路径检查器对配置目录与旧定位模块的非 Windows 路径完成 host 类型检查；该 harness 不覆盖软链接 provider 的 `#[cfg(windows)]` 路径。macOS 上尝试检查完整 `app-platform-windows` crate 时，被该 crate 的 Windows-only API/条件编译路径阻断；当前工具链没有 Windows 标准库目标。未运行测试、Windows 构建或软链接操作。

## 2026-11-18 Cleaner Plus 磁盘类型缓存诊断

大文件扫描的磁盘类型缓存读取或写入失败，现除在 Cleanup 页面显示外，也会写入限频 Activity 会话诊断，供当前会话诊断导出查看。统一 Rust 版本使用有界、原子替换的跨平台缓存；缓存故障不会阻断扫描，也不把所选扫描目录作为诊断字段。

本项承接旧 `get_scan_threads_cached` 对缓存读写异常写入后台日志的可观察性，不迁入 Cleaner Plus 专用的 Python/PySide UI。锁定离线 macOS unified-app Cargo 检查和 `git diff --check` 通过；未运行测试、GUI或 Windows/Linux 构建。

## 2026-11-18 退出时取消后台任务

Rust 统一应用退出时，现向 Activity 中仍登记的所有可取消任务发送取消信号，再等待 Cleaner Plus Toolbox 的扫描、迁移/处置和定位后台线程最多 8 秒，之后保存自动化偏好和 Cleaner Plus 规则。已完成并注销令牌的任务不受影响。其它页面的可取消任务会收到停止信号，但不纳入此 Toolbox 等待窗口。

Toolbox 线程句柄由 Activity 统一持有；等待通过线程完成状态检查，不依赖已经停止的 UI 事件循环。等待超时或 worker panic 时只输出通用 stderr 提示，避免记录路径；操作结果和断点仍由各 provider 现有流程处理。锁定离线 macOS unified-app Cargo 检查通过；未运行测试、GUI或 Windows/Linux 构建。

## 2026-11-18 Cleaner Plus 延迟初始化回归审计

旧版回归用例要求启动计划任务/设置页时不预先创建页面或查询系统状态。统一 Rust 应用在首次显示 Windows Startup 页时才扫描启动项和启动轨迹；计划清理面板也在首次显示时才读取任务列表，卸载库存则在首次需要时单独加载。界面设置已并入统一偏好/Activity，不再创建 Cleaner Plus 专用 SettingsPage。

旧版异步 `auto_start` 布尔开关改为显式确认注册当前应用登录任务，并通过已扫描的统一启动项列表管理现有任务，因此“过期查询覆盖开关值”的旧状态模型已移除。该组回归契约由按需加载和新交互边界承接；此轮只做源码对照，未运行 Python 测试、Rust 测试或 UI 验证。

## 2026-11-18 Cleaner Plus 旧版计划清理日志只读接入

统一 Windows 计划清理日志列表现在同时发现 Rust 当前日志目录、旧版 Rust 固定目录和旧版 Cleaner Plus 配置目录下的 `scheduled_logs`。历史文件只读列出和预览，不复制、移动或删除；来源标签显示 Rust 或来源目录路径，避免同名日志混淆。列表按文件修改时间倒序并最多保留 200 项，预览仍要求文件名匹配、普通文件、路径不含重解析点且内容不超过 2 MiB。打开日志文件夹仍指向 Rust 当前写入目录。

定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；主机编译未验证 Windows 专属路径、真实旧配置目录或 UI，未运行测试。

## 2026-11-18 Cleaner Plus 计划预设和日志跟随数据目录

计划任务预设改为存放在所选 Cleaner Plus 数据目录根下。首次访问和目录切换前，优先从旧 Rust 固定目录迁入，再从 Python 定位目录补齐缺失预设；单文件沿用 4 MiB 上限，目标已有文件优先，旧源保留。Rust UI 和 `app-cli` 定时清理日志都改为在所选目录的 `scheduled_logs` 下读写；切换目录时按当前 Rust 目录、旧 Rust 固定目录、旧 Python 配置目录的优先顺序合并同名日志，再按源修改时间复制有效日志文件。单文件最多 64 MiB、最多 20,000 个文件/2 GiB，最多扫描 100,000 个目录项。超限会取消目录切换并保留当前选择与旧源。旧 Rust 固定目录和旧 Python 配置目录日志继续只读列出。

定向 rustfmt、`git diff --check` 及带 stub 平台函数的临时 host harness（配置目录、计划预设和日志 provider 非 Windows 路径）通过。完整 Windows 目标未编译；当前 sysroot 只有 `x86_64-apple-darwin`。未运行测试、Windows 任务或真实日志操作。

## 2026-11-18 Cleaner Plus 计划任务枚举回退迁入 Rust

Windows 计划清理任务仍先通过 Rust Task Scheduler COM provider 枚举。COM 连接或读取失败时，Rust 现在调用系统 `schtasks.exe /Query /FO CSV /V` 作为只读回退，解析任务状态、下次/上次运行、结果码、计划摘要和原始命令；仅收录根目录下名称带 Cleaner Plus 前缀的任务，并关联 Rust 卸载预设。运行任务仍经过既有精确 Rust CLI 命令校验；回退成功时，统一 UI 会在有界 Activity 会话诊断中记录一条不含路径的告警。

回退进程最多运行 20 秒，标准输出上限 32 MiB、错误输出上限 256 KiB；命令失败时每路错误上下文最多显示 2 KiB。输出超限、CSV 格式无效或匹配任务字段不完整时返回可见错误，并保留 COM 与回退错误上下文。整个回退仅查询，不创建、修改、运行或删除任务；实现不再依赖旧 PowerShell 查询路径。锁定离线 macOS unified-app Cargo 检查和 `git diff --check` 通过；macOS 检查不包含 Windows 平台 provider，本机也没有 Windows Rust target。未验证 Windows 编译、实机任务清单或 UI，也未运行测试。

## 2026-11-18 Ubuntu macOS ISO 打包流程迁入 Rust

新增 `app-macos-iso-packager` workspace CLI，将 Ubuntu 26.04 上把预构建 macOS `.app` 制作为 hybrid ISO 的校验、暂存、输出保护和 `xorriso` 编排迁入 Rust。复制阶段继续调用系统 `cp -a` 保留 bundle 的归档属性；`Applications` 链接、卷标规则、输出目录约束、已存在文件拒绝覆盖和临时目录清理均保留。`scripts/package_ubuntu.sh` 现在仅作兼容入口并转调 Cargo CLI。

这不是 Linux 原生应用包，也不覆盖 macOS `.app` 构建本身；`scripts/package_unified_macos.sh` 等其它平台打包入口仍待审计迁移。锁定离线 crate Cargo 检查、定向格式、脚本 `bash -n` 和 `git diff --check` 通过。当前主机为 macOS，未执行 Ubuntu/xorriso ISO 实际打包或 Linux 运行验证。

## 2026-11-18 macOS 统一应用打包编排迁入 Rust

新增 `app-macos-packager` Rust CLI，承接 macOS release 二进制、Finder Sync 扩展和输出 `.app` 路径校验；比对主程序与扩展架构；生成助手和主程序 Info.plist；组装二进制、Machunt 资源、图标及许可证；运行 Cargo 许可证收集、plist 校验和嵌套 ad-hoc 签名，再发布到目标路径。原主程序 Info.plist 的文档类型、UTI、URL scheme、Sparkle 与权限声明保存在资源模板中，逐字对照旧脚本数据一致。`scripts/package_unified_macos.sh` 现为 Rust CLI 的兼容入口。

此切片迁移的是打包编排；应用运行时仍打包 MIT 许可的第三方 Machunt Bash 扫描器，必须在其 Rust 替代功能完成并复核后再清理该资源。其它 PowerShell/Python 源码及 Linux 原生应用发布路径仍未完成整体审计。锁定离线 Cargo 检查、Rust 格式、入口脚本语法、模板及 Finder plist/entitlements 的 `plutil -lint`、CLI 帮助运行通过；随后用本机现有 release 主程序和 Finder 扩展在临时目录生成 `.app`，三个 plist 校验及嵌套 ad-hoc 签名验证通过。未启动 GUI 或做设备运行验收；许可证收集发现 52 个 crate 缺少本地许可证文件，产物仅供本地预览并已移除。

## 2026-11-18 Machunt 系统安全态势首段迁入 Rust

应用内 Machunt 扫描现由 Rust 直接运行固定路径的 macOS 系统命令，检查 SIP、FileVault、防火墙、Gatekeeper、SSH 远程登录和远程管理服务。每个命令最多运行 4 秒、标准输出最多读取 256 KiB；失败、超时或输出无法识别时标为诊断提示，不把未知结果误判为关闭。禁用 SIP 和 Gatekeeper 仍按 critical 扣 30 分，其他已确认的关闭/开启风险按旧脚本的 medium 规则扣 4 分。Rust 结果与剩余 Machunt 报告合并，发现数量上限仍为 300。

随包 MIT 脚本新增 `--native-system-posture`；只有与 `--app-integration` 同时使用时，应用才跳过旧脚本第 1 节，独立脚本运行方式保持原行为。来源仍为上游 `mobinert/machunt` v2.0.0，MIT 许可证文本继续随包。其余第 2–23 节及可选第 24 节仍由 Bash 执行；Machunt 脚本和许可证不得在完整替代、差异审查和发行复核之前清理。

验证：定向 Rust 格式化、`bash -n OSXUtility/Resources/machunt.sh`、`git diff --check` 及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，编译保留既有 dead-code 与 block future-compatibility 警告。未运行 Machunt、macOS 系统状态探测、测试、GUI 或 Windows/Linux 构建；该主机检查只覆盖 macOS 条件分支。

## 2026-11-18 Machunt LaunchAgent 检查迁入 Rust

应用内 Machunt 的第 2 节现由 Rust 复用 macOS 启动项 plist 读取能力，扫描 `/Library/LaunchAgents`、`/Library/LaunchDaemons`、当前用户 `~/Library/LaunchAgents`；以管理员运行时再扫描 `/System/Library/LaunchAgents` 和 `/System/Library/LaunchDaemons`。只检查启用的非隐藏 `.plist`，只读跟随 plist 符号链接，依照上游优先读取 `Program`、回退 `ProgramArguments[0]`。Apple 签名不告警；Developer ID 项仅在 `spctl` 明确拒绝/报告未公证时记 medium；adhoc、unsigned、invalid 和命中临时/共享/隐藏路径规则的项目按 high 记录，可为同一项目分别记录签名与路径发现。分数继续按上游分别扣 4/12 分并并入 300 条报告上限。

plist 枚举最多 500 个文件、16 MiB、30 秒（已开始的单 plist 转换最多再运行 3 秒）、单文件 1 MiB。签名与公证命令各最多 4 秒、每个输出流最多 256 KiB；新项目检查至少预留 8 秒命令预算，使签名阶段总计不超过 90 秒。随包 MIT 脚本新增 `--native-launch-persistence`，仅与 `--app-integration` 同时使用时跳过旧第 2 节；普通独立脚本行为不变。应用内第 1、2 节已由 Rust 接手，仍有第 3–23 节及可选第 24 节依赖 Bash，不能清理 Machunt 脚本或许可证。

验证：定向 `rustfmt --check`、`bash -n OSXUtility/Resources/machunt.sh`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、Machunt/签名扫描、GUI 或 Windows/Linux 构建；macOS Cargo 检查覆盖本机条件分支，但没有验证真实 LaunchAgent 数据或系统目录权限。

## 2026-11-18 Machunt 注册后台项目检查迁入 Rust

应用内 Machunt 的第 3 节现代后台项目部分现由 Rust 调用 `/usr/bin/sfltool dumpbtm`。逐行提取与上游一致的 `Name:` 字段，将每个非空名称作为低级别信息发现，标题最多 256 字符、每项扣 1 分；固定说明仍引导用户到系统设置查看发布者和状态。用户登录项的 Apple Events 查询在原 app-integration 模式本来就被跳过，本次继续保持跳过。

命令最多运行 8 秒、每个输出流最多 2 MiB；结果显示仍受 Machunt 300 条上限约束，额外名称计入隐藏数量并继续计分。工具缺失时不产生项目，超时/输出超限提供通用诊断和截断状态。随包 MIT 脚本新增 `--native-background-items`，只与 `--app-integration` 同时使用时跳过旧第 3 节；普通独立运行行为不变。第 1–3 节已由 Rust 接手，剩余第 4–23 节和可选第 24 节仍依赖 Bash，因此仍保留脚本和许可证。

验证：定向 `rustfmt --check`、`bash -n OSXUtility/Resources/machunt.sh`、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、`sfltool`、Machunt、GUI 或 Windows/Linux 构建；没有核对真实系统后台项目数据。

## 2026-11-18 Machunt Cron/LoginHook/emond 检查迁入 Rust

应用内 Machunt 的第 4 节告警现由 Rust 生成可见发现：`/etc/crontab`、`/usr/lib/cron/tabs/*`、`/var/at/tabs/*` 每个存在项按 medium 扣 4 分；用户根目录偏好中的 `LoginHook` 和仅 root 检查的全局 `LoginHook` 各按 critical 扣 30 分；`/etc/emond.d/rules` 中发现不含 `SampleRules` 子串的项目时按 medium 扣 4 分一次。此前这些模块的 JSON 发现仅以 “other findings” 计数；Rust 现在以 Persistence 类别显示标题、路径和有限长度的详情。

cron/at 目录枚举最多 1,000 项、20 秒；`defaults read` 单次最多 4 秒、每个输出流 256 KiB；emond 同样限 1,000 项。超限显示通用截断提示并保留已发现结果。用户 crontab 内容、cron 文件内容和 `/etc/periodic` 文件列表只写入上游完整文本报告，不进入 app-integration JSON；应用原本不显示这些文本，本次仍保持界面范围不变。MIT 脚本新增 `--native-persistence-misc`，仅与 `--app-integration` 同时使用时跳过旧第 4 节；独立脚本不变。第 1–4 节的 app 可见检查现由 Rust 接手，剩余第 5–23 节和可选第 24 节仍依赖 Bash。

验证：定向 `rustfmt --check`、脚本 `bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、Machunt、`defaults`/cron/emond 查询、GUI 或 Windows/Linux 构建；未检查真实系统计划任务。

## 2026-11-18 Machunt Configuration Profiles 检查迁入 Rust

应用内 Machunt 第 5 节现由 Rust 分别调用 `profiles list -all` 和 `profiles show`，按上游大小写不敏感的 `attribute`、`profileIdentifier`、`_computerlevel` 子串判断是否存在需复核的配置描述文件。命中任一标记时只显示一条 warning 发现并扣 12 分；Rust 不保存或展示原始配置内容。独立运行的上游脚本仍按原行为将完整输出写入文本报告。

每条命令最多运行 8 秒、每个输出流最多 2 MiB；查询失败、超时或输出超限均提示检查结果不完整，不将未知状态当作干净状态。MIT 脚本新增 `--native-configuration-profiles`，只与 `--app-integration` 同时使用时跳过旧第 5 节，独立运行行为不变。应用内第 1–5 节已迁入 Rust，仍有第 6–23 节及可选第 24 节依赖 Bash。

验证：定向 `rustfmt --check`、`bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、Machunt、`profiles` 命令、GUI 或 Windows/Linux 构建；未读取实际配置描述文件。

## 2026-11-18 Machunt Kernel/System Extensions 检查迁入 Rust

应用内 Machunt 第 6 节现由 Rust 检查 `kextstat` 与 `systemextensionsctl list`。内核扩展结果按上游顺序排除含 `com.apple` 的行并丢弃表头；系统扩展仅保留含 `enabled` 或 `activated`、且不含 `com.apple`/`teamID` 的行。每个匹配行以 Driver 类别显示 warning，扣 4 分；原始描述仅限长并清理控制字符。

两条命令分别限时 8 秒、每个输出流最多 2 MiB；异常、超时和输出超限会显示通用不完整提示，工具缺失按无结果处理。MIT 脚本新增 `--native-kernel-extensions`，仅配合 `--app-integration` 跳过旧第 6 节，独立运行保持原样。应用内第 1–6 节已迁入 Rust，第 7–23 节及可选第 24 节仍依赖 Bash。

验证：定向 Rust 格式、脚本 `bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、Machunt、真实 kext/system extension 查询、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt Running Processes 检查迁入 Rust

应用内 Machunt 第 7 节现由 Rust 获取 `ps -axo pid=,user=,comm=` 列表，跳过非绝对路径、失效文件及 `/System`、`/usr/lib`、`/usr/libexec`、`/usr/sbin`、`/usr/bin` 路径，并对其余二进制调用 `codesign -dvv`。Apple/Developer ID 签名不告警；adhoc、unsigned、invalid 每项按 high 扣 12 分；命中 `/tmp`、`/private/tmp`、`/var/tmp`、`/Users/Shared` 或 `.Trash` 的路径独立按 high 扣 12 分，同一进程可有两项发现。

进程表最多读取 4 MiB、查询限时 8 秒；最多处理 1,000 个目标进程，总签名扫描最多 45 秒，单次 codesign 最多 3 秒、每个输出流 128 KiB。查询异常或缺少系统命令时提示状态不完整。结果只记录有限长进程字段，不保留 codesign 原始输出。MIT 脚本新增 `--native-running-processes`，仅配合 `--app-integration` 跳过旧第 7 节；独立脚本行为不变。应用内第 1–7 节已迁入 Rust，第 8–23 节及可选第 24 节仍依赖 Bash。

验证：定向 Rust 格式、脚本 `bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、Machunt、进程/签名查询、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt Network/Hosts 检查迁入 Rust

第 8 节只向上游完整文本报告输出 lsof 监听/已建立连接信息，没有 `record` 告警；应用只消费 JSON，随后删除临时报告，因此 app-integration 直接跳过此段，界面和评分保持不变。第 9 节的 hosts 映射由 Rust 读取 `/etc/hosts`：按原规则跳过 `fetch-github-hosts` 托管区块、去掉注释、忽略默认 localhost/broadcasthost 项；其余每行以 Hosts 类别显示 warning、路径 `/etc/hosts`，每项扣 4 分。DNS/proxy 行同样只写上游信息报告，不进入应用 JSON，所以集成模式不执行这些无界面输出探测。

hosts 内容最多读取 1 MiB，超过或读取中断显示通用不完整提示；发现受现有 300 条上限限制。MIT 脚本新增 `--native-hosts-mappings`，仅配合 `--app-integration` 跳过旧第 9 节；第 8 节只在独立脚本模式执行，独立脚本输出保持原样。应用内第 1–9 节已由 Rust 或无界面段落裁剪接管，第 10–23 节及可选第 24 节仍依赖 Bash。

验证：定向 Rust 格式、脚本 `bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、真实 hosts 读取、Machunt、lsof/scutil、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt SUID/SGID 与 Shell Startup 检查迁入 Rust

第 10、12、16 节只将浏览器扩展、最近修改文件和下载项写入上游文本报告，不记录 JSON 发现；应用集成不展示该报告，现仅独立脚本扫描。第 11 节由 Rust 在 `/Applications`、`/Users`、`/tmp`、`/private/tmp`、`/var/tmp`、`/Library` 查找普通文件的 SUID/SGID 位，按 `-xdev`、排除包含 `/System/` 的输出行处理；每个匹配项沿用 high/-12 评分和原 JSON 的 other-findings 计数，不新增 UI 详情。目录遍历最多 100,000 项或 30 秒，并汇报不完整状态。

第 13 节 Rust 扫描用户五个 shell rc 文件及 `/etc/zshrc`、`/etc/profile`，复用上游命令检测表达式并排除 `path_helper` 行；每个命中文件记 medium/-4、仍计入 other findings。单文件读取上限 1 MiB。MIT 脚本新增 `--native-suid-files`、`--native-shell-startup`，仅与 `--app-integration` 配合时跳过旧区段，独立运行行为保持原样。应用集成第 1–13 节已迁入或明确省略无 UI 的信息段；第 14、15、18–23 节仍由 Bash 执行，第 17 节原本已在 app-integration 禁用，可选第 24 节待审计。

验证：定向 Rust 格式、脚本 `bash -n`、`git diff --check` 和离线 macOS app-unified Cargo check。未运行测试、SUID 文件扫描、shell rc 扫描、Machunt、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt IOC 与 TCC 访问检查迁入 Rust

第 14 节由 Rust 检查 8 个固定 IOC 路径，每个存在项沿用 critical/-30；随后递归检查三个 LaunchAgent/LaunchDaemon 根目录中 basename 含小写 `apple` 的项目，按 `Program`、回退 `ProgramArguments[0]` 读取目标，并复用 Machunt 签名判断。非 Apple 签名的每个目标沿用 high/-12。原 app JSON 不识别此模块明细，Rust 继续仅计入 other findings 与评分。

文件枚举最多 1,000 项，Apple 命名候选最多 500 项、总计 45 秒；PlistBuddy 单命令最多 4 秒/128 KiB，签名复用 4 秒/256 KiB 限额。第 15 节 Rust 检查 PATH 中是否有 sqlite3，以及用户 TCC 数据库、root 下系统 TCC 数据库能否打开；sqlite3 缺失时 medium/-4 一次，数据库不可读时每个范围 medium/-4。成功读取时原脚本只输出未进入 JSON 的信息，本迁移不展示数据库内容。两个新开关仅在 `--app-integration` 配合时跳过旧区段；独立 Machunt 保持原样。应用集成第 1–15 节已迁入或裁剪无 UI 信息段；剩余第 18–23 节待迁移，第 17 节原本已禁用，可选第 24 节待审计。

验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check。未运行测试、IOC/TCC 真实读取、Machunt、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt Local Accounts 与 SSH Keys 检查迁入 Rust

第 18 节 Rust 读取本机用户清单及 `IsHidden`、`UserShell`、`UniqueID` 属性；隐藏、UID≥500 且 shell 不是 `/usr/bin/false` 或 `/sbin/nologin` 的用户沿用 critical/-30。有效 UID 非 root 时 sudoers 检查只产生原 medium/-4 提示；root 时跳过 `README` 和隐藏项，检查 `/etc/sudoers.d/*` 中的 `NOPASSWD|ALL *= *\(ALL` 规则，每个命中文件沿用 critical/-30。管理员组及普通用户列表只是 info，不进入 app JSON，因此 Rust 不额外查询或展示。

第 19 节分别检查 `/var/root/.ssh/authorized_keys` 和 `$HOME/.ssh/authorized_keys` 的可读文件；每个含至少一条非空、非注释行的文件沿用 medium/-4。authorized_keys 正文只用于计数，不保存密钥内容；当两个路径相同仍按上游循环分别计数。key 文件以非阻塞方式打开并确认是普通文件，避免异常路径（如命名管道）挂住扫描。DSCL 查询单次 2 秒、每流 256 KiB，用户最多 1,000 个、账户段总计 45 秒；sudoers 最多 1,000 项、每文件 1 MiB；key 文件最多读取 1 MiB。

新增 `--native-accounts` 与 `--native-ssh-keys` 只在 app-integration 一起使用时跳过旧 shell 区段；独立 Machunt 保持原行为。应用 JSON 原本把这两节告警计入 other findings，Rust 保持该计数和评分、不新增详情。验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app Cargo check；未运行测试、DSCL/文件扫描、Machunt、GUI 或 Windows/Linux 构建。

## 2026-11-18 Machunt 重复 ARP 地址检查迁入 Rust

第 20 节中网关、Wi-Fi 名称和 ARP 邻居原始列表只是信息文本，没有进入 app JSON；Rust 只查询 `arp -an` 并保留重复 MAC 检查。匹配上游小写 MAC 表达式，任意地址重复即沿用一条 medium/-4 finding，不保存邻居明细。ARP 查询最多 8 秒、每个输出流最多 1 MiB；命令缺失维持无告警，超时或输出超限标记结果不完整。`--native-network-neighborhood` 仅在 app-integration 下跳过旧第 20 节，独立脚本保持原行为。验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app Cargo check；未运行测试或真实 ARP 查询。

## 2026-11-18 Machunt 安全更新状态检查迁入 Rust

第 21 节的 XProtect/XProtect Remediator 版本仅输出为 info 文本，应用 JSON 不消费；Rust 只检查 `com.apple.SoftwareUpdate` 的 `ConfigDataInstall` 和 `CriticalUpdateInstall`。任一值严格等于 `0` 时，沿用一条 high/-12 告警，不记录原始偏好值。每条 `defaults read` 命令最多 3 秒、输出每流 64 KiB；缺少命令、超时或输出超限生成通用“不完整”备注，不推断安全更新已关闭。`--native-security-updates` 仅在 app-integration 下跳过脚本段；独立 Machunt 保持原样。验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app Cargo check；未运行测试或读取本机安全更新偏好。

## 2026-11-18 Machunt 环境 plist 注入检查迁入 Rust

第 22 节应用集成实际只消费 `$HOME/.MacOSX/environment.plist` 存在时的 alert（high/-12）；其 PlistBuddy 展开的内容只是文本。上游对 LaunchAgent/Daemon 中 `DYLD_*` 的遍历依赖 `LAUNCH_DIRS`，而该数组只在 app-integration 跳过的第 2 节中初始化，因此应用模式原先不会产生这类 finding。Rust 精确保留实际 app 行为：只检查该路径是否为普通文件，不读取 plist 内容；`--native-environment-persistence` 只在 app-integration 下跳过旧段，独立脚本中的 DYLD 遍历不变。验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app Cargo check；未运行测试或读取本机环境 plist。

## 2026-11-18 Machunt 受信任证书检查迁入 Rust

第 23 节由 Rust 在当前用户范围调用 `security dump-trust-settings`；有效 UID 为 root 时再检查管理员范围的 `-d` 输出。复用大小写不敏感的 `Cert [0-9]+:` 行检测，任一范围出现记录即沿用一条 high/-12 finding；不保存或展示证书信任输出。每条命令最多 10 秒、每流 2 MiB；命令不可用、超时或超限时用通用备注标记检查不完整。`--native-trusted-certificates` 只在 app-integration 下跳过旧第 23 节，独立脚本保持原样。此后 app 集成的第 1–23 节均已迁入 Rust 或按既有 JSON/UI 行为省略；可选第 24 节仅由独立脚本 `--deep` 启用，app 从不传入该参数。验证：定向 Rust 格式、`bash -n`、`git diff --check` 和锁定离线 macOS app Cargo check；未运行测试或读取本机信任设置。

## 2026-11-18 Machunt 应用审计解除 Bash 运行依赖

应用审计现在直接以 Rust 初始化 100 分/A 级报告及有效 UID 权限备注，再合并各 Rust collector；已移除 app 运行时的 Bash 启动、summary JSON 临时文件和上游摘要解析。macOS `.app` 不再复制 `machunt.sh`，仍保留 MIT license notices。仓库中的上游脚本暂时保留供独立 `--deep`/报告流程使用，直到其余 CLI 行为审计完成。验证：定向 Rust 格式、锁定离线 macOS app Cargo check、packager 锁定离线 Cargo check 和 diff check；未生成新 app 包、运行安全扫描、测试或 GUI。

## 2026-11-18 Kudu 首次运行向导迁入 Rust

统一应用新增 egui Material 四步首次运行向导：语言选择仅提供简体中文、繁体中文和英语；推荐设置保留登录启动、系统托盘，以及 Windows 每周一 9:00 清理扫描。关闭向导前需明确完成；选择的语言、托盘状态和完成标记写入 Rust 偏好。旧 Windows Kudu 配置存在时，首次读取会导入 `onboardingComplete`、语言与托盘偏好，并在完成时回写 Kudu 兼容设置，避免旧数据重复触发向导。

登录启动按平台执行：Windows 新建的 OSXUtility 计划任务经过完整启动项扫描和目标可执行文件核验，并带 `--startup` 参数；目标确为当前程序的旧任务会被复用。macOS 使用用户 LaunchAgent，参数包含 `--startup`，并在目标路径或启动参数过期时安全更新且重新加载；迁移会先注销旧 `SMAppService.mainApp` 项，新 LaunchAgent 设置失败时尝试恢复旧项。Monitoring 中原 `SMAppService.mainApp` 控件仍可单独重新注册登录项。Linux 以有界原子写入维护带所有权标记的 XDG 自动启动项，禁用时只删除可验证的本应用文件。新建的三平台登录项在托盘可用时启动后进托盘；Windows 已存在的匹配任务会保留原始参数。Windows 周期任务复用 Rust Kudu 计划存储，仅在没有其它已启用计划时创建；每周扫描的 `autoApply` 为 false，不会自动删除文件。自启失败写入限频 Activity 会话诊断。

复核补齐旧 Windows Kudu 已完成向导用户的 `settings.runAtStartup` 迁移：读取 Rust 偏好时最多导入一次；登录项操作成功后清除待迁移状态，失败则保留到下次启动重试。向导未完成或旧配置缺少布尔值时不应用旧自启值。此迁移仍沿用 Rust 登录项实现和 Activity 诊断，不运行旧 Electron 代码。

定向 Rust 格式化与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、实际登录启动操作或 Windows/Linux 构建；主机只有 macOS Rust target，Windows 任务计划和 Linux XDG 文件操作尚未运行验证。Cleaner Plus Python 页面/旧更新源、Kudu Electron 其它未迁功能及 PowerShell 源码仍未完成审计，因此本次不清理非 Rust 组件。

## 2026-11-18 Cleaner Plus 更新器与登录自启源码复核
旧 Python 更新器读取的是 C Cleaner Plus 自身的 Gitee 更新 JSON，做版本/稳定或测试通道比较后打开 C Cleaner Plus 的 GitHub 发布页；它不下载或安装更新。上游仓库标识为独立 Windows Python/PySide6 产品，当前 feed 为 0.8.4，因此不把旧产品的更新地址接到 OSXUtility Rust 程序。统一 OSXUtility 的 Windows/Linux 更新 feed、制品签名和安装替换契约仍待定义。

旧 Cleaner Plus 登录自启通过 `schtasks` 按任务名创建/删除并带 `/F` 覆盖；统一 Rust Startup 现在要求显式确认，扫描不完整或有未验证同名任务时拒绝写入，确认目标为当前可执行文件并复核创建结果，现有统一启动项清单承接状态显示和管理。旧异步 `auto_start` 查询与 generation guard 已由这一交互模型取代。此源码复核确认的是更新器边界和登录自启对等，不代表剩余 Python 主程序、两份回归用例、其他 PowerShell/Kudu/Machunt 行为全部迁完；不据此清理旧源码。

## 2026-11-18 Cleaner Plus 规则估算异常诊断

规则估算页面现把意外 provider 失败、worker 中断，以及未取消且未触及预算上限的部分扫描结果写入共享 Activity 会话诊断。每次估算最多记录一条通用错误，不带规则路径；页面仍保留原有逐规则错误和细节。用户主动停止或安全预算耗尽不作为后台错误记录。

该面板仅编译于 Windows 条件分支；本机 macOS 锁定离线 Cargo 检查不覆盖该分支，未运行 Windows target 编译、测试、估算或 GUI。

## 2026-11-18 Cleaner Plus 诊断导出失败记录迁入 Rust

Cleaner Plus 旧版诊断日志写入失败时会记录后台错误；Rust Activity 导出此前只向页面展示详细错误。本次在导出失败时补记一条限频、无路径的 Activity 会话错误，页面仍显示原有详细错误。用户取消文件选择不属于失败，不会生成诊断记录。

定向 Rust 格式检查、`git diff --check` 和锁定离线 macOS `app-unified` Cargo 检查通过；未运行测试、GUI 或真实导出操作。

## 2026-11-18 pi-rust 工作区信任错误诊断

统一 Rust 聊天现在在读取工作区信任状态失败时记录通用 Activity 错误，并继续以未信任模式运行；状态写入失败也进入 Activity，同时页面保留原有配置错误提示。UI 将已显示的信任判定传给会话启动，避免启动阶段二次读取产生前后不一致。通过 UI 以外的调用若无法读取信任配置，则以配置错误结束启动。

定向格式检查、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-agent -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI 或 Windows/Linux 构建。

## 2026-11-18 macOS 启动 plist 可疑配置审计

BeagleX Rust 启动项审计复用已有受限 plist 解析，新增 Kudu 上游 `analyzePlist` 的五类只读启发式：程序位于临时目录或隐藏目录、curl/wget 启动时访问 HTTP(S) URL、固定脚本工具运行编码/混淆内容，以及 `RunAtLoad` 与 `KeepAlive` 同时启用且程序位于非标准目录。现有启动项清单保留 ProgramArguments 和 plist 真值状态供判定；发现作为简中、繁中、英语的复核提示同时进入 BeagleX 复合审计，不执行命令、不修改启动项、不将结果加入可隔离文件 finding。无发现提示和页面说明已同步覆盖新检查。

该项只覆盖当前 macOS 活动 LaunchAgents/LaunchDaemons 审计范围；不代表 Kudu 全量扫描迁移完成，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false。格式化及锁定离线 macOS `cargo check` 通过；未运行测试、GUI、真实 plist 扫描或 Windows/Linux 构建。

## 2026-11-18 HTCondor 跨平台安装编排迁入 Rust

原 `scripts/install-htcondor.sh` 的参数解析、平台与发行版检测、官方包下载和 SHA-256 校验、Windows MSI 启动、macOS tarball/launchd 安装及 Linux 安装流程已迁入独立 `app-htcondor-installer` Rust CLI。旧 `.sh` 转发入口已删除；直接使用 `cargo run --locked --release -p app-htcondor-installer -- [options]`，或运行发布构建生成的 `htcondor-installer`。已有统一 Rust Windows 页面继续负责主节点/执行节点角色设置；此独立安装器只安装 HTCondor。

Linux 仍按原发行版白名单下载并运行 HTCondor 官方 `get.htcondor.org` 脚本，以配置上游签名软件源和依赖；该第三方安装器不是项目自有源码迁移范围。上游项目为 [htcondor/htcondor](https://github.com/htcondor/htcondor)，其源代码采用 Apache-2.0；本工程不捆绑或修改上游安装器/软件包。选择 `current` 时跟随官方当前通道，`stable` 映射到 25.0。若之后改为随本工程分发上游文件，须同时纳入对应 LICENSE 与 NOTICE。

Windows PowerShell 的 `CentralManager` / `Execute` 角色流程也已接入 Rust standalone CLI，并复用统一 Rust `WindowsComputeSharing` provider。新参数 `--role`、`--central-manager`、`--plan-only`、`--log-path` 对应原角色选择、执行节点地址、只读计划预览和操作日志路径；安装计划沿用相同 MSI 属性、SHA-256 校验、静默安装和接受的退出码。Rust 对节点名/地址执行现有安全校验。完成调用点与打包引用审计后，已删除旧 `scripts/compute/InstallHTCondor.ps1`，并从 `Sha256Sums.txt` 移除其过期条目；其它 PowerShell 组件仍需逐项迁移及审计。

验证：定向 `cargo fmt --check`、锁定离线 `cargo check`、CLI `--help` 与 macOS `--dry-run`、`sh -n`、`git diff --check`。只在 x86_64 macOS 主机编译/运行安全路径；没有运行安装、下载、MSI、launchd、Linux vendor 脚本、测试或 Windows/Linux 目标构建。Windows 角色安装仍需有 Windows Rust target 的主机编译验证。

## Windows Rust 构建动作分发迁入 Rust（2026-11-18）

`runtimes/build-orchestrator` 承接原 `scripts/BuildRust.ps1` 的 Validate、Format、Lint、Test、Build、Release、ReleaseTool 七种动作，调用项目本地 `rustup` 与固定 Windows GNU toolchain。Rust 入口保留本地 Cargo/Rustup/MinGW 前置条件检查、Cargo/rustc 并发进程检测、Cargo 退出码传播，并以目标目录文件锁防止两个分发动作并发执行。新增 `BuildMain` 和 `FinalizeRelease` 动作，直接调用 Rust `antidefender-release` 的 `build-main`、`release` 或 `validate`；`MainOnly`、LauncherOutputPath 及发行验证选项由 Rust runner/发行 CLI 验证。相对 LauncherOutputPath 按调用目录解析并在构建前限制到项目 `outputs/` 下，发行 CLI 再检查保留路径、重解析祖先和文件类型。`BuildDefenderExe.ps1` 与 `FinalizeAntiDefenderRelease.ps1` 现在只做 PowerShell 参数适配并调用 Rust runner；旧 PowerShell 文件仍是兼容入口。

这只迁入构建和发行编排，不代表 PowerShell 源码整体清理完成。最终清理前仍需将兼容入口改为直接使用 Rust runner/Cargo，并审计其它第一方 PowerShell、Kudu JS/TS 及上游保留源码。当前仅在 macOS 主机对 helper 执行锁定离线 Cargo 检查和 Clippy；未执行 Windows PowerShell、Windows GNU 目标、测试、发行或 MinGW windres。

## 2026-11-18 POSIX 持久化审计接入共享 Kudu 扫描契约

Linux cron/systemd 用户服务与 macOS cron/launchctl 持久化审计现在由 `PosixKuduMalwareScanner` 实现共享 `KuduMalwareScanProvider`，将可疑配置映射为只读 `MalwareScanAdvisory`，并通过统一进度、部分结果、扫描警告及非文件审查项计数返回。子进程使用共享取消令牌；显示位置和命令内容仍按控制字符与长度上限清理。POSIX 安全页改为消费共享扫描结果模型，保留三语提示和原有只读行为。共享结果新增可选 `warnings` / `itemsReviewed` 字段；为空/零时不序列化，以维持既有 Windows JSON 载荷形状。

该提交当时只迁入 POSIX 持久化审计；后续 POSIX ClamAV 文件扫描见下方记录。它没有单独代表全量 Kudu 扫描迁移完成，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false。

## 2026-11-18 POSIX 扫描发现摘要授权器

新增 Unix-only `app-platform-posix::PosixMalwareActionProvider`，目前实现共享 `MalwareScanResultRegistrar`：只接受绝对且规范的扫描根和根目录内普通文件；拒绝符号链接链、文件系统 `/` 扫描根、特殊文件、超过 2 GiB 的文件和超过 128 个扫描根；最终文件用 `O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK|O_NOCTTY` 打开并计算 SHA-256。缺失/格式错误/不匹配的扫描摘要会拒绝整批授权；成功记录仅在进程内保留，最长 24 小时且最多 10,000 项。后续隔离、恢复和忽略名单接口须与该授权账本共用同一实例。统一 app 仅在 Unix 编译目标依赖该平台 crate。

该 crate 目前提供授权登记与撤销能力，后续 POSIX ClamAV 扫描已将可安全取得摘要的发现登记到同一进程内账本；它仍未实现隔离、恢复和允许名单操作，因此没有向用户暴露文件处置按钮，也不构成 Kudu 完整文件扫描迁移完成。此前该 registrar 切片的锁定离线 macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` 通过；未运行真实文件操作。

## 2026-11-18 POSIX ClamAV 文件扫描接入共享结果

Linux/macOS 共享 `PosixKuduMalwareScanner` 现在除持久化配置外，还只读扫描当前用户实际存在且不是符号链接的 Downloads、Desktop、Documents 目录；ClamAV 缺失、扫描目标不可用、输出/时间受限、病毒库过期或摘要捕获失败都会保留部分扫描状态与原因。扫描进程响应取消令牌。可安全取得摘要的 ClamAV 发现经过 POSIX provider 的根目录、无跟随符号链接打开和内容哈希复核后登记到同一个进程内授权账本；其余发现仍显示为不可操作的只读结果。统一 POSIX 面板更新为三语文件与持久化扫描摘要。

目前该面板不提供隔离/恢复/允许名单动作；POSIX provider 仍须实现并审查完整共享 `MalwareActionProvider` 生命周期后才能开放操作。扫描范围是用户三个常用目录，不覆盖整个磁盘；YARA 与 Kudu 全量功能仍未完成，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 保持 false，旧语言源码不具备清理条件。锁定离线 macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` 和 `git diff --check` 通过。未运行测试、ClamAV 实际扫描、GUI、Linux/Windows 目标构建或文件处置。

## 2026-11-18 POSIX Kudu 隔离生命周期与共享 Material 安全页

Linux/macOS 的 `PosixMalwareActionProvider` 现实现共享恶意软件处置接口：隔离仅接受本进程扫描授权且文件摘要未变化的普通文件；使用当前用户私有数据目录、进程间非阻塞文件锁、原子预写清单及 macOS/Linux 原子防覆盖同文件系统移动；恢复前重新校验隔离文件摘要、原始路径、扫描根范围和目标占用；允许名单按 SHA-256 持久化，扫描会抑制匹配内容并撤销旧授权。允许名单读取失败时检测仍显示，但不授予处置授权。Linux 只采用当前用户主目录下的 `XDG_DATA_HOME`，并拒绝符号链接、非当前用户所有或组/其他用户可写的已有父目录。元数据、条目数、目录枚举与内容校验总量均有上限。

POSIX ClamAV 与 cron/systemd/launchctl 扫描现复用统一 Kudu Material 安全页的扫描结果、取消、隔离/恢复、允许名单和 Activity 历史；Kudu 云端 YARA 更新控件现在也在 POSIX 显示，并仅由用户手动触发。旧的只读 POSIX 面板封装已由共享面板取代。`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false：当前 POSIX 文件范围仅包括现存 Downloads、Desktop、Documents，Kudu 其他上游扫描阶段尚待迁移；本次没有清理 Swift/Python/C#/PowerShell/JS/TS/shell 源码。

定向 Rust 格式检查、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` 通过。未运行测试、真实 ClamAV 扫描、隔离/恢复/允许名单文件操作、GUI 或 Linux/Windows 目标验证。检查只证明安装的 macOS target 编译通过。

## 2026-11-18 POSIX YARA-X 独立扫描

Security 的独立 YARA-X 页面现在在 macOS/Linux 使用统一 app 内的 Rust provider，默认扫描当前用户目录，也支持自定义普通文件或目录。provider 校验活动提交、YARA-X crate 版本、ReversingLabs 来源、MIT 许可证、活动规则数及编译数据库 SHA-256；扫描安全打开普通文件、跳过符号链接，对单文件 128 MiB、总读取量 4 GiB、250,000 文件、100,000 目录、每文件 30 秒、总扫描 24 小时、100,000 匹配和 16 MiB 输出设限，跳过/超限会报告 partial。匹配仅展示复核，不进入隔离动作。

macOS 应用打包器在找到有效活动数据库时只复制活动版本及 `ActiveVersion.txt`、manifest、MIT LICENSE 和 `.yarc` 到 `Contents/Resources/databases/yaraX/`。这套 ReversingLabs 独立扫描规则仍与 Kudu 云端 YARA bundle 分开；独立扫描的 POSIX 在线更新与 Linux 安装包资源放置仍未迁移。YARA 独立扫描的 macOS Cargo check 通过不代表实际扫描或 app 组装完成；本次未运行测试、扫描、GUI、实际打包或 Linux/Windows 目标构建。

## 2026-11-18 POSIX Kudu 云端 YARA-X 扫描与手动更新

POSIX Kudu 恶意软件扫描现在读取独立的 `https://cloud.usekudu.com/api/yara-rules` bundle，按 Darwin/Linux 文件名标记筛选规则。用户可从共享 Material 安全页手动更新；请求不跟随重定向，使用 60 秒超时和 50 MiB 上限，沿用共享 bundle 文件名/数量/单文件限制及按排序规则内容验证 SHA-256。SHA-256 只检查内容完整性，不验证发布者身份。只有当前平台规则通过 YARA-X 编译后才会暂存并激活；缓存放在 POSIX 私有应用数据目录，保留先前有效版本作回退。扫描最多 20,000 个文件、100,000 个目录、单文件 50 MiB、累计读取 4 GiB、每文件 5 秒、总计 30 分钟和 500 个命中；符号链接、不可读项及上限均按不完整结果处理。

命中会按上游语义忽略 `susp_xored_url_in_exe` 和 `filenameOnly` 规则，严重度元数据忽略大小写，`SUSP.*`/`SUSP_*`/`vulndriver` 命中默认不勾选。可安全取得的文件摘要经过 POSIX 处置授权流程；允许名单命中会抑制检测，授权失败时仅显示且不可处置。扫描范围仍限于当前 Rust POSIX Kudu provider 配置的现存 Downloads、Desktop、Documents；它不代表上游全量扫描阶段，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 继续为 false。该 cloud bundle 与 ReversingLabs 独立 YARA-X 规则不是同一规则集。

锁定离线 macOS `cargo check`、定向 rustfmt 和 `git diff --check` 通过。未运行测试、真实云端更新、规则扫描、文件处置、GUI、Linux/Windows 目标构建或 app 打包；实际 POSIX 运行行为未验收。

## 2026-11-18 POSIX Kudu 双扩展文件名启发式

POSIX Kudu 文件扫描现在将上游 `Suspicious.DoubleExtension` 检查作为独立启发式运行，不再依赖云端 YARA-X 规则缓存。对有界发现列表中的普通文件，Rust 在拒绝符号链接的打开流程中读取扫描快照并计算 SHA-256；命中显示为高危、默认选中、来源“启发式”，仍须通过同一摘要授权账本才能执行隔离等动作。若同一文件已有有效 YARA 签名命中，保留签名结果而不重复增加双扩展发现。缓存不可用时仍显示文件名启发式结果，同时明确报告签名阶段不可用及部分扫描。

本次只补齐这一启发式的缓存独立性；POSIX Kudu 扫描仍局限于当前配置的现存 Downloads、Desktop、Documents，不能据此宣告其余平台/系统扫描阶段迁移完成。`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 保持 false，旧语言源码继续保留。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 与 `git diff --check` 通过。未运行测试、无规则缓存/有效缓存下的实际扫描、文件操作、GUI 或 Linux/Windows 构建。

## 2026-11-18 macOS Kudu 代码签名完整性扫描

macOS Kudu 文件扫描现在对 `.app`、`.dylib`、`.so`、`.bundle` 目标运行 `/usr/bin/codesign --verify --deep --strict`，签名有效或文件未签名均不报威胁；只有输出明确指向无效/被修改签名或封存资源损坏时才报告高危 `OSX.TamperedBinary`。Rust 命令使用无 shell 参数调用、10 秒单目标超时、64 KiB 诊断上限、扫描取消和总扫描时限；命中目标在验证前后以拒绝符号链接的安全读取取得摘要，只有验证期间内容保持不变的发现才进入处置授权。错误、超时、不可读内容、变化内容或遍历上限会标记结果不完整。Linux 继续按平台检测使用 ClamAV；macOS 代码签名作为 native 阶段，若系统另有 ClamAV，Rust 也保留该额外扫描。

仍只扫描 POSIX Kudu provider 配置的现存 Downloads、Desktop、Documents，未达到全盘或所有上游阶段覆盖；`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false，不清理旧语言源码。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 和 `git diff --check` 通过。未运行测试、实际 codesign 检查、签名篡改样本验证、隔离动作、GUI、Linux/Windows 构建或打包。

## 2026-11-18 POSIX Kudu 平台扫描目录扩展

POSIX provider 按每个根目录配置最大深度和文件数，并按上游 Darwin/Linux 清单扩展扫描根。除 Downloads、Desktop、Documents 外，Linux 增加用户主目录浅层、`/tmp`、`/var/tmp`、`/dev/shm`、用户本地 bin/config/share、`/usr/local/bin` 和 `/opt`；macOS 增加用户主目录浅层、`/tmp` 与 `/private/tmp`、`/var/tmp`、`/Users/Shared`、用户及系统 LaunchAgents/Daemons、StartupItems、用户 Application Scripts/Services/Workflows、bin、Applications 和 Application Support。显式加入 `/private/tmp` 可兼容 macOS `/tmp` 的符号链接别名，同时由规范化去重。POSIX 内部保留原生 `PathBuf`，不会将扫描根有损转换；由于共享威胁和文件动作接口使用 UTF-8 字符串，完整路径非 UTF-8 的根或候选文件会跳过并标记扫描不完整。只纳入现存普通目录，根路径规范化并去重；文件和目录重复时去重；不跟随符号链接。每根目录沿用上游 maxDepth/maxFiles；整体仍限制 20,000 个候选文件、100,000 个目录、每文件 50 MiB、累计读取 4 GiB、30 分钟和 500 项发现。扫描结果的隔离/允许名单授权根随配置同步扩展。

ClamAV 递归扫描仍只对三个常用用户目录运行，避免无意中把系统/共享目录扩大为 ClamAV 全递归范围；其它配置根由 YARA-X、双扩展启发式和 macOS 代码签名阶段按文件类型扫描。Kudu 扫描尚未覆盖全部 Windows 阶段或全部上游行为，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false；旧语言源码不清理。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 和 `git diff --check` 通过；未运行测试、真实目录扫描、ClamAV/YARA/codesign 扫描、文件操作、GUI 或 Linux/Windows 构建。

## 2026-11-18 POSIX Kudu Hosts 系统完整性检查

POSIX Kudu 扫描现在只读检查 `/etc/hosts` 中受保护域名是否映射到非安全地址，并将发现加入不可隔离/不可加入允许名单的系统完整性 advisories。实现拒绝符号链接，限制文件 1 MiB、单行 8 KiB、20,000 行及 256 项提示；检测文件读取异常、非 UTF-8、异常映射与超限并将扫描标记为 partial。繁简中文和英语均本地化提示类型、位置及不完整警告；扫描详情只显示受限域名与映射目标。

该阶段补上了上游 POSIX `checkHostsFile()` 行为，仍不代表 Kudu 的脚本内容扫描等阶段全部迁入；`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 维持 false，不清理旧语言源码。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 和 `git diff --check` 通过；未运行测试、真实 Hosts 检查、GUI、Linux/Windows target 构建或打包。

## 2026-11-18 四项并行 Rust 迁移

### POSIX 独立 ReversingLabs YARA-X 规则更新

独立 YARA-X 扫描页在 macOS/Linux 增加手动规则更新。来源为 [ReversingLabs YARA Rules](https://github.com/reversinglabs/reversinglabs-yara-rules)，跟踪 develop 分支并在每次更新时先取得完整提交 SHA，再按该不可变 SHA 下载 ZIP；提交 SHA、归档摘要、规则来源、引擎版本、规则数量及许可证路径记录在每个规则版本的 manifest 中。上游当前 README 标明 MIT，并说明传统 YARA 使用要求至少 3.2.0 与 PE/ELF modules；Rust 更新器使用工作区锁定的 YARA-X 1.22.1 编译规则，在私有用户目录中验证后安装版本目录（最多保留 3 个有效的 updater 版本），并原子切换活动版本。规则源码不作本地修改；保留下载版本中的 LICENSE。此规则集仍与 Kudu 云端 YARA bundle 分开。

下载/API、ZIP 条目、解压内容、规则数量/大小、include 路径和编译结果均有上限及路径检查；网络、解压和规则读取支持取消，版本激活失败时原活动版本不被覆盖。YARA-X 的同步规则编译无法中断，取消在编译前后生效。macOS/Linux 扫描器优先读取有效的用户更新版本，再回退到随包规则。锁定离线 macOS Cargo check、定向 Rust 2021 rustfmt 和 diff check 通过；未做真实下载、规则编译运行、扫描、Linux 构建或 GUI 验收。后续补入 Linux `APPDIR`、XDG 数据目录和可执行文件前缀下的资源发现；仓库尚无独立 Linux packager，安装包复制与运行仍未验证。

### POSIX Kudu 脚本内容分析

Windows Kudu 扫描原有的脚本扩展名识别、正则指标和命中阈值现在集中在 app-core，POSIX Kudu 扫描复用同一分析逻辑。仅处理扫描根发现的普通脚本文件，单文件限制 5 MiB、累计读取限制 512 MiB，并共享扫描总时限；检测结果携带扫描快照 SHA-256，经既有 POSIX 授权账本后才可执行文件处置。同路径的既有 ClamAV/YARA 命中优先，避免重复呈现；读取失败、超限和规则发现不完整会报告 partial，并在 Material 安全页本地化检测名、指标详情及警告。

本次增加脚本阶段，不表示 Kudu 全部上游扫描阶段已迁移；`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false，旧语言源继续保留。

### Cleaner Plus 设置目录读取诊断

Rust Cleaner Plus 设置区域读取当前数据目录失败时，以路径无关的消息写入会话 Activity 诊断；相同失败状态只记录一次，读取恢复后允许后续的新失败再次记录。后续切片也为定位文件写入/删除失败增加路径无关的去重 Activity 诊断。原页面错误仍负责用户操作反馈；Windows 专属 UI 路径未在 Windows 目标编译或运行。

### Defender 联合扫描更新策略输入兼容

Rust `CombinedScanUpdatePolicy` 现在对 ASCII 大小写不敏感地解析 UpdateThenScan 与 LocalScan，与 PowerShell `ValidateSet` 的 token 语义保持一致，同时将其他值拒绝为无效输入。app-core 格式检查及离线编译通过；app-cli 在当前 macOS 构建因既有 Windows 专属源码重复定义失败，Windows 目标和包装脚本实际运行未验证。

## 2026-11-18 第二轮 Rust 迁移切片

### Cleaner Plus 定位文件写入诊断

设置页切换或重置 Cleaner Plus 数据目录时，如果原子写入/删除目录定位文件失败，Rust 以固定且不含路径或原始系统错误的消息写入会话 Activity；同一失败状态只记录一次，后续操作成功后重新启用诊断。原设置页仍显示底层操作错误。内部错误阶段标识由 Windows provider 导出为单一常量，避免调用层和 provider 的字符串漂移。未运行 Windows 目标构建或设置 UI。

### Linux YARA-X 资源目录发现

Linux 独立 YARA-X scanner 现在从 `APPDIR/usr/share`、`XDG_DATA_HOME`、`XDG_DATA_DIRS` 与可执行文件安装前缀的 `share` 目录发现 `osxutility`/`OSXUtility/databases/yaraX`。资源仍经过现有活动版本、manifest、许可证、引擎版本和摘要校验。该切片只补运行时发现；仓库没有独立 Linux packager，未新增打包/复制流程，也未做 Linux target 编译或安装运行验证。

### Defender 维护 CLI 模式大小写兼容

Rust `app-cli` 的维护模式解析现在对 ASCII 大小写不敏感，与 `InvokeDefenderMaintenance.ps1` 的 `ValidateSet` 行为一致；现有模式集合和派发保持不变。脚本中列出的 19 个旧模式均有 Rust 解析/派发分支。仅做静态复核与 diff 检查，未运行测试、构建、PowerShell 或 Windows 目标行为。

### Linux Kudu 原生 ClamAV 补扫

Linux 保留对 Downloads、Desktop、Documents 的递归 ClamAV 扫描，并新增一次有界的 `--file-list` 调用，对 Kudu 文件发现阶段在这些根目录以外找到、且扩展名符合上游 Linux 原生扫描名单的文件补扫。文件清单最多 20,000 项、单路径 16 KiB、总清单 8 MiB；文件最多 50 MiB、总扫描文件体积 4 GiB，复用 10 分钟扫描期限和既有输出上限。清单使用私有临时文件，路径要求 UTF-8、无换行、为允许扫描根内的非符号链接常规文件；重复项去除。补扫发现沿用已有摘要指纹、allowlist 与动作授权账本，结果仍受 500 项总上限约束；跳过文件、超时、输出截断、过期签名库或结果不完整时标记 partial。未运行真实 ClamAV 扫描或 Linux 目标构建。该补扫只扩大 Linux 原生 AV 的候选覆盖，不代表 Kudu 全阶段迁移完成。
# 2026-11-18 四项 Rust 迁移补充

四项迁移切片接入现有 Rust 功能边界：

- Defender 维护 CLI 统一 ASCII 大小写参数解析，拒绝重复参数和带值开关；PowerShell 兼容入口显式使用 UTF-8 输出并支持 `ANTI_DEFENDER_PROJECT_ROOT` 定位 Rust CLI。兼容入口仍被仓库测试、README、哈希清单和归档脚本引用，待外部可达性确认后再决定清理。
- macOS/Linux POSIX Kudu 恶意软件扫描从上游同一份 `config.json` 读取 `settings.exclusions`，在目录遍历、YARA/脚本候选和 macOS 签名候选阶段应用大小写不敏感路径前缀与 `*.ext` 规则。存在排除项时不启动无法表达过滤条件的递归 ClamAV 扫描；Linux 对已过滤的有界文件清单继续扫描，macOS 和 Linux 均把覆盖缩小通过 partial 状态报告。新增的 POSIX Kudu 设置入口复用 Rust Material 设置面板，允许查看、添加和删除排除项及编辑共享清理设置；Windows 专属注册表备份模式控件仍只在 Windows 显示。保存会原子替换同一份 `config.json`，限制 1 MiB、拒绝符号链接，并在提交前复核配置内容和文件身份。原子写入保留其它根字段及未修改的嵌套设置，临时文件使用 `0600` 权限。具体 POSIX 文件写入和 macOS/Linux UI 运行仍需平台验证。
- 新增 workspace crate `app-linux-packager` / `package-unified-linux`，接受预构建的 little-endian ELF64 x86_64 或 AArch64 文件，生成解压至 `/opt/osxutility` 的 `.tar.gz`。归档包含 desktop entry、应用图标、README、第三方声明和 `LICENSES/`；可选活动 ReversingLabs YARA-X 数据须与当前引擎版本兼容，并通过 manifest 来源、规则数量、MIT 文本、compiled rules SHA-256 和反序列化校验。该 CLI 负责打包，不构建 Linux 二进制，也尚未接入统一发行编排。
- Cleaner Plus 残留卸载项的注册表路径增加右键复制和三语成功反馈；注册表路径不提供文件系统打开/定位操作。

锁定离线 macOS host `cargo check -p app-linux-packager --target x86_64-apple-darwin` 和 `cargo check -p app-unified --bin osxutility-unified --target x86_64-apple-darwin` 已通过；编译有既有 dead-code 与依赖 future-incompatibility 警告。未构建 Linux/Windows 目标、未组装实际 Linux 归档、未运行测试或 UI。Kudu 完整覆盖仍未完成，未清理非 Rust 源码。

## 2026-11-19 四项 Rust 迁移审查与修复

- Windows Microsoft Store 注册预检现在会在当前用户包查询失败后继续检查设备级包，并将首次查询错误保留为诊断。Rust 仍遵守禁用策略，不尝试重新注册；PowerShell 旧模块在策略下可能继续尝试，因此完整行为对等尚未完成。该旧模块仍有 SHA 清单项，本批次未删除。
- POSIX YARA-X 独立规则更新现在以提交 SHA 使用稳定 ZIP 缓存名。只复用活动 manifest 中提交/URL/版本/许可证字段匹配且 ZIP SHA-256 与其记录一致的普通文件；损坏普通缓存会删除重下，链接和非普通项失败关闭。实际解压的安全文件句柄会重新校验 SHA-256；ZIP 条目、路径、许可证、规则编译和活动指针校验沿用原限制。缓存发布为 best-effort，失败只显示诊断，不阻止已验证规则激活。
- Hosts 更新检查确认现有 Rust UI/provider 和 Windows CLI 已覆盖主功能。旧模块未见代码调用，发行清单排除 scripts；自定义 HTTPS 来源没有产品调用方，无法确认其为活跃用户功能，本次未新增入口也未删除兼容源。
- PowerShellRuntime 模块未发现活动调用点；关联旧调用只在归档脚本，Release 明确排除 `scripts/` 和 `runtimes/powershell/`。未新增 Rust PowerShell 下载器。Rootkit 五项检测在 Rust core 与 Windows provider 中均有对应；PowerShell 兼容入口将 RootkitDetect 模式转发给 Rust CLI，旧模块仍由维护测试导入。

定向 Rust 2021 `rustfmt --check`（保留现有导入顺序）、`git diff --check` 通过。锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified --target x86_64-apple-darwin` 通过，存在既有 dead-code 与 `block v0.1.6` future-incompatibility 警告。首轮检查发现 POSIX 维护结果参数数量错误并已修正后重跑通过。未运行测试、Windows target 编译/运行、真实规则更新、GUI 或 Linux 构建。整体迁移仍未完成，未清理旧语言源码。


## 2026-11-19 迁移进度续

- Linux 独立 ReversingLabs YARA-X 打包路径已通过静态复核：Rust packager 在生成归档前校验活动版本、manifest 来源与提交、MIT 许可证文本、YARA-X 引擎版本、compiled rules SHA-256、反序列化和规则数量；macOS packager 具有对应资源校验。本轮没有重复增加打包实现，Linux 目标构建和归档运行仍未验证。
- POSIX Kudu 上游对照发现 macOS LaunchAgents/LaunchDaemons plist 的配置启发式未迁入 Rust。新增 macOS 专用有界扫描：从已有排除规则处理后的文件发现结果选取 plist，以拒绝符号链接的安全读取获得摘要，再经 stdin 调用系统 `plutil` 支持 XML/二进制解析；单文件 1 MiB、总读取 64 MiB、转换输出 1 MiB、命令 5 秒、全扫描复用 30 分钟限制。检测临时/隐藏路径、URL 下载、混淆脚本、RunAtLoad+KeepAlive 非系统程序和失效目标；至少两项才报告，并复用摘要授权账本。检测名、详情和 partial 警告支持简中/繁中/英语。
- Cleaner Plus 规则商店行双击现会选中并通过现有 Rust provider 下载导入，行为与 Python 上游相同。PowerShell `ReportWriter.psm1` 未接入活跃产品/发行路径；活跃 Rust 报告写入器现递归脱敏 JSON/Markdown 字符串，包括 Markdown 摘要。
- 当前非忽略工作树源码计数：Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS 552、Rust 716、shell 6、cmd/batch 1。项目迁移与 legacy 引用门仍未完成，因此本轮没有删除 Python/PowerShell 源码；POSIX Kudu 全覆盖标记仍为 false。
- 定向 Rust 2021 格式检查、`git diff --check` 和锁定离线 macOS `app-unified` 检查通过，存在既有 dead-code 及依赖 future-incompatibility 警告。未运行测试、Windows target 编译、Linux 构建/打包、实际 plist 扫描、GUI 或平台运行验证。

## 2026-11-19 第四轮 Rust 迁移

- Linux `package-unified-linux` 增加显式 `--build <output.tar.gz> --target <triple>` 模式，调用 Cargo `--locked --release` 构建 `app-unified`，然后交给现有 ELF 验证与归档流程；支持 x86_64 与 AArch64 GNU Linux target。既有 `<linux-elf> <output.tar.gz>` 打包方式保留。当前 macOS 主机无法验证 Linux target 构建和归档运行。
- Cleaner Plus 全盘大文件结果路径增加右键复制、打开、在文件管理器中定位，并复用已有三语文案及跨平台文件操作实现。
- Windows Store 策略预检在当前用户已注册 Store 时仍报告禁用策略，同时不尝试重新注册；Windows 目标运行未验证。
- POSIX Kudu 与上游扫描阶段的静态对照没有发现本轮新增可确认缺口；不代表实际平台扫描运行已验证。
- 本轮定向 rustfmt、`git diff --check` 与 locked/offline macOS `cargo check` 通过；未运行测试、Linux/Windows target 构建、Linux 包组装、扫描、文件操作或 GUI 验收。迁移及旧语言清理门仍未完成。

## 2026-11-19 第五轮 Rust 迁移

- 移除 `scripts/package_unified_macos.sh` 与 `scripts/package_ubuntu.sh`。两者只转发至 Rust packager；README 现直接调用 `app-macos-packager` 和 `app-macos-iso-packager`。此改动退役启动脚本，不改变 packager 行为。
- ClamAV 运行时复用判断现在除检查已记录版本和文件布局外，还通过限时、有界输出的 `clamscan.exe --version` 核实活动程序版本。可选 `Version.txt` 若存在则须匹配；构建期 bundle 可不带此文件。取消和重装回滚路径保留。
- Win11 Upgrade Compatibility 在写回滚 journal 前复核原注册表快照，避免外部状态变化导致留下可误用于回滚的记录。journal 仍在注册表修改前持久化。最终读取与注册表写入之间没有跨进程 compare-and-set，仍有并发竞态窗口。
- Cleaner Plus 全盘扫描现在按 SSD/HDD/未知介质沿用 Python 的 12/2/4 worker 档位；聚合线程数按 `min(24, max(max(per_root), sum(per_root)))` 计算。各盘 MFT 检查仍串行，MFT 失败的盘共用最多 24 个 worker 的目录回退队列。保留每盘 4096 待处理目录上限、扫描根、结果上限、取消、排除、错误上限、排序和删除流程。
- Windows Kudu 上游阶段对照没有发现其他新增可确认缺口；YARA include、独立发布者签名协议及实际规则命中等价仍待验证。PowerShell `CombinedScanFlow.psm1` 的旧 ClamAV 全局门槛只有测试/归档调用者；当前 Rust 支持单独选择引擎和逐引擎跳过，未把旧全局门槛移入活跃流程。
- README 更新了自更新现状：Rust 已实现 macOS 签名 Sparkle 检查/安装、稳定/测试/夜间通道和每日通知偏好；Windows/Linux 自更新仍需定义产品自有 feed、签名与替换契约。
- 静态格式检查、`git diff --check` 与锁定离线 macOS host `cargo check`（`app-unified`、`app-integration`、`app-platform-windows`）通过，含既有 dead-code 与依赖 future-incompatibility 警告。该主机只安装 `x86_64-apple-darwin` target；本次 Windows `cfg` 实现未被 Windows target 编译或运行。未运行测试、GUI、真实 ClamAV、注册表操作或 Linux/Windows 构建和打包。
- 当前 tracked 源码计数：Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS 553（含一个 `.mjs`）、Rust 716、shell 4、cmd/batch 1。Python/JS/TS 仍包含上游源码；全部迁移与旧语言清理条件尚未满足。

## 2026-11-19 第六轮 Rust 迁移

- Cleaner Plus 规则扫描或清理 worker 在当前任务代次意外断连时，现在写入最多三次、无路径信息的 Activity 会话诊断。页面错误与清理状态未知的历史结果保持原样；该规则面板为 Windows 专用，本机没有 Windows target 编译或运行验证。
- Windows Kudu 云规则使用扁平 `.yar` 文件拼接编译。Rust 对这条路径关闭 YARA include 解析，避免 include 借用 worker 当前目录；独立受限规则树编译器仍保留经过根目录校验的相对 include。上游及 Rust 均未通过实际规则编译/扫描进行运行验证。
- 当前源代码已具备 Cleaner Plus 规则表可缩放列和 POSIX Kudu 持久化排除规则路径；迁移台账中的缺失说法已更正。pi-rust `prepare_extensions` 虽为公开 API，但当前 pinned 实现仍将加载诊断接到 `NullDiagnostics`，且没有安全的公开注入参数，保留为待解决迁移项。
- 第一方 PowerShell 可达性审查在本批范围内未发现新的活跃功能缺口；不因此删除上游、供应商或兼容文件。Kudu 全覆盖仍为 false，整体迁移和非 Rust 源码清理继续未完成。

静态检查：Rust 2021 格式检查与 `git diff --check` 通过。未运行测试、Cargo 构建、Windows/Linux target 编译、扫描、GUI 或平台运行验证。

## 2026-11-19 第七轮 Rust 迁移
- Cleaner Plus Windows 登录启动仍使用 --startup 识别启动项，但窗口是否启动后隐藏只由已保存的托盘启用和启动隐藏偏好决定。
- Kudu Security 共用 Material 面板现在折叠展示扫描 provider 的真实根目录、每根最大递归深度/文件数和平台文件扩展名，并提供简中、繁中、英语文案。
- 本轮只补齐 Kudu 覆盖卡片展示；扫描阶段覆盖和跨平台运行验证仍未完成，KUDU_SCAN_FULL_COVERAGE_MIGRATED 继续为 false。PowerShell/build-release 审计未发现新增活动迁移差异；BuildRust.ps1 仍作为 Windows clean-checkout bootstrap 保留。
- 验证限于源代码独立审查、定向 Rust 2021 格式检查和 git diff --check。没有 Cargo 构建、测试、扫描、GUI、Windows/Linux target 构建或运行验证。

### Cleaner Plus 托盘图标显隐切换

启用系统托盘时，单击托盘图标应在窗口显示状态与隐藏到托盘状态间切换；若窗口处于最小化状态，点击应恢复并聚焦。托盘菜单中的“显示主窗口”继续执行明确的恢复动作。跨平台托盘库在 Windows 会为双击发出额外的双击和释放事件，在 macOS/Linux 可能分别发出两次普通点击；Rust 实现需去重，保证一次双击最多触发一次切换。

### Kudu 已保存 CVE 计划任务兼容

Windows Kudu 计划执行已保存的 `cve-scan` 任务时，使用现存只读保存凭据查询第一页全部严重级别结果，并将漏洞数量写入计划历史；不提交已安装应用清单、不应用修复，也不把漏洞详情复制到历史。任务仍保留为旧配置兼容项，新建计划列表不展示该任务。同步请求前后检查取消状态；凭据、API 或查询失败通过现有计划 partial/error 路径呈现。Kudu 计划调度本身目前仍只接入 Windows。

## 2026-11-19 Cleaner Plus 磁盘空间 worker 断连诊断

Rust 磁盘空间页面的扫描、删除或定位 worker 发送端意外断连时，现记录最多三次、固定且不含路径或异常文本的 Activity 会话诊断。已有页面错误、任务状态以及删除结果不确定时清空旧扫描结果的行为保持不变。诊断不能证明任务实际完成或清理结果；Python 源码继续保留。定向 Rust 2021 `rustfmt --check` 与文件级 `git diff --check` 通过；未运行测试、构建或 Windows 运行验证。

## 2026-11-19 pi-rust 与 Kudu 功能补齐

- Agent Settings 增加 pi-rust `doubleEscapeAction` 的 `tree`、`fork`、`none` 三种选择，默认沿用上游 `tree`；统一聊天仅在输入框聚焦且空、会话空闲、无附件及待处理交互时响应两次无修饰键 Esc。复用现有会话树和分叉动作，保留上游 500 ms 窗口。egui 输入事件没有逐事件时间戳，UI 停顿期间延迟处理的一帧可能无法精确匹配上游按键间隔；该边界已记录，实际桌面验证待完成。
- Windows Kudu Privacy Traces 本轮只补充两个上游目标：Windows Recent 与 Office Recent 目录的直接 `.lnk` 子项。行为对照源为 [AdventDevInc/kudu](https://github.com/AdventDevInc/kudu)，v3.8.0，commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`，MIT；本轮没有复制或修改上游源文件。候选默认不选中，批量全选跳过，逐项确认后进入现有回收站流程；Material UI 对这两个目标提供三语说明和每页 300 项的审核分页。清理收据沿用现有 `path_logging=false` 脱敏，不持久化详情路径。注册表 MRU、Jump Lists、固定项目、macOS/Linux 痕迹和 shell history 未迁移；对应非 Rust 源码保留。
- Cleaner Plus worker 断连诊断、POSIX Kudu exclusion UI 与无新增安全扫描缺口的源码审计，以及本节 pi-rust/Kudu 子集均不是全量迁移完成证明。后续仍需验证编译和目标平台运行；Kudu 全覆盖及非 Rust 组件清理门继续关闭。
- 2026-11-19 增量（更正）：pi-rust `rpi.pet` 已支持宽屏转录/状态卡并排布局；Cleaner Plus 页面操作结果及错误进入限量 Activity 日志和现有诊断导出。POSIX Kudu Privacy Traces 支持 Linux GTK/KDE、macOS Recent Items、标准 shell/REPL 历史以及仅限用户主目录内非符号链接父目录的自定义 `HISTFILE`；macOS quarantine-event 数据库仍待迁移。Windows Recent 与 Office Recent 的直接 `.lnk` 清理已通过现有 Kudu system-cleaner/App Space 流程接入；Windows 注册表 MRU、Jump Lists 等其他范围仍待迁移。具体本批能力与验证见下方 Batch 13 记录。

## 2026-11-19 第十三批 Rust 迁移

- POSIX Kudu Privacy Traces 新增自定义 `HISTFILE` 候选，仅接受主目录内的绝对路径；所有父目录经保留的目录文件描述符和 `O_NOFOLLOW` 逐级打开，最终文件仍须通过普通文件、单链接和扫描身份复核。三语说明已注明限制。macOS `LSQuarantineEvent` SQLite 清理仍未接入。
- Windows Kudu Privacy Traces 的 Recent 与 Office Recent 直接 `.lnk` 子项已在 Rust 中可达：候选默认不选、逐项审阅及显式确认、身份复核后移入回收站。本批复核确认已有实现，没有增加第二套 provider；注册表 MRU、Jump Lists 和固定项目仍未迁移。
- Cleaner Plus 重复文件页现在最多选择 32 个扫描根，规范化、去重并移除重叠根，在统一的 200,000 项/30 秒预算内跨根分组。每个副本保留其根、大小和修改时间，处置前复核根索引、路径包含关系、文件身份/元数据与完整 SHA-256；零字节文件不进入候选。Windows 系统盘路径目前仍可扫描，但系统盘候选不能移入回收站，这与 Python 版隐藏 C 盘选择器存在行为差异。
- Material Agent 聊天新增受信任工作区内的 `@` 文件/目录补全：`@` 显示有界工作区建议，`@name` 使用上游评分排序，`@folder/name` 在对应子树递归搜索；方向键选择、Tab 插入。后台扫描按代次取消，不跟随符号链接、不读文件内容，并限制目录项、目录数、深度和建议数；隐藏、常见构建输出及敏感名称会过滤。pi-rust 的 yank-pop（Ctrl+Y/Alt+Y）和字符跳转（Ctrl+]/Ctrl+Alt+]）此前已实现，已从待迁列表更正。
- 当前工作树源文件数：Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1。文件数不是功能完成率；Python、PowerShell 和 JS/TS 上游/兼容源码仍有未迁移或待审范围，本批没有删除旧源码。
- 验证：受影响叶文件定向 `rustfmt --check` 与 `git diff --check` 通过；最终集成后执行 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`，macOS host 检查通过。仍有既存 Android integration/Homebrew dead-code 和依赖 future-incompatibility 警告。未运行测试、GUI、文件系统操作、Windows/Linux target 构建或运行。Rust 全工程迁移及旧语言清理门仍未完成。

## 2026-11-19 第十四批 Rust 迁移

- Cleaner Plus More Clean 的 Windows 重复文件扫描现与 Python 的驱动器选择边界对齐：扫描根选择不预选目录，并拒绝 C: 与运行时识别出的 Windows 系统盘路径；UI 会过滤遗留/新选中的不支持根并显示三语提示。候选回收站保护保持独立。Python 的四条 C: 默认排除目录因整块 C: 根已拒绝，无需另行遍历；没有新增 Windows hidden/system 属性规则。
- Linux 包目录搜索新增 Zypper 后端，仅当当前 APT/DNF/Pacman 搜索工具不可用时回退使用。结果受现有输出与数量上限约束，只供查询，不开放安装/卸载，也未扩展 Zypper 库存清单。命令行为依据 [openSUSE Zypper 文档](https://doc.opensuse.org/documentation/tumbleweed/zypper/) 与 [Zypper 手册](https://manpages.opensuse.org/Leap-15.6/zypper/zypper.8.en.html)。
- macOS `LSQuarantineEvent` SQLite 清理本批只完成上游/安全契约审查，没有新增实现。上游需执行 `secure_delete`、删除表行及 WAL checkpoint；现有 Rust privacy provider 只支持锚定保留目录 fd 的截断/删除。改用路径子进程会引入数据库在启动与身份复核之间被替换的竞态，且缺少有界/可取消执行、行数和 WAL 状态结果；需先设计身份锚定的 SQLite/VFS 操作契约并验证系统 `sqlite3 -nofollow` 能力。
- Pi Markdown 链接本批审查未改代码：固定版本 `Markdown::render_document()` 只返回 ANSI 文本行，不提供链接目的地和渲染范围；标题也使用下划线样式，且链接标签等于 URL 时不呈现 URL 后缀，无法安全生成对应点击区域。需由上游暴露语义链接 span/目标并保持原渲染后再接入，仅放行 HTTP(S) 用户点击。
- 当前源文件数仍为 Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1；计数不代表功能完成率。本批不删除旧语言或上游源码。
- 验证：`linux_search.rs` 定向 `rustfmt --check` 与 `git diff --check` 通过；`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过，并保留既存 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。其他已修改的大文件整文件 `rustfmt --check` 仍报告未改区域的既有格式差异；已检查本批触及 hunk，未扩展改写无关区域。未运行测试、Linux/Windows target 构建、GUI、软件包搜索实机调用、SQLite 写入或文件处置。全工程 Rust 迁移和 legacy 清理门仍未完成。

## 2026-11-19 第十五批 Rust 迁移

- Cleaner Plus Toolbox 软链接与空间占用两页完成对照：当前 Rust 已覆盖对应用户操作与安全边界，没有新增源文件改动；软链接历史排序存在展示差异，但两端均选中最新记录。
- 缓存预设页补上首次进入时的一次只读扫描；等待主任务空闲后启动，手动重扫和迁移确认流程不变。
- 下载整理页的手动扫描在目录框为空时改用全部现存默认 Downloads/OneDrive 根，与 Python 版一致；手动指定根仍只扫描该根，自动进入扫描仍限定单个本机目录。无默认目录时复用现有简中/繁中/英语提示，说明文案同步说明清空目录框会扩大到所有默认根。
- 本批复核的范围仅为 `ToolboxPage` 的软链接、缓存预设、下载整理和空间占用四个功能与对应 Rust Material 面板，不代表整个 Cleaner Plus 多页 `main.py` 已完成迁移。Python 上游及测试保留；本批未删除旧语言或上游源码。
- 当前 tracked 源码计数仍为 Swift 0、C# 0、Python 3、PowerShell-family 220、JS/TS-family 553、Rust 724、shell 4、cmd/batch 1；文件计数不是功能迁移率。
- 验证：`git diff --check` 通过；本批修改的 Rust 代码 hunk 经格式复核，整文件 `rustfmt --check` 仍报告未改区域的既有格式差异。修复本地化后的 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过，并有既存 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、Windows/Linux target 构建、GUI、下载实际扫描或缓存迁移运行验收。全工程 Rust 迁移与 legacy 清理门仍未完成。

## 2026-11-19 第十六批 Rust 迁移审计

- Windows Kudu Privacy Traces 上游还包含 8 类注册表 MRU。现有 Privacy Traces flow 只支持带扫描身份的文件回收；注册表 cleaner 没有扫描值复核与相同显式确认契约，不能安全复用。Kudu 明确不清理 Jump Lists 文件，以免丢失混合存储的固定项目。本批未新增 Windows 源码。
- macOS quarantine SQLite 仍未迁移。需要对主 DB 与 WAL/SHM/journal 建立保留目录 fd、no-follow 的 VFS 操作，并具备有界可取消执行及 checkpoint 部分结果；调用路径子进程会破坏扫描时文件身份保证。
- 固定 pi-rust SQLite backend 只存储 durable journal frames；JSONL 仍是应用 canonical session repo，缺少 SQLite 会话归属、迁移/导出、fork/rebind、恢复与保留/删除契约。本批未启用 sidecar。
- Material 已渲染扩展 `UiComponent` 并显示注册能力摘要；固定上游 loader 使用 `NullDiagnostics`，当前 app 调用点没有 diagnostics 注入接口，启动 warning 尚不可见。本批完成接口审计，未修改 Rust 源码。
- 当前受跟踪源文件数量为 Rust 724、JS/TS 553、PowerShell-family 220、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。该统计仅为文件计数，不是迁移百分比；全量 feature parity、非 Rust 源码引用审计和旧语言清理仍未完成。
- 验证仅覆盖文档差异、Git whitespace 和 planning-file validator；没有运行测试或 Cargo 构建，也未进行 UI、Windows/Linux/macOS 行为验证。本批是审计记录，不关闭上述迁移项。

## 2026-11-19 Batch 17 Rust 迁移状态

本批完成四项局部对等补齐：Cleaner Plus 规则路径上下文菜单；POSIX Kudu 对系统安装目录 Full-trust vendor 文件仅跳过 YARA-X；Android CLI `android --help extra` 跟随固定上游首参数帮助分发；Pi Material composer 将 `EditorChange` 通过 app-agent 命令队列转到已批准扩展。新增界面复用既有三语文案，平台扫描行为仍由编译目标和运行时能力决定。

本批不表示全工程迁移完成：Kudu 扫描全覆盖标志仍为 false，Android 配方仍不可执行，Pi durable 会话和 loader diagnostics 仍有审计缺口，Cleaner Plus Python 主程序也仍含未迁页面。旧语言与上游源码继续保留，必须按功能完成 parity 和可达性复核后再清理。

验证：macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt 与 `git diff --check` 通过；未运行测试、GUI、真实扩展回调/扫描、Windows/Linux 构建或运行验收。

## 2026-11-19 Batch 18 Rust 迁移增量

- Android `adapt` CLI 无参数或使用 `-h/--help` 时显示有界的离线帮助并成功退出；未知子命令仍失败，帮助不连接设备。系统 Overview 首次应用清单加载期间显示 spinner 和既有三语扫描文案，刷新时保留已有数量。Cleaner Plus 大文件跳过选项增加简中/繁中/英语提示，准确说明 `.sys` 始终跳过，转储和虚拟机镜像由勾选项控制。
- Windows Kudu 注册表 MRU、macOS `LSQuarantineEvent` SQLite、Pi durable SQLite 与 canonical JSONL 的整合、Pi extension loader diagnostics 均完成接口审计但没有冒险实现。其身份快照/备份、descriptor-anchored SQLite VFS、canonical history contract 和 loader lifecycle 接口仍缺失。Kudu Windows 扫描阶段 2–7 没发现安全可证的功能差异。
- 当前 Git tracked source counts（显式扩展名组）：Rust 724、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件数量不是迁移完成率。全量 Rust parity 与 legacy 可达性审计未完成，本批未删除源码。
- 定向 Rust 2021 rustfmt、`git diff --check` 与锁定离线 macOS `app-unified` host Cargo check 通过。附加的 `app-unified` + `app-cli` 合并检查在既有 `app-platform-windows` 代码处失败：macOS host 编译暴露 Windows-only API 和 `kudu_recovery.rs` 重复定义；本批未改该路径。未运行测试、Windows/Linux target、GUI 或运行时验证。

## 2026-11-19 Batch 19 Rust 迁移增量

- Windows Kudu 无效快捷方式现在只在目标盘符/UNC 根可达且目标明确返回 `NotFound` 时标记为断链；权限错误、离线共享、根不可达及非 drive/UNC 路径均按未知跳过。既有扫描指纹复核、精确确认和回收站流程不变。
- macOS Machunt 第 19 节 `authorized_keys` 可读检查改用 `faccessat(..., AT_EACCESS)`，对齐 Bash `-r` 的有效 UID 语义，保留非阻塞打开、普通文件校验和 1 MiB 上限。Kudu macOS 数据库优化仍需 descriptor-anchored SQLite/VFS、sidecar 身份和取消/partial contract，不加入路径版 `VACUUM`。
- Android CLI `android check` 现仅对 Xiaomi/Redmi/POCO 用 `input keyevent 0`（KEYCODE_UNKNOWN）检查 `INJECT_EVENTS` 拒绝；只报告分类，不显示/保存命令输出，也不修改设置。`status-json` 的对应字段仍未迁移，保持 unknown。
- pi-rust `/` 自动补全不能脱离 extension-command 派发单独迁入：本工程 `send_prompt` 和扩展命令调用走不同通道；当前仅记录此接口缺口。
- tracked source count（固定后缀组）为 Rust 724、JS/TS 553、PowerShell 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数不表示迁移率；未删除 legacy 源码。
- 定向 `rustfmt --check`、`git diff --check` 与锁定离线 macOS app-unified host Cargo check 通过。app-cli 为 Windows 功能包；当前 MacPorts toolchain 未安装 Windows target 标准库，CLI 改动仅通过 Rust 格式解析。未运行测试、设备、快捷方式处置、Machunt 实际扫描、Windows/Linux target 或 UI 验收。

## 2026-11-19 Batch 20 Rust 迁移增量

- macOS Machunt section 16「最近下载的可执行文件」现由 Rust 只读扫描补齐：限 `$HOME/Downloads` 与 `$HOME/Desktop` 最近 14 天、深度 2、固定可执行扩展/权限候选，读取 `com.apple.quarantine` 来源字段。遍历、时间、xattr 与 finding 均有界；文件使用 no-follow/nonblocking 打开并核对 inode/device，无法安全检查时标记结果不完整。来源为本工程保留的 [Machunt](https://github.com/mobinert/machunt) v2.0.0 脚本，MIT；Rust 实现为本地受限重写，没有复制上游代码。提交 `f5cac4e5`。
- pi-rust Material 扩展活动卡现在也记录直接原生扩展命令回调的名称、成功/失败和耗时；每类历史限最近 64 条，不保存参数、输出、路径或凭据，不改命令派发与 keepalive。提交 `597ee458`。loader warning 诊断仍受 pinned `prepare_extensions` 的 `NullDiagnostics` 与私有 lease/lifecycle 阻塞。
- Android `status-json` 升级至 schema v6 并报告 `inputBlocked`：复用共享品牌族归一，仅在小米系设备执行 `KEYCODE_UNKNOWN` 检查，确定时为布尔值，无法确认时为 null 且进入 `unconfirmedFields`；非适用品牌与上游 false 语义一致。三语 CLI help 和 Android 上游映射表已同步。Windows-only status provider/CLI 未在当前 macOS host 做目标编译；Android 功能提交 `e049149c`。
- Windows Kudu registry MRU 仍不能安全使用通用逐值删除接口：缺少按 MRU 列表分组的身份快照/复核、全组备份、子键操作和部分失败时保留排序值契约。本批没有实现此功能。Pi durable SQLite/canonical JSONL、macOS quarantine SQLite、全量 legacy 可达性复核也保持开放；本批未删除旧语言源码。
- tracked source count（固定显式后缀组）为 Rust 725、JS/TS 553、PowerShell 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件数量不是迁移率。
- Rust 2021 定向 rustfmt、`git diff --check` 与锁定离线 macOS `app-unified` host Cargo check 通过；check 仅覆盖 macOS host 路径，未覆盖 Windows-only Android status/CLI。未运行测试、设备、GUI、Windows/Linux target 或 Machunt 实际扫描验证。

## 2026-11-19 Batch 21 Rust 迁移增量

- Pi Material Agent composer 为已注册原生扩展命令增加 `/` 前缀建议，最多显示 50 项，支持方向键选择和 Tab 补全。发送精确注册的 `/name args` 时复用 `invoke_extension_command` 的既有 callback 参数结构，不进入模型 prompt；未知 slash 文本、有附件草稿继续走普通 prompt，扩展自动发送倒计时不会执行 slash 命令。固定提示已加入简中/繁中/英语。此切片仅覆盖原生扩展命令，pi-rust 内建 help/clear/exit/model/context 与技能/模板资源命令仍未统一映射到 Material 动作。
- 固定 pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` 的普通 session JSONL 已由 Material 会话列表 `JsonlSessionRepo` 和上游 session pipeline 共用；durable SQLite 是分离的 journal-frame capability，并非完整 JSONL 历史。本批没有创建第二套历史存储。Windows MRU 与 macOS `LSQuarantineEvent` SQLite 经复核仍缺安全实现接缝：前者需要非提权且可验证的 HKCU 备份、精确分组快照和部分失败契约；后者需要覆盖主库/WAL/SHM 的 descriptor-anchored SQLite VFS。
- 当前 tracked source inventory：Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游/打包代码，不能表示功能完成率。Windows/Mac 安全缺口、pi-rust 内建命令映射与其他 legacy 可达性审计仍开放，本批没有删除旧语言源码。
- 定向 Rust 2021 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既存 Android integration/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI/扩展运行、Windows/Linux target 构建或运行。

## 2026-11-19 Batch 22 Rust 迁移增量

- Pi Material Agent composer 为内建和资源 slash 命令接入现有 Rust actions：`/clear`/`/new` 新建会话，`/exit`/`/quit` 关闭窗口，`/model` 唯一 ID 精确切换或打开现有选择器，`/context` 展开资源区，`/session` 打开会话选择器；注册扩展命令复用原回调 JSON，提示模板/技能复用 `invoke_template`/`invoke_skill`。自动补全包含这些可派发命令、原生扩展、模板与技能，简中/繁中/英语文案已添加。
- `/help`/`/?` 显示本地化“帮助清单未迁移”提示；其他尚未等价映射的 pinned pi-rust 内建命令会显示不可用提示，不再误发模型或由同名扩展覆盖。完整帮助、其余内建命令和模型选择器 query 预填仍未完成。
- Android Rust CLI 的空设备列表新增数据线、USB 调试授权、无线调试和准备指南提示。没有改变退出码、设备操作、确认或 JSON 行为；Windows app-cli target 未在本机编译。
- Cleaner Plus Settings 审计确认规则自动保存/保护/恢复、配置目录选择和重置、主题/语言/托盘、磁盘配置刷新、更新、诊断导出及自启动已在 Rust 对应流程覆盖。Python 的 `sidebar_style` 图文方向仍需全局导航与图标设计，本批未用占位图标实现。
- 当前 Git tracked source inventory：Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游和打包代码，不是完成率。Kudu Windows registry MRU、macOS quarantine SQLite、Pi 剩余内建命令/完整帮助、Cleaner 侧栏样式、其他 legacy 可达性和清理门仍开放；本批没有删除旧源码。
- 验证：四个变更 Rust 文件的 Rust 2021 `rustfmt --check` 与 `git diff --check` 通过；锁定离线 macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。没有运行测试、UI、Pi 扩展回调、Windows/Linux target、设备或跨平台运行验证。

## 2026-11-19 Batch 23 Rust 迁移增量

- pi-rust Material Agent 的 `/thinking` 现无参数时打开当前模型支持级别的 selector；带参数时接受 `off/minimal/low/medium/high/xhigh/max`（不区分大小写）并通过现有 session setter 即时设置。`/think` 按上游隐藏别名可手动使用但不出现在建议列表。无效值、当前模型无可选级别等提示使用简中/繁中/英语。`/compact` 忽略参数并复用现有 `ChatClient::compact()`、会话/轮次 guard 与异步 compact 状态；extension/resource 冲突仍由完整 built-in 保留表处理。
- Cleaner Plus 规则管理页增加临时视图排序：原始/保存顺序、名称、路径。排序不改 `rule_type_order`，仅原始顺序模式保留拖动和上下移动；名称/路径排序继续保留原有路径上下文操作。Batch 23 当时还未把大小估值关联到规则行，因此将按大小排序列作开放差异；Batch 30 复核确认后续已接入共享估值并支持按大小及方向排序，该差异现已关闭。
- Android Rust CLI `android finalize finish` 成功且 developer options 仍开启时，补充关闭建议、手机设置路径、已完成改动不会回滚的说明，并给出 Rust CLI `android finalize dev-off --serial <SERIAL> --confirm` 提示；既有精确交互确认、设备操作、退出码及 JSON 契约不变。
- 当前 tracked source inventory：Rust 726、JS/TS 553、PowerShell-family 229（`.ps1/.psm1/.psd1/.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游/打包源码，只描述文件数量，不是迁移完成率。本批未删除旧语言源码。
- 验证：5 个变更 Rust 文件的 Rust 2021 `rustfmt --check` 和 `git diff --check` 通过；锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。一次把 `app-cli` 也放在 macOS target 的联合检查在 `app-platform-windows` 失败（Windows 标准库 API 不可用，并报告该包条件定义的重复符号）；未尝试 Windows/Linux target 编译，因此 Android CLI 修改仍无目标平台编译证据。没有运行测试、GUI、设备或跨平台运行验证。

## 2026-11-19 Batch 24 Rust 迁移增量

- Pi Material Agent 增加 `/usage`：沿用现有会话用量折叠区和 generation-checked 累计详情加载；命令被保留为内建命令，不与扩展/资源命令冲突，空用量、临时会话提示和空 leaf 显示均有简中/繁中/英语文案。概览仍由现有会话事件更新，临时会话仍只显示现有概览。
- Cleaner Plus 规则管理增加估算大小列和默认从大到小的临时排序，点大小列可切换方向。估值按完整规则身份关联到既有估算结果，不新增扫描，也不更改持久化顺序；规则集变更会取消在途估算、清空旧进度并丢弃过期代次结果。
- Android CLI lane 对照后无代码改动：Python `quickapp check` 会默认收集用量并显示 handler 名称，而 Rust 保持用量显式查询和设备 ID 脱敏，保留隐私边界。
- 当前 tracked source inventory：Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游/打包代码，不能换算为迁移完成率；本批未删除旧语言源码。
- 定向 Rust 2021 `rustfmt --check`、`git diff --check` 与锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。`cleanup_ui.rs` 整文件检查仍提示未改区域的既有格式差异，本次改动 hunk 已单独复核。构建带有既存 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、Windows/Linux target 或实际运行验收。
- 全工程迁移仍未完成：Windows MRU、macOS quarantine SQLite、pi-rust 其他内建命令/完整帮助、Cleaner Plus 其他旧工作流与 legacy 可达性审计仍开放；旧源码继续保留。

## 2026-11-19 Batch 25 Rust 迁移增量

- Pi Material Agent 新增 `/copy`：将最近一条非空助手回复交给 egui 剪贴板，增加自动补全和“已请求/无回复/剪贴板不可用”三语提示。命令参数按上游忽略；输入草稿附件保留。egui 不提供剪贴板写入回执，因此成功提示只报告已发起复制，未验证真实系统剪贴板。
- Cleaner Plus 对照没有新增代码：大文件页的扫描范围/排序/选择/取消已有 Rust 实现；Rust 保持回收站操作及精确确认的永久删除保护。旧版 `sidebar_style` 会提供横向导航，与统一界面的左侧导航要求冲突，故不迁入。
- Windows registry MRU 与 macOS `LSQuarantineEvent` SQLite 的安全审计未找到可用的 Rust 集成契约：Windows 仍缺非提权 HKCU 可恢复备份、实时组快照校验和整组部分失败语义；macOS 仍缺锚定主库/WAL/SHM 的 SQLite VFS 与 checkpoint 部分结果契约。未更改这两项高风险路径。
- tracked source inventory 仍为 Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；文件数包含上游/发行源码，不表示迁移率。旧源码继续保留。
- 变更 Rust 文件的 Rust 2021 `rustfmt --check`、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既存 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、Windows/Linux target、GUI、剪贴板运行、注册表操作或数据库操作。

## 2026-11-19 Batch 26 Rust 迁移增量

- Pi Material Agent 新增 `/name <display name>`，复用已有会话命名 API、校验和异步保存事件；沿用会话操作限制，临时会话及空参数提供三语提示。命令接受附件但不把命令草稿发送为 prompt，也不丢弃待处理附件。
- Windows Kudu 温度 provider 与上游对齐：拒绝 `0°C` 传感器值，避免把无效零值计入 CPU 温度平均值/最大值。该 provider 目前没有接入 `app-unified` Material 监控页，本改动是底层 Rust provider 对齐，不能算完整 UI 迁移。
- Cleaner Plus 计划页复核确认每天/每周/每小时/分钟/登录触发、卸载预设、创建/转换/刷新/运行/删除和日志查看已有 Rust Material 路由；横向侧栏继续由用户要求的左侧导航取代。Linux Kudu 防火墙状态上报依赖缺失的共享 HealthReport/schema/聚合接口，未新建不可达 provider。
- tracked source inventory 仍为 Rust 726、JS/TS 553、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包含上游/发行代码，不表示迁移率；旧语言源码未删除。
- Rust 2021 `rustfmt --check`、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；Windows target 标准库未安装，因此 Windows provider 改动未做目标编译。未运行测试、Windows/Linux 运行时或 GUI 验收。

## 2026-11-19 Batch 27 Rust 迁移增量

- Windows Kudu 的 CPU/GPU 温度与磁盘健康数据已接入统一 egui + Material 监控页。温度异步采样成功间隔为 5 秒、失败退避 15 秒；磁盘健康在页面首次显示时异步读取，并可手动刷新。首次读取显示 loading，刷新期间显示 spinner，provider 错误详情保持原样。
- 新增固定标题、说明、状态和字段标签的简中/繁中/英语文案。说明温度依赖已安装的 LibreHardwareMonitor/OpenHardwareMonitor WMI provider；应用不会安装或启动驱动。磁盘健康读取只读，不进行磁盘操作。新面板仅编译到 Windows。
- 当前迁移仍未完成：Kudu 性能监控中的完整图表、进程树管理和持续 CPU 告警等功能尚未全部映射；Windows target、WMI 运行与 Material UI 仍待 Windows 环境验证。旧语言源码继续保留。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；新面板、监控 UI 与语言表定向 rustfmt、17 个键三语静态核对、`git diff --check` 和 planning validator 通过。Windows Rust target 标准库未安装且无 `rustup`，因此新 `cfg(windows)` 面板未被目标编译；未运行测试、GUI 或 Windows 实机验证。

## 2026-11-19 Batch 28 Rust 迁移增量

- 统一 Windows Material 监控面板补齐 Kudu 持续高 CPU 提醒：每秒异步采样，最近五个有效样本均严格高于 90% 时显示可关闭提醒；采样错误按两秒退避并显示三语错误。复用共享阈值函数，不重复迁移已有 CPU 历史、系统信息和进程 UI。
- Pi Material Agent 新增 `/export [md|markdown|html|jsonl]`，无参数默认 Markdown，沿用固定 pi-rust 的 export API 和现有保存对话框。格式错误提示使用简中、繁中和英语。pi-rust 版本为 commit `668d7d7b570954715f7781bf22e005ad83d51b2e`，MIT；仍保留显式文件位置选择。
- macOS Machunt 报告新增 Safari、Chrome、Brave 和 Microsoft Edge 扩展清单，只作为报告备注，不影响风险评分或执行处置。目录项、扫描时间、条目数和 manifest 大小均有限额；manifest 使用 no-follow/nonblocking 打开并复核文件身份。参考随工程保留的 Machunt v2.0.0 脚本，MIT；该副本未提供可确认的精确上游 commit。
- Android CLI 的 `android` 空参数及首参数 `-h/--help` 现在先返回既有帮助输出，再设置取消处理器，保持帮助路径不访问 ADB 或设备。该路径的 Windows target 编译仍未验证。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt、25 个本批新增/沿用面板文案的三语和占位符静态核对、`git diff --check` 与 planning validator 通过。`security_ui.rs` 整文件 rustfmt 仍提示未改区域的既有格式差异，变更 hunk 已复核。无测试、Windows target 编译、Windows UI、Android CLI 运行或实际 Machunt 扫描证据；未删除 legacy/upstream 源码。全工程迁移与旧语言清理仍未完成。

## 2026-11-19 Batch 29 Rust 迁移增量

- Android 设备检查摘要现携带屏幕尺寸和输入注入检查状态；Material 检查卡显示分辨率、按长宽比推测的折叠屏展开状态，以及小米系 `KEYCODE_UNKNOWN` 探测结果。文案明确这是几何估算而非铰链传感器；非小米系显示不适用，未知结果保留 `InputBlocked` 未确认字段。`android check` CLI 复用摘要结果，不重复执行权限探测。
- Pi Material Agent 新增可达的 `/tree`、`/fork`、`/clone` 命令与自动补全，复用固定上游 pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` 的既有操作和会话限制；上游许可证为 MIT。没有复制实现或绕过临时会话/空会话保护。
- Windows Kudu registry MRU 与 macOS `LSQuarantineEvent` SQLite 本批仅完成安全接口审计，没有新增代码。Kudu v3.8.0 commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（MIT）：Windows Rust cleaner 缺少 MRU 组快照与变更复核、排序值保留/部分失败语义及非提权可恢复备份；macOS Rust provider 缺少锚定主库及 WAL/SHM 的 SQLite VFS、checkpoint partial-result 契约。补齐前不应暴露对应清理入口。
- 当前 Git tracked 文件清点（固定扩展名组，包含 `.ps1xml`）为 Rust 728、JS/TS 552、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件数量不是迁移率；旧语言与上游源码继续保留，须先完成全量功能和可达性复核。
- 验证：变更 Rust 文件的 Rust 2021 `rustfmt --check`、8 个新增本地化键 × 3 种语言静态检查、`git diff --check` 与锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。复核时给 Windows DPAPI 恢复解码函数补了 `#[cfg(windows)]`，避免非 Windows 构建中的重复定义。`app-ui` macOS host check 仍不能作为有效目标构建：它会编译 Windows-only provider 源并因 `std::os::windows` API 等平台符号失败；未安装 Windows target 标准库，不能验证 Windows 编译。未运行测试、Android 设备、Windows/macOS 目标编译、注册表/SQLite 清理或 GUI 验收。整体迁移和 legacy 清理仍未完成。

## 2026-11-19 Batch 30 Rust 迁移增量

- Android CLI `android check` 现从已有诊断摘要显示屏幕分辨率和折叠屏比例估算；输出说明不是铰链检测。读取失败时明确显示无法确认，不重复发起设备命令；`status-json` schema v6 未改动。
- Pi Material Agent 新增只读 `/version` 与手动别名 `/v`，读取固定 pi-rust host 版本并通过信息提示显示；自动补全仅列出 `/version`，提示提供简中/繁中/英语。没有启动额外进程或更改会话。
- Windows Kudu 进程搜索现在仅在快照同时包含父子进程、两者启动时间可用且父进程启动更早时显示已验证父 PID；缺少父项、时间未知、相同 PID 或 PID 复用风险时不显示关系。仅补充只读信息和三语说明，不改变进程选择/终止行为。参考 Kudu v3.8.0 commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（MIT）。Windows 目标未在本机编译或运行。
- Cleaner Plus 页面对照未发现新的高置信度端到端缺口：旧 Clean、Rule Store、Schedule、Settings、Uninstall、Big File 页面均由 Rust 左侧导航下的 Cleanup/Automation/Settings/Uninstaller 路由覆盖。此前“规则按大小排序尚未迁移”的文档记录已经过时；当前 Rust 规则页使用共享估值支持按大小排序。未为旧横向侧栏添加与统一导航冲突的实现。
- 当前受跟踪源文件数量仍按固定扩展名组清点为 Rust 728、JS/TS 552、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数仅为源码库存，不是迁移率；本批未删除旧语言/上游源码。
- 验证：变更 Rust 文件定向 Rust 2021 `rustfmt --check`、新增本地化键三语/占位符静态检查、`git diff --check` 和锁定离线 macOS `app-unified` host Cargo check 通过。没有运行测试、Android 设备、GUI、Windows target 或真实进程操作；Android CLI 文件在当前环境仅经过格式/源码检查，未做其目标包编译。全工程迁移和 legacy 清理仍未完成。

## 2026-11-19 Batch 31 Rust 迁移增量

- Windows Kudu 性能页新增 1、5、15 分钟时间窗口，最多保留 901 个一秒采样并绘制 CPU、内存、磁盘 I/O 和网络 I/O 趋势；图表最多绘制 120 点。持续高 CPU 告警仍使用原有最近五次采样条件。
- Pi Material Agent 新增 `/changelog` 查看当前发布说明、`/changelog all` 查看完整内置历史，复用 pinned pi-rust 的本地数据和 Markdown renderer，不联网；滚动卡片限制 320 px 高，三语文案和自动补全已接入。
- Windows Defender Rust CLI 对原 PowerShell 入口 19 个模式统一校验五组 `ValidateSet` 参数值，保持大小写不敏感；无效或缺少值返回既有 CLI 错误码 2，不改变 Rust-only 模式。
- macOS quarantine SQLite 本批仍未实现：POSIX provider 仍缺少以保留目录句柄锚定主库及 WAL/SHM 的 VFS/等价操作和部分 checkpoint 结果契约。Windows 注册表 MRU 也仍需分组快照、复核与可恢复备份。
- 当前源码计数仍为 Rust 728、JS/TS 552、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；文件数不是功能迁移率。本批没有删除 legacy 或上游源码。
- 验证：统一 UI 的定向 Rust 2021 格式检查、本批 10 个新增本地化键唯一性/三语检查、`git diff --check` 和锁定离线 macOS `app-unified` host Cargo check 通过。CLI 整文件格式检查仅报告两个未改动旧区域的格式差异；Windows Kudu 面板和 CLI 均没有 Windows target 编译证据。未运行测试、Windows/Linux target、GUI 或运行时验证；整体迁移与 legacy 清理仍未完成。

## 2026-11-19 Batch 32 Rust 迁移增量

- macOS Machunt 的可选 `--deep` 统一日志检查已迁入 Rust 和 Material UI。保持默认关闭，查询最近 12 小时，使用固定 `/usr/bin/log show` 参数；命令最多运行 30 秒，stdout 保留上限 1 MiB 并持续排空，报告最多含 40 行、每行至多 512 字符。超时、查询失败、输出或报告行达到上限均显式标记结果不完整。
- 保留源扫描的候选与排除规则；匹配时创建一个 `info` 发现项并总扣 4 分，与源脚本按扫描统一扣分的语义一致。原 `scan()` 和组合审计继续走浅扫描；只在手动 Machunt 扫描启用会话内开关时查询日志。日志内容只保留在当前报告中，自动化历史仅记录摘要。
- 增加简中、繁中、英语的选项、隐私说明和部分结果提示。保留 Machunt Bash 上游源码作为迁移对照，未删除旧源码。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，带既有 dead-code 与 `block 0.1.6` future-incompatibility 警告；定向 Rust 2021 格式检查、11 个新增本地化键三语/占位符检查、`git diff --check` 与 planning plan-format validation 通过。`security_ui.rs` 和 `main.rs` 整文件格式检查发现既有未改区域差异，逐行比对确认与本批修改范围无重叠。未运行测试、真实统一日志查询或 GUI 验收；host 编译不证明这些运行时行为。
- 提交后 tracked 源库存为 Rust 729、JS/TS 552、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件数量不代表迁移完成率，整体功能迁移和旧语言清理仍未完成。

## 2026-11-19 Batch 33 Rust 迁移增量

- Pi Material `/help` 和 `/?` 现列出统一界面已接入的斜杠命令及活动会话扩展、提示模板、技能命令；动态项经过字符白名单和长度/数量限制。帮助明确排除尚未接入 Material 的 pi-rust CLI 命令。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt、8 个新增三语键静态检查、`git diff --check` 与 planning validator 通过。未运行测试或 GUI。
- 提交后 tracked 源库存为 Rust 730、JS/TS 552、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；文件数量不是迁移率，pi-rust 其他 CLI 功能和全工程 Rust 迁移仍未完成。

## 2026-11-19 Batch 34 Rust 迁移增量

- Pi Material `/reload` 现复用既有资源重载 API 和状态面板；忙碌时保持 idle-only 拒绝，重载期间不会重复入队。slash 命令、autocomplete 和 `/help` 支持三语；重载仍由 pi-rust 后端验证已批准扩展并刷新资源。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt、本地化/引用静态检查、`git diff --check` 与 planning validator 通过。没有运行测试或 GUI/实际扩展操作。
- tracked 源文件计数维持 Rust 730、JS/TS 552、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；此计数不代表迁移率，整体迁移和旧语言清理未完成。

## 2026-11-19 Batch 35 Rust 迁移增量

- Windows Kudu Privacy Traces 的 8 组注册表 MRU 已接入 Rust Material 页：RecentDocs、RunMRU、TypedPaths、WordWheelQuery、OpenSavePidlMRU、LastVisitedPidlMRU、Map Network Drive MRU、Remote Desktop Default（MRU0–MRU9）。扫描只处理当前用户 HKCU；候选不显示注册表路径或数据，只展示三语类别与条目数。
- app-core 增加跨平台 Privacy Traces provider/candidate contract，POSIX provider 继续使用原文件描述符身份校验。Windows provider 对值名称、注册表类型和原始字节建立限额快照；每组先导出并验证现有 Kudu `.reg` 备份，写入当前用户 HKCU SHA-256 密封，再复核快照。只删除名称和类型均符合规则的值，以及无子项、无额外值的 MRU 子键；MRU 顺序值仅在前序删除完整成功后最后处理。
- 非管理员用户可生成当前用户注册表备份并执行 HKCU 清理；Recovery Centre 的注册表导入仍沿用现有管理员权限要求。该密封不防御同一用户账户被攻陷。Jump Lists、ShellBags、UserAssist、Timeline、Recall 与剪贴板历史未加入。
- 上游对照：Kudu v3.8.0，commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`，MIT；没有复制或修改上游 TypeScript，也没有删除旧语言源码。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、变更叶文件格式检查与 `git diff --check` 通过。Windows GNU target 标准库缺失；直接在 macOS host 检查 Windows adapter 会因其 Windows 专属标准库/API 失败，不能作为 Windows 编译证据。未运行测试、GUI、Windows target、注册表扫描或实际清理；全工程 Rust 迁移和 legacy reachability 审计仍未完成。

## 2026-11-19 Batch 36-37 Rust 迁移进度

- Batch 36 完成 macOS `LSQuarantineEvent` SQLite 清理的安全可行性审计，没有修改代码或打开系统数据库。当前 provider 不能证明主库替换保护、rollback journal/WAL/SHM 同目录锁语义及崩溃恢复；通过路径子进程或同目录临时硬链接无法保持这些保证，因此暂缓实现并记录缺失的身份锚定 VFS/sidecar、取消和 checkpoint 部分结果契约。审计提交 `ee8f1ab0` 已推送。
- Batch 37 将 Pi Material Markdown 链接接入显式可点击项，保留 pinned `rpi-tui::Markdown` 原始渲染；从固定 `pulldown-cmark` 0.12.2 解析 CommonMark Link 事件，只允许无凭据且有主机的 HTTP(S) 地址。每条消息最多 32 个去重链接，Markdown 源最多 2 MiB，URL 最多 2,048 字符，链接标签最多 120 字符；流式消息完成后才解析。简中、繁中、英语本地化已加入。提交 `5dea4836` 已推送。
- Batch 37 验证：四个 Rust 文件的定向 rustfmt、三语本地化静态检查、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。编译有既存 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告；未运行测试、GUI、模型请求或 Windows/Linux target 构建与运行。
- 当前 tracked 源码家族计数：Rust 736、JS/TS 553、PowerShell（`.ps1`/`.psm1`/`.psd1`）220、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。文件数不是功能迁移百分比；Pi TUI 其他组件、Kudu Windows Jump Lists 等范围、全工程非 Rust 可达性审计和旧语言清理仍未完成。整体 Rust 迁移继续进行。

## 2026-11-19 Batch 41 Pi Material 工具选择

- `/tools` 映射至 pinned pi-rust 当前会话的工具启用集合，只展示 `read`、`bash`、`edit`、`write`、`docs` 五个上游选择项。Material 提供多项勾选、应用和取消；三语帮助、补全与状态文案已经接入。
- Rust worker 读取完整注册表和 active 集合，沿 `AgentLane` 接口修改会话状态。后端验证名称属于当前 registry 且未更改选择器之外的工具，保留本机工具、扩展项和既有逐项审批包装。
- 全工程 Rust 迁移及 legacy 清理继续未完成。构建、静态检查和平台验证范围记录在 Batch 41 planning 与本日日志。

## 2026-11-19 Batch 42-43 Pi Material 进度

- Batch 42 `/hotkeys` 已映射当前 Material 实际支持的快捷键说明；运行中纯 `/tools`、`/images`、`/help`、`/hotkeys` 可直接打开本地 UI，附件仍保留既有队列路径。提交 `f121626e` 已推送。
- Batch 43 接入 `/scoped-models` 与 Ctrl+P：复用 pinned pi-rust `settings.scoped_models`，Material 用 provider-qualified id 保存选择；运行中纯命令可打开范围选择器。Ctrl+P 仅在 composer 聚焦且可切换模型时处理；当前模型在范围外仍可循环回范围列表，不改全局默认模型。
- 当前 tracked 源码家族约为 Rust 739、JS/TS 552、PowerShell-family 229、Python 3、shell 4、cmd/batch 1、Swift/C# 0。文件数包括发行、上游和兼容代码，不代表功能完成率。Kudu 全量扫描覆盖、macOS quarantine database 安全迁移、pi-rust 其余命令/TUI 组件和全工程 legacy 可达性审计仍开放；旧语言源码未清理。
- Batch 43 验证：锁定离线 macOS host Cargo check、变更文件 rustfmt、13 个键三语静态审计、`git diff --check` 和 planning 格式检查通过；未运行测试、GUI、Windows/Linux target 或跨平台运行验收。

## 2026-11-19 Rust 迁移总体快照（Batch 44）

- 当前已完成 Batch 44 Pi Material `/history` 视口导航：命令只移动已加载当前分支的对话视口。详情、边界和验证范围见 Pi-rust 集成需求及 Batch 44 planning。
- 重新清点 Git 跟踪文件：Rust 739、JS/TS 553、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。计数包括上游保留源码、构建/发行脚本和兼容入口；不是功能迁移百分比，也不代表运行时代码量。JS/TS 主要是 Kudu 上游，Python 主要是 Cleaner Plus 上游及其回归测试，PowerShell 包含 Win11Debloat 上游和仍被调用的兼容/引导脚本。
- 尚未完成全功能 parity、旧语言引用/可达性门和跨平台运行验证；Kudu 全量扫描覆盖仍未达成，macOS quarantine SQLite 等安全数据操作须满足既有身份锚定与恢复契约。Windows 隐私痕迹的 8 组注册表 MRU 与 Recent/Office `.lnk` 行为已在 Rust 接入；Jump Lists 由 Kudu 上游明确排除，因为文件含用户固定项，不属于待补迁移项。旧源码按功能逐项审计，当前没有依据一次性清理全部语言目录。
- 本快照对应的 macOS host Cargo check 和静态检查通过；没有运行测试、GUI、Windows/Linux target 构建或设备运行。全工程 Rust 迁移仍在进行。

## 2026-11-19 Batch 45 macOS quarantine-history preview

- Kudu Privacy Traces now shows a macOS-only read-only count from the pinned upstream `LSQuarantineEvent` table at `~/Library/Preferences/com.apple.LaunchServices.QuarantineEventsV2`. It returns only a positive aggregate count; event contents and database path remain private. The localized Material summary is separate from the selectable file candidates and cannot enter `clean_selected`.
- The scan resolves `Library/Preferences` beneath retained no-follow directory handles, opens SQLite with read-only/no-follow/immutable flags, caps the main DB at 128 MiB, and limits the count query to two seconds with cancellation. It skips the summary if SQLite sidecars exist, the schema is unavailable, the DB is unreadable/locked, the row count is empty, cancellation/timeout occurs, or database/directory identity changes. Other privacy trace candidates remain available when the summary is skipped.
- Upstream reference: Kudu v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT. This batch maps only the aggregate preview. It does not delete `LSQuarantineEvent` rows, enable `secure_delete`, or run a WAL checkpoint; those actions still require a descriptor-anchored SQLite/VFS and recovery design.
- Verification: focused Rustfmt, two new three-language localization keys, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, real database query, Windows/Linux target builds, or runtime validation were run.
- Tracked source-family snapshot after this Rust addition: Rust 740, JS/TS 553, PowerShell-family 229 (including `.ps1xml`), Python 3, shell 4, cmd/batch 1, Swift/C# 0. These counts include upstream, tests, build/release and compatibility sources; they are not a migration percentage. Full feature parity, legacy reachability review and cleanup remain open.

## 2026-11-19 Batch 48 POSIX Kudu system cleanup

- POSIX `KuduSystemCleanerProvider::recycle_selected` now accepts only candidates from its active scan and requires the shared exact confirmation phrase. The scan privately retains each regular file's device/inode, size, modification/change time, and link count; execution rejects stale or duplicate IDs and rechecks file identity, current exclusions, and recent-file protection.
- Before calling the macOS/Linux Trash API on the original path, the provider keeps a private same-parent hard-link recovery copy so the OS records the correct restore location. There is no permanent-delete fallback. On Trash failure it restores without overwriting a new path; if the outcome is uncertain, it retains the recovery copy and returns its location. Failed cleanup receipts can retry within the active scan for up to 30 minutes, capped at 100 cached receipts. POSIX browser-termination requests are rejected explicitly because that platform behavior is not implemented yet.
- Verification: focused Rust 2021 `rustfmt --check`, `git diff --check`, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, live Trash operation, Linux target build, or cross-platform runtime validation were run; scheduled POSIX system scans remain scan-only.
- Tracked source-family counts remain Rust 740, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift/C# 0. They include upstream and support code and are not a completion percentage. Full feature parity, macOS quarantine database cleanup, remaining pi-rust CLI/TUI mapping, legacy reachability review, and non-Rust source cleanup remain open.

## 2026-11-19 Batch 49 POSIX Kudu browser close

- POSIX App Space now honors the explicit close-browser option before selected Kudu system cleanup and when retrying a cleanup receipt. It matches the pinned Kudu v3.8.0 allowlists exactly: Darwin Safari/Chrome/Edge/Firefox/Arc and related browsers; Linux Chrome/Chromium/Edge/Brave/Firefox and related browsers. Upstream reference commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT.
- The Rust provider targets only processes owned by the launching user, rechecks exact process name, PID and start time immediately before signaling, sends SIGTERM, and waits up to five seconds. It does not force-kill. Closed process names and per-process failures populate the existing Kudu execution result and receipt.
- Verification: focused Rust 2021 `rustfmt --check`, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, live browser termination, Linux target build, or cross-platform runtime validation were run.
- Tracked source counts remain Rust 740, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift/C# 0. These include upstream and support files and are not a migration percentage. Full project migration and legacy cleanup remain incomplete.

## 2026-11-19 Batch 50 Pi Material skills command

- Pi Material maps pinned pi-rust `/skills` to the current session's existing resource UI when no skill name is supplied. `/skills <name> [instructions]` matches an exact loaded skill name and reuses the native `invoke_skill` channel; unknown names produce localized guidance, and a busy session reports the existing idle-only constraint instead of queueing the slash command as a prompt.
- The command is listed in Material help and slash autocomplete. User-facing descriptions and unavailable/busy outcomes support Simplified Chinese, Traditional Chinese, and English. Skill discovery/trust/reload policy is unchanged.
- Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`, MIT.
- Full project migration and legacy-source reachability/cleanup remain incomplete; see this batch's planning and logger record for validation limits.

## 2026-11-19 Batch 51 Pi Material theme command

- Pi Material maps `/theme` to the application's persisted Material appearance preference. Bare `/theme` opens a selector; `/theme system`, `/theme light`, and `/theme dark` set the same preferences that the global settings panel uses. Unknown values are reported in Simplified Chinese, Traditional Chinese, and English.
- The command stays within the unified Material theme contract of System/Light/Dark; terminal-only monochrome or custom TUI palettes are not introduced as a second app theme system. Upstream reference is pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT).
- Full project migration and legacy-source reachability/cleanup remain incomplete; build and static verification details are in this batch's planning/logger record.

## 2026-11-19 Batch 52 Pi Material trust command

- Pi Material maps `/trust [yes|no|clear]` to the current workspace's pinned pi-rust trust store. It accepts upstream aliases `y/true`, `n/false`, and `reset/none`; no argument defaults to yes. Clearing removes the explicit decision while the app continues to treat the workspace as untrusted.
- Effective trust changes reconnect the Agent session so trusted project settings/resources are loaded under the updated decision. Workspace trust does not grant native-extension approval or bypass file/command tool confirmations. Busy sessions reject the command instead of queuing it as a prompt. Results, usage, and busy messages support Simplified Chinese, Traditional Chinese, and English.
- Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Full project Rust migration and legacy reachability/cleanup remain incomplete.

## 2026-11-20 Batch 55 Pi Material session import

- Material chat maps pinned pi-rust `/import [session.jsonl]` to a native JSONL file picker or a typed path. The worker validates the JSONL history and optional recovery companion, preserves session ID/parent/metadata, rejects duplicate identities, publishes into the canonical session repository, and then asks the UI to reopen the imported session through its normal runtime startup path.
- Import is idle-only and cannot replace a session while a turn, tool approval, OAuth flow, extension dialog, or attachment is active. User-facing errors are localized and do not echo local paths. Help and slash autocomplete list the command.
- Upstream reference: pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` (0.24.0, MIT); license and notice are retained in `LICENSES/third-party/`. Overall feature parity and legacy cleanup remain incomplete.
- Tracked source-family inventory after this batch: Rust 741, JavaScript/TypeScript 553, PowerShell 229, Python 3, shell 4, CMD/BAT 1, Swift 0, C# 0. Counts include upstream, tests, packaging, and support files; they are not a migration percentage. Full feature parity and legacy-source cleanup remain incomplete.

## 2026-11-20 Machunt DNS 与网络代理检查迁入 Rust

- Machunt section 9 的 DNS nameserver 与 network proxy 只读盘点已迁入 macOS Rust 审计；Hosts 文件逻辑继续使用现有 Rust 模块。
- Rust 直接以固定参数运行 `/usr/sbin/scutil --dns` 和 `--proxy`，每次最多 5 秒、每流 1 MiB；DNS 行按上游 selector 提取后去重排序，代理行按上游 `Enable|Proxy|HTTPS|HTTP ` 规则筛选。每类最多显示 24 行、每行最多 256 字符，并过滤控制字符。查询失败和达到显示限制有三语备注；这些信息不新增风险发现或扣分。
- Machunt Bash 副本和 MIT 声明继续保留，尚有独立扫描模式和其他未迁移区段；本批没有达到删除源文件的 parity/可达性条件。
- 验证结果、构建边界及未运行的测试/真实系统扫描见 Batch 60 planning 与 logger 记录。

## 2026-11-20 Machunt TCP 套接字清单迁入 Rust

- Machunt section 8 的 TCP LISTEN 与 ESTABLISHED 清单已接入原生 macOS Rust 审计和 Material 报告；不生成风险发现或改变评分。
- Rust 直接调用 `/usr/sbin/lsof -nP -iTCP -sTCP:LISTEN` 与 `-sTCP:ESTABLISHED`。每条命令最多 5 秒、每流 1 MiB；每类报告最多 40 行、每行 384 字符并过滤控制字符。非零状态可显示已捕获部分结果，但附带“不完整”提示；启动、超时或输出错误也明确提示。
- 普通用户运行不会请求提权，并说明其他用户套接字可能不可见；仅当进程本已 root 时，监听清单沿用源脚本排除 `rapportd`、`sharingd`、`ControlCe`、`launchd` 的规则。
- 报告隐私说明新增进程与网络端点数据提醒；套接字行仅留在当前 Material 报告中，不进入自动化历史摘要。Machunt Bash 和许可证仍保留，直到其余独立行为完成迁移和可达性审查。
- 验证结果和平台限制见 Batch 61 planning 与 logger 记录。

## 2026-11-20 Batch 62 Machunt 最近修改文件清单

- Machunt section 12 的敏感持久化/配置目录最近修改文件清单已迁入 macOS Rust 审计：保留六个来源目录、七天时间窗、两层深度和 `.plist.lockfile`、`/com.apple.` 过滤规则。
- 扫描只读取目录项与文件元数据，不读取文件内容，不跟随子项符号链接。扫描限制为 5 秒、5,000 个目录项、最多 100 条路径、每条最多 512 字符；受限或不完整扫描会显示三语状态。路径只留在当前报告，不新增发现项或扣分。
- Machunt Bash 来源和许可证继续保留，其他独立区段尚未全部迁移，旧源可达性审查仍未完成。
- 当前非忽略源码族清单：Rust 745、JS/TS 553、PowerShell-family 228、Python 3、shell 4、CMD/BAT 1、Swift/C# 0。数量包含上游与支持代码，不等于迁移百分比；全工程功能对等及旧语言清理尚未完成。
- 验证层级和限制见 Batch 62 planning 与 logger 记录。

## 2026-11-20 Batch 63 Machunt IOC 报告详情

- Machunt section 14 的固定已知 IOC 路径命中现在显示为 critical 发现，并在报告中给出命中路径；Apple 命名但目标未由 Apple 签名的启动项显示为 warning 发现，并列出 plist 路径与目标程序。
- 延续原检测项、签名判定和评分惩罚（固定 IOC 每项 30、Apple 命名目标每项 12）；新增发现遵守 300 项上限，超出项计入其他发现并标记截断。
- 分类、标题和说明支持简中、繁中与英语。路径/目标仍只在当前审计报告中展示，不新增持久化历史。
- 当前非忽略源码族清单仍为 Rust 745、JS/TS 553、PowerShell-family 228、Python 3、shell 4、CMD/BAT 1、Swift/C# 0。数量包含上游与支持代码，不是迁移百分比；整体迁移与旧语言清理仍未完成。
- 验证与平台限制见 Batch 63 planning 与 logger 记录。

## 2026-11-20 Batch 64 Machunt 持久化基线

- Machunt section 17 已接入 Rust：递归收集三个 LaunchAgents/LaunchDaemons 目录中的 `.plist` 路径，并通过有界 `osascript` 获取当前登录项名称；使用兼容的 `~/.machunt_baseline.txt` 逐行基线。
- 首次完整审计创建基线；后续新增项目以 warning 发现显示、每项沿用 12 分扣分，移除项目仅提示。扫描或登录项查询不完整时不比较、不写入基线；新增和移除报告均有数量上限。
- 报告提供“将当前状态设为新基线”操作；更新使用同目录原子替换和仅用户可读写的权限。扫描前已说明路径和登录项名称会持久保存在该文件；当前快照及差异明细不写入自动化历史。
- 当前非忽略源码族清单仍为 Rust 746、JS/TS 553、PowerShell-family 228（含 `.ps1xml`）、Python 3、shell 4、CMD/BAT 1、Swift/C# 0。数量包含上游与支持代码，不是迁移百分比；整体迁移和旧语言清理仍未完成。
- 验证结果和平台限制见 Batch 64 planning 与 logger 记录。

## 2026-11-20 Batch 65 pi-rust 对话历史分页

- `/history older|newer|latest` 现在切换当前对话的历史页，而不是只滚动一个视口；Material 对话区新增对应三语按钮及页码范围/消息总数状态。每页显示最多 50 条可见聊天消息。
- 会话或分支切换、历史替换和提交新消息后返回最新页；生成、会话变更、待发送消息或其他不安全状态期间禁用分页，斜杠命令给出说明。
- 当前 app 已将完整分支映射到 `ChatMessage`，因此本批按内存中的可见消息切页，未改底层读取和持久化，也不降低长会话的现有内存占用。上游以最多 50 条原始 session entries 和 4 MiB 读取预算分页，隐藏元数据不会计入 Material 的可见消息计数。
- 当前非忽略源码族清单：Rust 746、JS/TS 553、PowerShell-family 228（含 `.ps1xml`）、Python 3、shell 4、CMD/BAT 1、Swift/C# 0。数量包含上游与支持代码，不是迁移百分比；整体功能迁移和旧语言清理仍未完成。
- 验证结果和限制见 Batch 65 planning 与 logger 记录；本批未运行测试或 UI 实机验证。

## 2026-11-20 Batch 66 Machunt 网络邻域详情

- Machunt section 20 的默认网关、en0 Wi-Fi 网络名称、ARP 邻居行和重复 MAC 地址详情已接入原生 Rust Material 报告。重复 MAC 仍沿用既有 4 分扣分和一个 other finding；其余网络状态为信息项，不新增分数。
- 使用固定参数调用 `route -n get default`、`ipconfig getsummary en0` 和一次 `arp -an`；网关/Wi-Fi 查询各限时 5 秒和 256 KiB，ARP 限时 8 秒和 1 MiB。报告最多显示 40 条 ARP 行、每行 384 字符；网关和 Wi-Fi 名称最多 128 字符，控制字符会过滤。信息只显示在当前报告，不进入自动化历史。
- 三语隐私说明已补充网关、Wi-Fi 名称和 ARP 数据范围。验证和平台限制见 `documents/planning/2026-11-20-rust-migration-batch-66-machunt-network-details/`。

## 2026-11-20 Batch 69 Machunt 报告导出迁入 Rust

- Machunt 原 Bash 工具默认生成文本报告，并支持额外生成 JSON 摘要和独立 HTML 报告；原生 Rust Material 面板此前只显示当前报告，没有保存入口。
- Rust 报告卡现可由用户选择位置，导出文本、JSON 或自包含 HTML；不自动复制到桌面，也不将报告正文写入自动化历史。格式化和写出限制为 2 MiB。
- 导出内容来自当前已完成的只读 Rust 扫描结果，包含发现详情、网络备注、路径及可选深度统一日志检查的完成状态。面板以简中、繁中、英语说明保存范围，并显示通用成功/失败状态；HTML 中的动态报告内容经过转义。
- Machunt Bash 上游副本和 MIT 声明继续保留；独立脚本的完整运行行为与可达性审查尚未完成，不能据本批删除旧来源。
- 验证级别、当前构建结果和未覆盖平台见 `documents/planning/2026-11-20-rust-migration-batch-69-machunt-report-export/`。

## 2026-11-20 Batch 71 POSIX Kudu 仪表盘扫描历史

- 统一仪表盘现在通过窄接口 `KuduScanHistoryStore` 读取扫描汇总。Windows 保留原提供器；macOS/Linux 使用已有的 `PosixKuduScanHistory`，其中已有 POSIX 定时扫描写入的有界、校验后记录。
- 缺少提供器或历史读取失败时仍显示不可用；成功读取空历史时显示 0。读取继续通过后台刷新执行。
- 本批只展示 POSIX `history.json` 中已有的扫描记录；未新增 POSIX 手动扫描历史，也未迁移清理回执、删除记录或 Windows 专属 App Space 清理提供器。
- collector 定向 Rustfmt、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。`main.rs` 全文件 rustfmt 检查报告大量无关的既有格式差异，本批未扩大格式化范围。编译仍有既有 dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、UI/运行验证或 Windows/Linux 目标构建。详细复核和边界见 `documents/planning/2026-11-20-rust-migration-batch-71-kudu-posix-dashboard-history/`；整体 Rust 迁移与旧语言清理仍在进行。

## 2026-11-20 Batch 74 Defender CLI 入口与转发器清理

- 删除只负责参数转换并调用 `antidefender-cli.exe` 的 `scripts/InvokeDefenderMaintenance.ps1`。现行 Windows 维护示例改为直接运行 Rust CLI；SHA-256 清单及静态卫生脚本不再引用已删除的转发器。历史迁移文档和归档脚本保留其当时的准确记录。
- 源码对照确认原入口公开的 19 个模式都存在 Rust 大小写不敏感解析与 `run()` 分派分支；活动 Release 部署 Rust GUI/CLI，不调用该脚本。此项只移除冗余转发层，不代表 PowerShell 构建脚本、其他兼容入口、归档实现或上游非 Rust 代码已迁完。
- 当前跟踪源码族计数：Rust 758、JS/TS 553、PowerShell-family 227、Python 3、shell 4、CMD/BAT 1、Swift 0、C# 0。计数包含上游和支持代码，不是功能迁移率。
- `git diff --check`、模式解析/分派静态对照、SHA-256 清单顺序和失效路径检查通过。未运行测试、构建、Windows PowerShell 或 Windows 目标；Windows 运行和外部脚本调用者影响未实机验证。详细记录见 `documents/planning/2026-11-20-rust-migration-batch-74-defender-cli-entry/`。

## 2026-11-20 Batch 82 Kudu 手动计划运行历史分类

- POSIX 与 Windows 的计划提供器此前已将“立即运行”识别为手动触发，但共享触发对象没有保留来源，两个扫描历史写入器因此一律记录 `scheduled=true`。
- 共享 `KuduScheduleRunTrigger` 现在携带 `scheduled`；定时到期分派为 `true`，“立即运行”分派为 `false`。POSIX 和 Windows 历史记录均沿用该值。旧序列化触发对象缺少此字段时默认为 `true`，维持此前兼容行为。
- 当前历史 schema 与文件存储未变化。本批不迁移 Windows 专属 App Space 手动扫描、清理回执或删除日志，也未删除任何 legacy/upstream 源码。
- 定向 Rustfmt、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；编译保留已有 Android/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI/运行时或设备验证；Windows/Linux target 及运行验证仍未覆盖。详见 `documents/planning/2026-11-20-rust-migration-batch-82-posix-manual-kud/`。
- 整体 Rust 迁移、pi-rust/Cleaner Plus/Android 功能对等、跨平台 target 验收与旧语言可达性审查仍未完成。

## 2026-11-20 Batch 83 pi-rust 后续消息快捷键

- egui Material 聊天区接入 `app.message.followUp`：默认 Alt+Enter，Windows 另有 Ctrl+Q；空闲时发送，生成中时排入后续消息队列。用户配置覆盖和 `/hotkeys` 简中、繁中、英语提示均已支持。
- macOS host 锁定离线 Cargo check、定向 Rustfmt、`git diff --check` 与独立复核通过；未运行测试、GUI/键盘运行验证或 Windows/Linux target/运行验证。详见 `documents/planning/2026-11-20-rust-migration-batch-83-pi-followup-keybinding/`。
- 本批不删除旧语言组件；整体迁移与跨平台验收仍未完成。

## 2026-11-20 Batch 84 pi-rust 队列恢复

- Material 聊天区接入 pinned pi-rust app.message.dequeue：macOS/Linux 默认 Alt+Up，Windows 默认 Alt+Q；支持 settings.keybindings 覆盖、队列卡片恢复按钮和三语 /hotkeys 提示。
- 按上游 steering 后 follow-up 的顺序恢复消息，将队列文本置于当前草稿前并把队列图片完整恢复为附件。若附件超出 Material 的 4 张、单张 5 MiB、合计 16 MiB 限制，仍保留所有恢复的图片并禁用发送/排队，直到用户移除附件至限制内。
- 定向 Rustfmt、git diff --check 和锁定离线 macOS host cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified 通过；保留已有 Android/Homebrew dead-code 警告和 block 0.1.6 future-incompatibility 提示。未运行测试、GUI/键盘交互或 Windows/Linux target/运行验证。
- 本批不删除旧语言组件；整体 Rust 迁移、其余 pi-rust/Kudu/Android/旧语言可达性审查仍未完成。实现与边界记录：documents/planning/2026-11-20-rust-migration-batch-84-pi-dequeue/。

## 2026-11-20 Batch 90–93 迁移续进

- Batch 90 为 pi-rust Material 工具卡片增加折叠态参数摘要，覆盖 read/write/edit/ls/find/grep/bash；展开后仍可查看完整参数。Batch 91 将 `SKILL.md` 调用显示为本地化技能卡片，折叠态隐藏原始路径并有界显示摘要。Batch 92 为 edit 工具卡接入有界 diff 预览，并使用随主题切换的增删颜色。三批都通过定向 Rust 格式、差异检查和锁定离线 macOS app-agent/app-unified Cargo 检查；未运行测试、GUI 或键盘实机验证。提交分别为 `ea383709`、`626424f1`、`5137a496`。
- Kudu POSIX 清理回执重试现会同步刷新候选与选择状态：成功回收项从当前视图移除，失败项保留供复核；此前已成功处理但重试后仍显示过期候选。定向格式、差异检查及锁定离线 macOS unified-app Cargo 检查通过；未运行测试、GUI 或 Linux 目标验证。提交 `13c527fc`。
- Batch 93 为 Android 页面扫描增加 Rust 错误分类和简中/繁中/英语恢复说明，并提供用户主动触发的只读无障碍状态检查。检查固定使用当前选中设备，设备锁等待与两条 `settings get secure` 命令共用 3 秒上限；只在结果中显示总开关状态及服务数量，不保留或显示服务名称，也不写设备设置。定向格式、差异检查和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试、Android 设备、APK、GUI 或 Windows/Linux 目标验证。提交 `e5f8c885`。
- 本次跟踪源码族计数为 Rust 772、JS/TS 553、PowerShell 218 加 9 个 `.ps1xml`、Python 3、shell 4、CMD/BAT 1、Swift/C# 0。数量含上游、依赖和支持源码，不能当作迁移完成率。剩余源码可达性审计确认 Kudu 全扫描覆盖仍为 `false`；Android CleanAD 有 38 条配方、301 个未支持步骤、0 个可执行 Rust action；Cleaner Plus 的 Python 主程序/测试不在 Rust release 可执行负载中，但部分规则数据仍从上游目录打包；Machunt app 扫描和导出已迁 Rust，独立 Bash `--deep`/报告流程仍保留；Windows 构建入口仍通过 PowerShell wrapper 启动 Rust build orchestrator。
- macOS Kudu quarantine SQLite 删除候选经安全审查后停止在设计门：当前 path-based SQLite API 无法排除数据库在 open 前被替换，也不能仅靠主库 FD 安全锚定 WAL/SHM/journal 锁与恢复语义。本轮未增加 destructive SQL 代码；需要先完成并审查身份锚定 VFS 设计。源码可达性及该安全边界记录见 Batch 95/96 planning 目录。
- 本轮新增 Rust 实现仅 Batch 93 已编译验证；不代表 Android 真机界面、Windows/Linux 目标或完整功能已验收。pi-rust 计划/Todo 汇总面板仍在迁移中；全工程功能对等和非 Rust 源码清理均未完成。

## 2026-11-20 Batch 94、98、101、102 迁移续进

- Batch 94 将 pi-rust 计划/Todo 当前状态迁入统一 Material 面板：成功的 `plan_mode_start`、`plan_mode_complete`、`todo`、`/plan` 结果会更新单一面板；会话打开、压缩、历史导航与 fork 按当前分支恢复状态。计划/任务文本有界，失败或畸形工具结果继续显示普通工具卡片。简中、繁中、英语文案已加入。
- Batch 98 在统一 Rust 可执行文件增加显式 `--machunt-report` 独立 CLI，覆盖 v2.0.0 标识、18 个 `--native-*` 参数、`--app-integration`、脱敏、文本/HTML/JSON 与桌面副本；Bash v2 JSON 字段由 CLI 专用适配器输出，未改变 Material 导出 schema。Batch 102 在 CLI 文本和 HTML 报告补充映射严重性计数、完整性提示和后续建议；计数只针对映射发现，隐藏/截断项仍明确说明。
- Machunt Bash 报告还包含每个检查节的正向状态和叙述性内容，目前不全部存在于 Rust `Report`。因此独立 CLI 的扫描/文件输出入口已迁移，完整报告内容 parity 仍未达到；`OSXUtility/Resources/machunt.sh` 与 MIT 声明继续保留，不据此删除。
- Batch 101 将已有更新卡接入 About 页面，macOS 的签名 Sparkle 检查与安装流程保持现状。Windows/Linux 自更新仍等待 OSXUtility 自身受支持的 HTTPS 发布源、channel 与制品契约；CleanerPlus Python 项目的 Gitee 更新地址不属于 OSXUtility，未被复用。
- 当前父仓库 tracked 文件盘点：Rust 778、JS/TS 552、PowerShell `.ps1/.psm1/.psd1` 218 加 `.ps1xml` 9、Python 3、shell 4、CMD 1、Swift/C# 0。数量包括上游、测试、构建和支持文件，不是迁移百分比；Android CleanAD gitlink 的源码不计入父仓库文件数。
- 三个已完成批次提交已推至 `origin/main`：`e097bfb2`、`69b9a846`、`63f38fb2`。当前新增实现经定向 Rustfmt、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 检查通过；存在既有 dead-code 与 `block 0.1.6` future-compatibility 警告。未运行测试、GUI/真实扫描、Windows/Linux 目标编译或跨平台运行验证；全工程 Rust parity 与 legacy 清理仍未完成。

## 2026-11-20 Batch 103 Machunt 系统防护正向状态

- Rust `Report` 增加 macOS 专属的结构化检查结果，并为 SIP、FileVault、防火墙、Gatekeeper、Remote Login 和 Remote Management 记录 `CLEAR`、`REVIEW` 或 `INCOMPLETE`。只有命令输出被识别为明确状态时才输出正向结果；失败或未知状态保留为不完整并关联扫描注记。
- 修正发现的 Remote Login 方向反转：开启 SSH 远程登录现在产生复核发现，关闭时才标为通过，与 Machunt Bash 行为一致。
- 独立 CLI 文本与 HTML 显示这些检查项；HTML 对状态文本转义并继续遵守 2 MiB 报告上限。共享 Material 导出与 Bash 兼容 JSON 适配器未改变。本批仅覆盖系统防护部分，其他章节的正向状态/叙述尚未迁完，`OSXUtility/Resources/machunt.sh` 和 MIT 声明继续保留。
- 定向 Rustfmt、`git diff --check` 与锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；编译仍有既有 Android/Homebrew dead-code 与 `block v0.1.6` future-compatibility 警告。未运行测试、Machunt 实际扫描、GUI、Windows/Linux 目标编译或运行验证。实现提交 `b7c70e60` 已推送至 `origin/main`。
- 父仓库跟踪源码族文件数仍为 Rust 778、JavaScript/TypeScript 552、PowerShell `.ps1/.psm1/.psd1` 218 加 `.ps1xml` 9、Python 3、shell 4、CMD 1、Swift/C# 0。计数不是功能迁移率；整体 Rust parity、其他 Machunt 报告章节和旧语言可达性清理仍未完成。记录见 `documents/planning/2026-11-20-rust-migration-batch-103-machunt-positive-checks/`。

## 2026-11-20 Batch 104 Kudu YARA 部分规则回退

- Kudu v3.8.0 的更新路径会在合并编译失败后逐文件验证，排除无法编译的规则，再编译剩余集合。Rust POSIX 与 Windows 现已采用共享回退选择器；下载 bundle 的完整 SHA-256 始终先校验，平台过滤后仍保留原始全量规则源及原摘要。
- POSIX 在当前进程内调用 YARA-X，显式禁用 cloud source include；只将最终成功的编译产物和全量源文件写入暂存缓存。Windows 将平台适用的原始规则文件分别写入私有 worker workspace，由现有签名 worker 内部执行合并/逐文件/最终合并流程，不为每个文件启动新进程。stdout 的计数协议保持不变，stderr 增加 32 条、每条诊断文本最多 512 字节的版本化摘要。
- POSIX manifest 与 Windows metadata 记录可选编译摘要，并兼容旧缓存。若没有有效源或最终合并失败，不激活新缓存；Windows/YARA 和 POSIX 活动扫描均将排除规则的结果标为部分覆盖。Material 更新摘要以简中、繁中和英语显示通过/排除数量及可展开的文件诊断。
- 定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、真实 YARA 下载/扫描或设备操作；本机未安装 Windows GNU 标准库目标，Windows 专属 worker 分支未目标编译，Windows/Linux 运行验证仍待完成。既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告保留。
- 本批只完成 Kudu 部分规则回退，不代表全工程 Rust parity 或旧语言清理完成。实现提交 `ddc1584b` 已推送到 `origin/main`。详细记录见 `documents/planning/2026-11-20-rust-migration-batch-104-kudu-yara-partial-fallback/`。

## 2026-11-20 Batch 105 Windows Kudu 条件更新

- Windows Kudu 规则更新现从已验证的活动缓存读取版本并发送 `X-Kudu-Rules-Version`；HTTP 304 重新获取缓存锁并校验元数据/源快照后才报告无变化，不写入或激活缓存暂存区。POSIX 已有相同行为，完整 bundle 摘要校验、旧缓存兼容和手动更新策略保持不变。
- 定向 Rustfmt、`git diff --check` 与规划结构校验通过；未运行测试、Windows target 编译、真实 HTTPS 更新或运行验证。实现提交 `12a38ee3` 与 Batch 105 交付文档提交 `2e2b8c88` 已推送到 `origin/main`。全工程 Rust parity 与旧语言清理仍未完成。

## 2026-11-20 Batch 106 Machunt 后台项目状态

- Rust Machunt 对 macOS `sfltool dumpbtm` 结果增加结构化状态：命令成功且输出为空时标记 `CLEAR`；存在可识别的非空 `Name:` 项时标记 `REVIEW` 并保留逐项发现；命令缺失/失败、超时/超限、非 UTF-8 输出或非空但没有可识别名称时标记 `INCOMPLETE` 并留下扫描注记。超时与输出上限继续生效。
- 独立 CLI 文本和 HTML 报告通过既有状态渲染展示结果；HTML 按检查章节分组，Material 导出 schema 与 Bash 兼容 JSON 不变。定向 Rustfmt、`git diff --check` 和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、真实 `sfltool` 扫描、GUI、Windows/Linux target 编译或跨平台运行验证。Bash 源码及 MIT 声明继续保留，全工程 parity 和 legacy 可达性清理仍未完成；详见对应 Batch 106 planning 记录。
- 当前父仓库跟踪源码族计数：Rust 778、JS/TS 552、PowerShell `.ps1/.psm1/.psd1` 218 加 `.ps1xml` 9、Python 3、shell 4、CMD 1、Swift/C# 0。数量包含上游、测试、构建和支持文件，不代表迁移百分比；Android CleanAD gitlink 内部源码不计入。

## 2026-11-20 Batch 107 Machunt 已知 IOC 状态

- Rust Machunt 已知恶意路径检查现在只有在 HOME 可用、8 个固定路径查询均成功、Apple 命名启动项根目录可遍历、所有候选 PLIST/签名查询完成且未命中时才标记 `CLEAR`。存在 IOC/伪装项时保留原发现并标记 `REVIEW`；路径权限、遍历上限、PLIST 解析、命令或签名检查不完整时标记 `INCOMPLETE`，不因空发现推断通过。
- `codesign` 不可用现作为未分类错误向 Machunt 调用方传播；已知 IOC 扫描报告不完整，现有 LaunchAgent 扫描增加未分类注记，而不再把无法启动命令称作确定的无效签名。原有发现、评分和 bounded scan 限制保留。验证结果、未执行的测试/运行/平台范围和提交交付见 Batch 107 planning 记录；Bash 源及 MIT 声明保留，整体功能 parity 与旧语言清理仍未完成。

## 2026-11-20 Batch 108 Machunt 配置与扩展状态

- Machunt sections 5/6 的 Rust CLI 报告增加独立 CLEAR/REVIEW/INCOMPLETE 状态。配置描述文件的 `profiles list -all` 与 `profiles show` 必须都成功才可能 CLEAR；profile marker 即使出现在失败命令输出中仍保留发现，但任何查询不完整都会使状态为 INCOMPLETE。
- `kextstat` 现在要求成功退出和可识别的表头才能报告无第三方条目；`systemextensionsctl list` 要求成功且有输出。命令不可用、失败、超时、超限、空的 system-extension 输出或不可识别的 kext 输出均标记 INCOMPLETE，并保留能够从部分输出识别到的发现。
- 现有 finding 文案、类别、严重度与评分维持不变；状态只进入 standalone Rust CLI 的文本/HTML 报告，Material/shared export schema 保持不变。Machunt Bash 源及 MIT 声明继续保留，完整报告 parity 和旧源可达性审查仍未完成。
- 实现及验证范围记录于 `documents/planning/2026-11-20-rust-migration-batch-108-machunt-config-status/`。本批不代表全工程 Rust parity 或旧语言组件清理已完成。

## 2026-11-20 Batch 109 Machunt SUID/SGID 覆盖状态

- Machunt section 11 的 Rust 扫描现在为 SUID/SGID 检查输出 CLEAR、REVIEW 或 INCOMPLETE。六个固定扫描根会先解析为规范路径并去重；仅接受标准 `/tmp -> /private/tmp` 与 `/var/tmp -> /private/var/tmp` 别名，无法访问、不是目录或意外重定向的根会标记覆盖不完整。
- 保留既有 `-xdev`、普通文件与 SUID/SGID 位筛选、`/System/` 排除、每个命中 12 分扣分、100,000 项/30 秒限制及路径不进入 UI 的行为。任一根或遍历达到不完整条件时，已找到的命中和评分仍保留，状态显示 INCOMPLETE。
- Machunt Bash 来源及 MIT 声明继续保留；其他报告章节及独立源文件完整可达性审查仍未完成。详细实现与验证范围记录于 `documents/planning/2026-11-20-rust-migration-batch-109-machunt-suid-status/`。

## 2026-11-20 Batch 110 Machunt 环境持久化与信任证书状态

- Section 22 的 Rust CLI 状态现在区分 legacy `environment.plist` 存在、缺失及无法检查。缺少 HOME 或文件元数据查询失败会标记 INCOMPLETE；发现文件仍保留既有评分与汇总 finding。应用集成行为仍只检查该文件，不新增独立 Machunt 脚本的 DYLD 启动项循环。
- Section 23 现对当前用户及 root 时的管理员 trust-settings 查询记录 CLEAR/REVIEW/INCOMPLETE。所有所需查询必须成功才能 CLEAR；失败命令的输出若含证书记录仍保留 finding，但总状态为 INCOMPLETE。证书详情和 plist 内容不进入报告。
- 状态仅扩展 standalone Rust CLI 文本/HTML 报告；Material/shared export schema、既有评分、超时和输出上限不变。Machunt 上游源与完整报告 parity/可达性审查仍未完成。详细范围见 `documents/planning/2026-11-20-rust-migration-batch-110-machunt-env-trust-status/`。

## 2026-11-20 Batch 111 Machunt 自动安全更新状态

- Section 16 的 Rust 扫描现对 `ConfigDataInstall` 与 `CriticalUpdateInstall` 提供结构化状态。仅当两项命令均成功且各自输出精确为 `1` 才标记 CLEAR；发现任一项为 `0` 保留原 12 分扣分和一个隐藏 finding，并标记 REVIEW。
- 任一查询非零退出、不可启动、输出非 UTF-8 或值无法识别时标记 INCOMPLETE；若其他查询已经观测到 `0`，仍保留该证据和评分。状态由 standalone CLI 现有文本/HTML renderer 展示，不改变 Material/shared export schema。
- 定向 Rustfmt、`git diff --check`、规划校验及锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；存在既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、真实 defaults 查询、GUI、Windows/Linux target 编译或运行验证。Machunt Bash 源继续保留，完整报告 parity 与旧源可达性审查仍未完成。详见 `documents/planning/2026-11-20-rust-migration-batch-111-machunt-update-status/`。

## 2026-11-20 Batch 112 Machunt Shell Startup 覆盖状态

- Section 13 的 Rust 扫描现对五个 HOME-relative 启动文件和两个系统级文件输出 CLEAR/REVIEW/INCOMPLETE。HOME 缺失时仍检查系统级文件，但整体覆盖为 INCOMPLETE；预期文件缺失和非普通文件继续跳过，其他 metadata/open/read 错误标记不完整。
- 超过 1 MiB 或 UTF-8 无效的文件标记不完整，同时仍在可读文本中匹配现有可疑命令规则；命中仍保留每文件 4 分扣分。regex 与 `path_helper` 排除不变，文件内容不进入报告。状态仅由 standalone CLI text/HTML renderer 展示，不改变 Material/shared export schema。
- 定向 Rustfmt、`git diff --check`、规划校验与锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；存在既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、实际 startup-file 扫描、GUI、Windows/Linux target 编译或运行验证。Machunt Bash 与 MIT 声明保留，完整 parity 和旧源可达性审查仍未完成。详见 `documents/planning/2026-11-20-rust-migration-batch-112-machunt-shell-startup-status/`。

## 2026-11-20 Batch 113 Machunt 持久化覆盖状态

- Section 4 的 Rust CLI 现分别为 cron/at 路径、LoginHook 偏好和 emond 规则输出 CLEAR、REVIEW 或 INCOMPLETE。预期缺失路径及明确报告键不存在的 LoginHook 查询视为干净；意外 metadata/命令/解码/目录读取/迭代错误和扫描上限标为不完整。非 root 扫描明确标记未查询的全局 LoginHook 覆盖范围为不完整。
- 保留既有 finding 标题、严重度、路径和扣分：cron/at 每项 4 分，LoginHook 每项 30 分，emond 命中 4 分；不完整状态不会丢弃已观测 finding。文本与 HTML 的通用截断提示现说明检查可能未完成或显示上限已触发。
- 用户 crontab 内容、cron 文件内容和 `/etc/periodic` 清单仍不进入 app-integration 数据。状态通过独立 Rust CLI 现有 renderer 显示，不新增共享导出 schema 字段；Machunt Bash 源及 MIT 声明保留。
- 定向 Rustfmt、`git diff --check`、规划校验及锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；存在既有 Android/Homebrew dead-code 和 `block 0.1.6` future-incompatibility 警告。未运行测试、defaults/cron/emond 实际查询、GUI 或 Windows/Linux target/runtime 验证。详见 `documents/planning/2026-11-20-rust-migration-batch-113-machunt-persistence-status/`。

## 2026-11-21 Batch 114 Machunt SSH key 覆盖状态

- Section 19 的 Rust CLI 现为 `/var/root/.ssh/authorized_keys` 与 `$HOME/.ssh/authorized_keys` 提供 CLEAR、REVIEW 或 INCOMPLETE。缺失路径为预期状态；HOME 缺失/为空、路径查询或有效 UID 可读检查失败、非普通文件、打开/读取错误、非 UTF-8 内容及超过 1 MiB 均标记覆盖不完整；可读取部分仍参与原有非空非注释行计数。
- 保留每个命中路径 4 分扣分、隐藏 finding 计数、非阻塞打开、两路径分别计数（即 HOME 为 `/var/root` 时不去重），且不记录 SSH 公钥行、文件路径或名称。状态由 standalone Rust CLI 现有 renderer 展示，不新增 Material/shared export schema 字段。
- 定向 Rustfmt、`git diff --check`、规划校验及锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；存在既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、SSH key 实际扫描、GUI 或 Windows/Linux target/runtime 验证。详见 `documents/planning/2026-11-21-rust-migration-batch-114-machunt-ssh-key-status/`。

## 2026-11-21 Batch 115 Machunt 本机账户与 sudoers 覆盖状态

- Section 18 的 Rust CLI 现分别为隐藏登录账户和 sudoers drop-in 检查输出 CLEAR、REVIEW 或 INCOMPLETE。`dscl` 用户列表/属性查询失败、非 UTF-8 输出、未知 UID/shell 属性及扫描上限会标记不完整；仅 `IsHidden` 明确报告 `No such key` 且未返回属性值时按可选标记缺失处理。部分查询中已识别的隐藏账户仍保留原 critical/-30。
- 非 root 时保留原 medium/-4 权限提示并将 sudoers 范围标记为 INCOMPLETE。root 扫描保留可见非 README 普通文件筛选、`NOPASSWD|ALL *= *\(ALL` 规则表达式及每个命中文件 critical/-30；目录/项/文件错误、UTF-8 不完整及安全上限均有扫描注记。文件以非阻塞方式打开。
- 不展示管理员组/普通账户列表，不记录账户名、sudoers 路径或规则内容；状态仅由 standalone Rust CLI renderer 显示，不新增 Material/shared export schema 字段。锁定离线 macOS host Cargo check、定向 Rustfmt、`git diff --check` 和规划校验通过；未运行测试、真实 DSCL/sudoers 扫描、GUI 或 Windows/Linux target/runtime 验证。详见 `documents/planning/2026-11-21-rust-migration-batch-115-machunt-account-sudo-status/`。

## 2026-11-21 Batch 116 Machunt 网络邻域覆盖状态

- Section 20 的 Rust CLI 现分别为默认网关、Wi-Fi 网络名和 ARP 重复 MAC 检查输出 CLEAR、REVIEW 或 INCOMPLETE。成功但无网关/SSID 及空 ARP 表保持为正常信息状态；查询不可用、非零退出、非 UTF-8 输出或非空且无法识别 MAC 的 ARP 输出标记不完整。
- 即使命令非零退出或含无效 UTF-8，仍解析可读 ARP 输出并保留重复 MAC 线索及原 medium/-4 评分；状态摘要不包含 IP、MAC、SSID 或网关值。已有网关/Wi-Fi/ARP notes、40 行展示上限、命令超时及输出上限保持不变，不新增共享 Material/export schema 字段。
- 验证：定向 Rustfmt、`git diff --check`、规划校验与锁定离线 macOS host Cargo check。未运行测试、实际 route/ipconfig/arp 查询、GUI 或 Windows/Linux target/runtime 验证。详见 `documents/planning/2026-11-21-rust-migration-batch-116-machunt-network-neighborhood-status/`。

## 2026-11-21 Batch 117 Machunt 网络连接覆盖状态

- Section 8 的 Rust CLI 现分别为 TCP listening sockets 与 established connections 输出 CLEAR 或 INCOMPLETE。只有受支持的 `lsof` `COMMAND` header、成功退出、完整 UTF-8 输出和未触发显示上限时才能确认查询完成；命令不可用/失败、非 root 可见性受限、无法识别 header、非 UTF-8 输出及 40 行/384 字符上限均标记不完整。失败命令的部分 socket rows 仍保留。
- 可见 socket 仍只是 section 8 清单信息，不新增风险 finding 或扣分。root 模式继续过滤四类系统 listener，保留 5 秒命令超时、每输出流 1 MiB、每类最多 40 行与单条 384 字符限制；状态摘要不重复进程名、端口或地址。该 collector 仍仅用于 standalone CLI，app-integration 路径未改变。
- 锁定离线 macOS host Cargo check、定向 Rustfmt、`git diff --check` 和规划校验通过；未运行测试、实际 lsof 查询、GUI 或 Windows/Linux target/runtime 验证。详见 `documents/planning/2026-11-21-rust-migration-batch-117-machunt-network-connection-status/`。


## 2026-11-21 Batch 118 Machunt JSON 不完整检查门控

- Rust 独立 CLI 的 Bash v2 兼容 JSON 现会在任一已记录 `CheckStatus` 为 `INCOMPLETE` 时拒绝生成；原有 finding 截断/隐藏、deep-log 不完整保护保持不变，防止缺少覆盖状态字段的 legacy JSON 仍呈现为完整的分数和计数。
- JSON 字段与 schema 未更改。已有文本报告及用户请求的 HTML 报告仍写出可用结果与检查状态，随后 CLI 返回 JSON 未写出的错误；只覆盖当前已有结构化状态的检查，尚未状态化的 collectors 和 app-integration 跳过项仍是后续迁移差异。`machunt.sh` 与 MIT 许可继续保留。
- 定向 `rustfmt --check`、`git diff --check`、规划校验及 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，保留既有 dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、Machunt 实际扫描、GUI 或 Windows/Linux 构建和运行验证。

## 2026-11-21 Batch 119 Machunt TCC 授权清单

- Machunt Section 15 的 Rust 扫描现以固定 `/usr/bin/sqlite3 -readonly` 查询用户 TCC 数据库；仅在 root 运行时继续查询系统数据库。扫描先检查 SQLite journal header；WAL 模式只有在现有 `-wal` 和 `-shm` sidecar 均可读时才执行查询，缺失时标为 INCOMPLETE，避免 SQLite 为只读 WAL 访问创建辅助文件。查询设置 `temp_store=MEMORY`。SQL 保留 `auth_value > 0` 和 Bash 原有授权状态映射，服务与客户端先 hex 编码再严格解码，避免字段分隔符污染报告。
- 每次查询有 10 秒超时、512 KiB stdout 上限和全局 200 条展示上限。超时、非零退出、输出/行/标识长度上限或畸形行都会将覆盖状态标记为 INCOMPLETE，同时保留可解码的部分行。缺少 sqlite3 和数据库不可读时仍保留原有覆盖扣分；正常授权只作为人工复核信息，不计入风险评分。
- Material 报告将授权项放入默认展开的限高滚动列表，并本地化简中、繁中、英语的范围、说明和状态文案。CLI 文本/HTML 使用同一报告 notes 与结构化检查状态，CLI redaction 仍对 notes 生效；应用导出隐私提示补充说明报告可能包含 TCC 授权与应用标识。
- 定向 Rustfmt、`git diff --check`、规划格式校验及锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、真实 TCC 数据库查询、GUI 或 Windows/Linux target/运行验证。
- `OSXUtility/Resources/machunt.sh` 与 MIT 声明继续保留；本批只补齐 TCC grants parity，Machunt 其他报告差异、整体 Rust 功能对等与 legacy 可达性审查仍未完成。实现细节见 `documents/planning/2026-11-21-rust-migration-batch-119-machunt-tcc-grants/`。

## 2026-11-21 Batch 120 Machunt 下载隔离覆盖状态

- Machunt Section 16 的 Rust quarantine-xattr 扫描现报告 `CLEAR`、`REVIEW` 或 `INCOMPLETE`：完整扫描无 quarantine 项为 CLEAR，发现项为 REVIEW；缺失扫描根、权限/元数据/xattr 错误、文件系统不支持 xattr 或安全/显示上限时为 INCOMPLETE，并保留已读到的发现项。缺失 `com.apple.quarantine` 属性仍作为无命中处理，未改变 informational finding 的风险评分。
- Material UI 展示本地化的 Section 16 状态、发现标题/类别/来源和不完整说明，覆盖简体中文、繁体中文、英语。通用截断提示改为说明报告可能不完整或达到安全/显示上限，避免把元数据错误误报为 300 条发现项上限。CLI 文本/HTML 复用结构化状态；JSON schema 未变，现有 INCOMPLETE 门控生效。
- 扫描仍与上游脚本一致仅在非 `app-integration` 模式运行；`machunt.sh` 与 MIT 声明保留。Batch 120 补齐的是 Section 16 覆盖状态，不代表 Machunt 其余报告章节、整体 Rust 功能对等、旧语言可达性审查或 Windows/Linux 运行验证已完成。
- 定向 Rustfmt、`git diff --check`、规划格式校验及锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、真实下载目录扫描、GUI 或非 macOS 目标构建/运行验证。实现记录见 `documents/planning/2026-11-21-rust-migration-batch-120-machunt-quarantine-status/`。

## 2026-11-21 Batch 121 Machunt 持久化基线状态

- Machunt Section 17 的 Rust 扫描现通过共享 `CheckStatus` 输出 CLEAR、REVIEW 或 INCOMPLETE。首次完整清单成功保存、后续无新增（仅有移除也视为正常信息）为 CLEAR；发现新增持久化/登录项为 REVIEW；HOME/清单不完整、基线读取或写入失败、finding 显示上限触发为 INCOMPLETE。保留原有新增项 findings、每项评分扣分、移除说明和基线文件更新行为。
- Material 报告新增基线状态行及三语文案；上限提示也提供简中、繁中和英语。用户接受当前基线后，状态同步更新：成功替换不可读/无法写入的基线可转 CLEAR；既有新增 finding 仍保持 REVIEW，截断结果仍保持 INCOMPLETE。CLI 文本/HTML 通过已有状态 renderer 展示，JSON schema 不变。
- 状态字段属于 macOS-only Machunt collector；跨平台 Material 显示与主界面接受操作中的状态访问均置于 macOS cfg guard。app-integration 扫描仍跳过独立脚本基线章节。
- 验证：本机 `x86_64-apple-darwin` 锁定离线 Release 编译 `app-unified` 与 Finder 扩展通过，随后组装本机 `.app`，检查三个可执行文件均为 x86_64、plist 有效且 ad-hoc 签名验证通过；包内有 72 个 Cargo 依赖缺少许可证文件，因此仅本机预览。Rustfmt 对语言、基线和 Material 文件通过；`main.rs` 全文件存在既有排序/格式差异，本批修改区无 formatter diff。`git diff --check` 与规划格式校验通过。未运行测试、启动 GUI、实际基线文件读写或 Windows/Linux 目标构建/运行验证。实现和限制详见 `documents/planning/2026-11-21-rust-migration-batch-121-machunt-baseline-status/`。

## 2026-11-21 Batch 122 Machunt LaunchAgents/LaunchDaemons 覆盖状态

- Machunt Section 2 的 Rust 持久化扫描现以共享 `CheckStatus` 输出 CLEAR、REVIEW 或 INCOMPLETE。完整检查且没有签名/路径复核项为 CLEAR；发现可疑项或 Developer ID 发布者需确认时为 REVIEW；启动项清单警告或截断、无法分类的程序入口、签名/公证命令错误、路径上限或 finding 显示上限为 INCOMPLETE，并保留已识别 findings 与原评分扣分。
- LaunchAgent 扫描保留 `RunAtLoad=true` 上下文，不新增评分；Machunt 专属扫描会报告无法安全表示或检查的候选 plist。空 `HOME` 被所有共享 macOS 启动扫描模式拒绝，避免意外以当前目录构造相对路径；常规启动扫描模式的跳过条目报告行为保持关闭。
- Material 报告新增 LaunchAgents/Daemons 状态、警告说明及简中/繁中/英语文案。无 findings 时若结构化检查为 INCOMPLETE，现显示警告，不再显示绿色无发现；CLI 文本/HTML 使用已有状态 renderer，JSON schema 未改变。`machunt.sh` 与 MIT 声明继续保留；本批不代表 Machunt 整体功能对等或旧脚本可达性审查完成。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 与 `cargo build --release --locked --offline --jobs 6 -p app-unified -p finder-uninstall-extension` 均通过；本机 Intel `x86_64-apple-darwin` Release 编译耗时 22 分 48 秒。`.app` 位于 `dist/OSXUtility-Unified-Release-0.1.0-x86_64-20261121-local-batch122.app`，大小 139 MiB；主 GUI、菜单栏 helper、Finder extension 均为 x86_64，三个 plist 校验通过，`codesign --verify --deep --strict` 通过且签名为 ad-hoc。打包器报告 72 个 Cargo 依赖缺少许可证文件，所以该包标记为本机预览、不可再分发。未运行测试、启动 GUI、执行真实启动项扫描或 Windows/Linux 目标构建/运行验证。实现与核验记录见 `documents/planning/2026-11-21-rust-migration-batch-122-machunt-launch-persistence-status/`。

## 2026-11-21 Batch 123 Machunt 运行进程覆盖状态

- Machunt Section 7 的 Rust 运行进程扫描现通过共享 `CheckStatus` 输出 CLEAR、REVIEW 或 INCOMPLETE。无复核 finding 且进程列表与签名检查完整时为 CLEAR；未签名、ad-hoc、无效签名或可疑路径 finding 为 REVIEW；ps 命令失败/非零退出、输出含非 UTF-8 或无法解析的行、签名检查错误以及扫描/显示上限触发为 INCOMPLETE。可读取的部分进程记录和原有每项 12 分扣分继续保留。
- 保留 legacy 的绝对可执行路径、普通文件、系统路径排除、签名类型和临时/共享/Trash 路径规则；Developer ID 不额外生成运行进程 finding。Material 状态与不完整说明新增简中/繁中/英语文案，CLI 文本/HTML 复用共享状态 renderer，JSON schema 未变。app-integration 的 native-host 跳过行为保持不变，Machunt Bash 源与 MIT 声明继续保留。
- 验证：定向 Rustfmt、`git diff --check` 与锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、实际进程扫描、GUI 或 Windows/Linux 目标构建/运行验证。实现和限制见 `documents/planning/2026-11-21-rust-migration-batch-123-machunt-running-process-status/`。

## 2026-11-21 Batch 124 Machunt 浏览器扩展覆盖状态

- Machunt Section 10 的 Rust Safari、Chrome、Brave、Edge 清单扫描现通过共享 `CheckStatus` 输出 CLEAR、REVIEW 或 INCOMPLETE。HOME 未设置/为空/不可用、扩展目录或元数据无法安全检查、扫描时间/目录项/扩展显示上限触发时为 INCOMPLETE，并保留已扫描的扩展记录；浏览器配置目录不存在仍属于正常未安装状态。发现扩展但扫描完整时为 REVIEW，不发现扩展且扫描完整时为 CLEAR，不改变风险评分。
- 与旧脚本对照后补齐有效 Chromium `manifest.json` 缺少 `name` 时被 Rust 静默省略的差异：报告改用扩展目录 ID 作为名称并保留清单路径。Safari 目录存在不安全候选项时不再同时显示“未发现 Safari 扩展”的完整性文案。Material 状态和 HOME 提示提供简中/繁中/英语，CLI 文本/HTML 使用现有共享状态 renderer，JSON schema 不变；扫描仍仅用于 standalone Machunt。
- 验证：定向 Rustfmt、`git diff --check`、规划格式校验和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、真实浏览器扩展清单扫描、GUI 或 Windows/Linux 目标构建/运行验证。详细记录见 `documents/planning/2026-11-21-rust-migration-batch-124-machunt-browser-extension-status/`。

## 2026-11-21 Batch 125 Machunt 最近敏感文件覆盖状态

- Machunt Section 12 的 Rust 最近敏感文件清单现通过共享 `CheckStatus` 输出 CLEAR、REVIEW 或 INCOMPLETE。完整扫描未发现七日内文件时为 CLEAR；发现路径但扫描完整时为 REVIEW；HOME 缺失/不可用、所有配置根均缺失、根路径类型异常、遍历/元数据错误、扫描或显示上限触发时为 INCOMPLETE，同时保留已经找到的路径。状态只用于人工检查，不添加评分或风险 finding。
- 保留 legacy 扫描根、深度 2、七日窗口、`.plist.lockfile` 与 `/com.apple.` 排除；继续限制 5,000 项、5 秒和 100 条路径。Material 状态与说明提供简中/繁中/英语；standalone CLI 文本/HTML 复用现有结构化状态 renderer。Bash 来源和 MIT 声明继续保留。
- 验证：定向 Rustfmt、`git diff --check`、锁定离线 macOS host Cargo check 与 Release build 通过；Release 编译耗时 20 分 58 秒。`.app` 位于 `dist/OSXUtility-Unified-Release-0.1.0-x86_64-20261121-local-batch125.app`，大小 139 MiB；主 GUI、菜单栏 helper、Finder extension 均为 x86_64，三个 plist 校验通过，`codesign --verify --deep --strict` 通过且签名为 ad-hoc、无 Team ID。打包器报告 72 个 Cargo 依赖缺少本地许可证文件，该包仅供本机预览、不可再分发。未运行测试、真实文件扫描、启动 GUI 或 Windows/Linux 目标构建/运行验证。实现记录见 `documents/planning/2026-11-21-rust-migration-batch-125-machunt-recent-file-status/`。

## 2026-11-21 Batch 126 Machunt 网络与 Hosts 覆盖状态

- Machunt Section 9 的 Hosts、DNS 和网络代理清单现分别输出 CLEAR、REVIEW 或 INCOMPLETE。Hosts 自定义映射保留原 warning 发现与每项 4 分扣分；DNS/代理条目只供人工检查，不新增风险评分。文件/命令失败、非 UTF-8 数据、行/输出上限和隐藏发现会标记不完整，并保留能够解析的部分信息；`scutil` 非零退出时也保留 shell 管道原本可显示的部分 stdout。
- Hosts 继续忽略默认本机映射和 `fetch-github-hosts` 管理块；DNS/proxy 继续使用 `scutil --dns`、`scutil --proxy`、5 秒命令时限、1 MiB 输出、24 行与 256 字符单行上限。Material 状态与错误提示提供简中/繁中/英语；CLI 文本/HTML 复用结构化状态，JSON 遇到 INCOMPLETE 状态沿用拒绝生成规则。Machunt Bash 副本和 MIT 声明保留。
- 验证：定向 Rustfmt、`git diff --check`、15 个新增本地化键唯一性/三语静态检查及锁定离线 macOS host Cargo check 通过；存在既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、读取真实 Hosts 文件、执行 `scutil`、启动 GUI 或验证 Windows/Linux target。实现记录见 `documents/planning/2026-11-21-rust-migration-batch-126-machunt-network-hosts-status/`。

## 2026-11-21 Batch 127 Pi Bash 工具运行时长

- Rust Material Bash 工具卡在执行结束后显示耗时；`app-agent` 按工具调用 ID 记录单调时钟时长，最多跟踪 256 个活动调用，结束或对话结束后清除状态。仅显示大于 100 毫秒的结果，格式与固定版本 pi-rust 一致。
- 时长通过现有工具更新事件传给 UI，简中、繁中和英语都有标签。历史记录没有可信耗时字段，因此继续留空；同一调用 ID 的新 Running 事件不会复用旧耗时。
- 验证：定向 Rustfmt、`git diff --check`、本机 x86_64 macOS 锁定离线 release build、`.app` plist/嵌套签名/架构检查通过；未运行测试或 GUI。实现记录见 `documents/planning/2026-11-21-rust-migration-batch-127-pi-bash-execution-duration/`。

## 2026-11-21 Batch 130 Windows 服务管理 Activity

- Windows 服务管理的扫描、恢复记录读取以及确认后的批量修改/恢复/删除现接入共享 Activity 任务流，显示运行阶段和终态；扫描截断/警告、不可读恢复记录及部分成功操作标记为 `Partial`。
- Activity 标题、阶段和摘要提供简中/繁中/英语。共享摘要只包含服务数量、警告/不可读数量和本地化操作类别；服务名称、恢复记录 ID、路径与 provider 诊断仍只留在原服务面板。provider 行为、确认和服务操作结果处理未改变。
- macOS x86_64 锁定离线 `cargo check`、`language.rs` 与服务面板定向 Rustfmt、13 个本地化键静态检查、`git diff --check` 通过。Windows Rust target 未安装，服务面板通过格式检查；`main.rs` 整文件 rustfmt 存在既有模块顺序/格式差异，因此仅直接复核新增构造器参数，未应用无关格式变更。Windows cfg 分支仅做静态复核；未运行测试、GUI 或设备验证。此项仅覆盖 Windows 服务管理，不代表工程迁移完成或 Kudu 全扫描覆盖完成。实现记录见 `documents/planning/2026-11-21-rust-migration-batch-130-service-activity/`。

## 2026-11-21 Batch 131 Android CleanAD 来源仓库可复现性

- 修复 Android CleanAD 父仓库 gitlink 缺少 `.gitmodules` 映射的问题；重新克隆后可按固定提交获取来源。上游为 `https://github.com/rddmwmddr/android-ad-cleaner.git`，父仓库继续固定在 `ed1cef11e955262caef20a4a90a7c7fe933f816c`，该版本 MIT 许可声明保留在嵌套来源中，本批没有改动上游文件或许可。
- 此修复只恢复来源获取可复现性；机型目录仍有 38 条诊断型配方、301 个未支持步骤、0 个可执行 Rust action。设备实测和功能对等仍待完成。实现与验证见 `documents/planning/2026-11-21-rust-migration-batch-131-android-cleanad-source-checkout/`。

## 2026-11-21 pi-rust slash command 与扩展诊断复核

Material `/provider` 现支持精确 Provider ID、唯一大小写不敏感 ID、pi-rust 内置展示名，以及 `models.json` 自定义 Provider 名称；多词名称可直接匹配。名称冲突时提示候选 ID，不会切换或保存默认项。扩展 Provider 的固定上游 `ProviderManifest` 没有展示名字段，仍使用其 Provider ID。

扩展 loader warning/unsupported 诊断已通过 `prepare_extensions_with_diagnostics` 接入 app 启动、fork 与 reload 路径。诊断最多保留 32 条、每条 512 字符；Material 聊天提供可关闭的诊断卡。应用没有绕过上游的扩展生命周期、资源预检或 ActionBridge。

可选 SQLite durable session journal、逐扩展归属及完整 callback 诊断仍未接入；SQLite writer 与 JSONL transcript store 仍需完整定义双写、恢复和保留策略。上游 `rpi-server` 仍由独立 `rpi-package` 扩展提供，本工程不另造协议服务端。

## 2026-11-23 已退役 PowerShell 模块清理

删除三个已不在当前产品构建/运行路径中的第一方 PowerShell 模块：`scripts/modules/PowerShellRuntime.psm1`、`ReleasePackage.psm1`、`ReportWriter.psm1`。Rust Windows release staging/validation 已由 `app-cli` 和 `app-integration::ReleasePackageService` 负责，运行报告由 Rust 路径生成和脱敏；当前发布 allowlist 不带 PowerShell module 源码。根目录 `Sha256Sums.txt` 同步删除对应三条历史文件摘要。

其余非 Rust 文件不按扩展名统一删除：第三方 Win11Debloat、Cleaner Plus、Kudu 与 pi-rust 来源、平台配置/注册表/YARA 数据、运行时 DLL/EXE、许可文本、构建和兼容入口仍有数据、来源、运行或打包职责。`HostsUpdate.psm1` 的自定义来源兼容性、`SoftwareUpdateStore.psm1` 的 Windows 策略差异和 `YaraXScan.psm1` 的平台行为对等仍未闭环，因此保留。此次清理只退役已审计模块，不代表整体迁移完成；验证不包含测试、Windows/Linux 构建或 UI 实机运行。
