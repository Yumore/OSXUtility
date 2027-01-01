# OSXUtility 模块遗漏与风险复核（2027-01-01）

前四节保留初查基线 `main` / `c5b17ddd3` 的发现和当时行号。当前修复结果见文末 [R1–R10 修复跟踪](#修复跟踪2026-12-20)。配套阅读[工程业务逻辑总览](../demands/2026-12-13-工程业务逻辑总览.md)，其中有调用图、平台路由和数据所有者。

**先恢复可构建性，再处理两条升级链的版本一致性。** 36 个 Page 变体在适用平台均能找到导航和中央分派，优先问题出在构建输入、异步结果归属和外部工具边界。下列 P0 阻断主程序构建，P1 涉及用户确认的操作对象或发行依据，P2 影响结果完整性、响应或可维护性。优先级是本轮建议。静态确认表示代码路径可确定，实际后果仍需相应环境复现。

## 1. 工作区逐包盘点

按根 [Cargo.toml](../../Cargo.toml) 和 Cargo metadata 列出全部 18 个成员。文件数统计各成员内 Git 跟踪的 `.rs`，含构建脚本和测试，共 766 个。统计用于界定范围，未逐行审查全部文件。

| 成员 / 入口 | 文件数 | 调用关系、业务结果与边界 |
| --- | ---: | --- |
| [app-unified](../../runtimes/app-unified/src/main.rs) | 291 | 默认桌面入口。装配能力、页面、worker、历史和独立命令模式。直接接入下列业务库及系统工具，见 R1–R8、R10。 |
| [app-core](../../runtimes/app-core/src/lib.rs) | 143 | 定义扫描、计划、确认、事件、设备与更新契约，执行规则判断。平台是否落实契约需另测。 |
| [app-integration](../../runtimes/app-integration/src/lib.rs) | 45 | 命令、ADB 会话、引擎、发布服务。依赖 core、备份库，Windows 下再接 Windows provider。设备版本检查与安装分两次调用，见 R2。 |
| [app-platform-posix](../../runtimes/app-platform-posix/src/lib.rs) | 17 | 接 core，提供系统清理、隐私、计划、历史、恶意文件处置及密钥存储。Unix Hosts、包管理等另在 GUI。 |
| [app-platform-windows](../../runtimes/app-platform-windows/src/lib.rs) | 134 | 对接 core、备份和 NTFS，承担注册表、服务、迁移、清理与审计。GUI 和 CLI 都有调用，需各测确认与失败分支。 |
| [app-android-backup](../../runtimes/app-android-backup/src/features/android/android_backup_store.rs#L357) | 4 | 校验清单，暂存、重命名提交，另支持列表、导出、删除及旧备份发现。设备写回由会话层执行。 |
| [app-fast-ntfs](../../runtimes/app-fast-ntfs/src/lib.rs#L31) | 1 | 返回大文件候选或取消。[Windows 调用方](../../runtimes/app-platform-windows/src/features/storage/large_file_scan.rs#L235) 复核候选，失败时回退遍历，取消时退出。 |
| [app-agent](../../runtimes/app-agent/src/lib.rs) | 25 | 会话、项目与扩展信任、工具审批、模型配置。对接锁定的 pi-rust，本地补丁覆盖 rpi-cli，升级需回归两端。 |
| [app-material](../../runtimes/app-material/src/lib.rs) | 2 | 提供主题、调色板、字号和控件尺寸。由统一端应用，需验证主题切换和长文本。 |
| [app-ui](../../runtimes/app-ui/src/main.rs) | 64 | 旧 Windows GUI 仍属于 workspace，依赖 core、integration、Windows。仅改这里不会更新统一发行 GUI。 |
| [app-cli](../../runtimes/app-cli/src/main.rs) | 33 | 支持运维、Android 与 Windows 命令，直接依赖 Windows 库。另有[发行二进制](../../runtimes/app-cli/src/release_main.rs)。 |
| [finder-uninstall-extension](../../runtimes/finder-uninstall-extension/src/main.rs#L69) | 1 | Finder 选择应用并构造 URL，主程序[校验路径](../../runtimes/app-unified/src/features/applications/finder_uninstall.rs#L313)后跳到卸载审查。依赖扩展被正确装包。 |
| [app-htcondor-installer](../../runtimes/app-htcondor-installer/src/main.rs#L66) | 1 | 独立安装器，按平台或 Windows 节点角色分流。区分计划、试运行和实际安装。 |
| [build-orchestrator](../../runtimes/build-orchestrator/src/main.rs#L87) | 1 | Windows 构建锁、工具链校验和动作分派。Validate、Release、FinalizeRelease 覆盖不同，见 R9。 |
| [app-macos-packager](../../runtimes/app-macos-packager/src/main.rs#L24) | 1 | 检查主程序及扩展架构，组装 .app、菜单栏助手、图标、规则和许可。见 R1、R4。 |
| [app-linux-packager](../../runtimes/app-linux-packager/src/main.rs#L41) | 1 | 检查 ELF、图标和规则库，打出 tar.gz。缺默认规则库可告警，图标缺失会失败。 |
| [app-macos-iso-packager](../../runtimes/app-macos-iso-packager/src/main.rs#L17) | 1 | Ubuntu 26.04 上校验已有 .app，借助 xorriso 生成 ISO。需单独验证输入包与输出镜像。 |
| [app-license-collector](../../runtimes/app-license-collector/src/main.rs#L55) | 1 | 从 Cargo metadata 和 tree 汇总清单及缺件列表，采集目标与来源有限，见 R4。 |

`runtimes/android-cleanad` 为独立 Git 子模块。桌面更新走官方发布清单和 ADB，不直接构建子模块。工具链、vendor、预置 EXE、规则库与上游脚本不计为工作区成员。仓库已有二进制不能证明本基线可以重建。

## 2. 优先问题与验收条件

### R1 · P0 · 资源删除后仍有编译和打包依赖

- **已定位**　提交 `8dbaae918` 删除 `OSXUtility/`。统一端[语言映射](../../runtimes/app-unified/src/features/platform/language.rs#L9603)仍用 `include_str!` 引入 10 份翻译，[托盘](../../runtimes/app-unified/src/features/platform/application_tray.rs#L127)与[关于页](../../runtimes/app-unified/src/features/system/about_panel.rs#L5)各用 `include_bytes!` 引入一张 PNG。12 个路径均不存在，运行时切换语言或禁用托盘无法补齐编译输入。
- **第二处阻断**　即使绕过主程序构建，[macOS 打包器](../../runtimes/app-macos-packager/src/main.rs#L338)仍需整套 AppIcon 和 Machunt-LICENSE.txt，[Linux 打包器](../../runtimes/app-linux-packager/src/main.rs#L59)仍需 256px PNG。[仓库声明](../../ThirdPartyNotices.md#L29)和[随包声明](../../LICENSES/ThirdPartyNotices.md#L17)还写有已删除的脚本和许可路径。主包 Info.plist 由模板生成，无需据此恢复整个旧应用目录。
- **建议与验收**　只迁移仍使用的翻译、图标和许可，统一编译与打包路径并同步声明。干净检出后检查三端 GUI、实际组装 .app 和 tar.gz，核对语言回退、托盘、关于页、Finder 扩展及许可文件。加一项构建前资源检查，同时覆盖运行时复制路径。

### R2 · P1 · CleanAD 确认目标与安装目标可能不同

[确认框](../../runtimes/app-unified/src/features/android/android_device_panel.rs#L1506)显示设备、当前版本、目标版本和来源。[启动安装](../../runtimes/app-unified/src/features/android/android_device_panel.rs#L1468)只把设备会话、来源和取消令牌传给服务。[服务](../../runtimes/app-integration/src/features/android/android_cleanad_update.rs#L51)再次读取清单，依据第二份清单下载。[会话](../../runtimes/app-integration/src/features/android/android_device_session.rs#L107)校验当前版本仍低于新目标，未与确认时的版本对比。包名、文件摘要、就绪状态和安装后版本回读都已有校验。

**静态确认的缺口**　若用户看到 A → B，确认前后清单改为 C，后续校验可能全部通过并安装 C。设备已经从 A 变为另一低于目标的版本时也可能继续。[原升级记录](2026-12-13-application-upgrade-optimization.md)里“拒绝并发变化”的描述范围过宽。

**验收**　将设备、原版本、目标版本、来源与制品标识绑定到同次确认。模拟清单变化和设备版本变化，两种情况都应停止并提示重查，安装调用次数为零。另测未变化时只安装一次并回读目标。

### R3 · P1 · macOS 自更新切换通道后可保留旧结果

[通道设置](../../runtimes/app-unified/src/features/platform/user_preferences.rs#L21)区分 Stable、Beta、Nightly。[切换处理](../../runtimes/app-unified/src/features/applications/osxutility_update.rs#L216)只重置检查时间和自动检查标记，未清除已显示的更新。[异步返回](../../runtimes/app-unified/src/features/applications/osxutility_update.rs#L90)未比对请求通道。旧检查仍在进行时，[start_check](../../runtimes/app-unified/src/features/applications/osxutility_update.rs#L284)还会直接返回。[安装助手](../../runtimes/app-unified/src/features/applications/osxutility_update_worker.rs#L278)核验已装应用和来源信息，未接收当前通道。

**验收**　先关闭自动检查，查到仅 Nightly 可见的更新后改选 Stable，旧候选和安装入口应立即失效。再开启自动检查，延迟旧请求到切换后返回，旧结果应丢弃并确保新检查实际发出。建议请求携带通道和序号，交接安装前再比对一次。

### R4 · P1 · 许可采集范围与发行范围不一致

[采集器](../../runtimes/app-license-collector/src/main.rs#L55)将 metadata 和 tree 固定到 x86_64-apple-darwin，依赖树只取 app-unified，且[过滤到 registry 来源](../../runtimes/app-license-collector/src/main.rs#L162)。arm64、扩展独有依赖及 Git/path 依赖无法仅凭此报告确认覆盖。[手工声明](../../LICENSES/ThirdPartyNotices.md)已有 pi-rust 和 lz4_flex 记录，不能据此断言这些许可缺失。[缺件告警](../../runtimes/app-macos-packager/src/main.rs#L364)仍允许本地预览包生成。

**验收**　以实际目标和随包二进制的依赖并集对照自动清单、手工声明与包内文件。模拟缺件，确认预览包有明确标记，正式发行不能将该结果视为通过。此项仅评价清单完整性。

### R5 · P2 · Android 配方状态与可操作入口分离

[诊断服务](../../runtimes/app-integration/src/features/android/android_diagnostics.rs#L256)读取配方目录和匹配状态，[统一设备页](../../runtimes/app-unified/src/features/android/android_device_panel.rs#L1955)显示实现等级。[AndroidRecipeRunner](../../runtimes/app-integration/src/features/android/android_recipe_runner.rs#L522)已有只读预览、路线导航和单项开关操作，但[仅 Windows 编译导出](../../runtimes/app-integration/src/lib.rs#L134)。对 18 个成员检索类型及 `run_read_only_route`、`apply_single_ui_toggle` 等方法，只找到声明、实现和导出，未找到 GUI 或 CLI 调用。专用清理、通知和 Quick Apps 各有独立流程，不受该结论外推。

**验收**　如仅提供诊断，界面应明确“配方实现等级”和“本端可用动作”。若要开放执行，先打通设备与页面身份校验、预览、确认、备份、取消和回读，验证不支持的设备只显示诊断。

### R6 · P2 · 下载列表截断和通知漏报

[Endpoint::tasks](../../runtimes/app-unified/src/features/downloads/downloads.rs#L393)读取活动任务，等待和停止队列各固定请求偏移 0、数量 100，无翻页。[刷新处理](../../runtimes/app-unified/src/features/downloads/downloads_ui.rs#L497)直接替换快照。[终态比较](../../runtimes/app-unified/src/features/downloads/downloads.rs#L609)要求上一轮有相同 gid，首次出现即完成的短任务也不会产生通知。此处涉及可见性，未发现据此删除下载文件的逻辑。

**验收**　模拟两类队列各 101 条及跨页移动，逐页去重或明确显示限制。区分首次载入的历史和本次新增的任务，短任务成功、失败各通知一次，重启不重复通知。

### R7 · P2 · 外部命令等待和 Activity 消息积压

- [OCR](../../runtimes/app-unified/src/features/screenshots/ocr.rs#L30) 的探测、语言列表、识别均用同步 output，识别文本收齐才截断。[截图页](../../runtimes/app-unified/src/features/screenshots/screenshots_ui.rs#L596)在 worker 运行，等待期间多项操作禁用。若外部进程挂起，未见本路径主动超时回收。Linux [包管理命令](../../runtimes/app-unified/src/features/packages/linux_operations.rs#L201)限制输出字节，但 wait 无时限。包管理涉及系统事务，超时后应先确认进程和库存状态，避免盲目重试。
- [Activity 中心](../../runtimes/app-unified/src/features/automation/activity_task_center.rs#L28)有已完成任务和日志留存上限，[发送端](../../runtimes/app-unified/src/features/automation/activity_task_reporter.rs#L67)也对相同阶段和百分比节流。但传输使用无界通道，UI 每轮读取直到队列为空。密集不同进度或日志可能延迟渲染，尚无实测卡顿数据。

**验收**　用可控的无响应子进程和高频日志源验证超时提示、临时文件清理、切页响应、取消及终态送达。按单帧时间预算读取，合并重复进度并保留失败和完成事件。

### R8 · P2 · 偏好迁移失败缺少反馈

[偏好加载](../../runtimes/app-unified/src/features/platform/user_preferences.rs#L169)在 macOS 首次初始化、Windows 旧配置导入及语言归一化等路径忽略部分 save 返回值。保存本身有临时文件、刷盘和替换。目录不可写时可能出现本次生效、下次再次迁移的现象，未验证实机发生率。

**验收**　在临时配置目录模拟只读、空间不足及旧格式，允许继续运行并提示持久化失败，恢复可写后重试，重启不重复迁移。

### R9 · P2 · Windows 构建依赖与产物阶段

[BuildRust.ps1](../../scripts/BuildRust.ps1#L17)强制检查项目内 MinGW。当前检出缺少 `runtimes/toolchains/mingw/mingw64/bin/gcc.exe`，已有[手动准备说明](../../mingw.md)。这是该脚本的环境前提，未在 Windows 运行。另据[动作分派](../../runtimes/build-orchestrator/src/main.rs#L101)和[构建参数](../../runtimes/build-orchestrator/src/main.rs#L421)，Validate 包含整个工作区，Release 只编译统一端和 CLI，BuildMain / FinalizeRelease 才委托发行工具。

**验收**　在干净 Windows 环境验证 gcc、windres 和目标工具链，分开记录 Validate、Release、发行目录和清单校验。现有根目录 EXE 不参与当前源码验证。

### R10 · P2 · 统一入口集中维护多套状态，旧 GUI 仍并存

统一端 main.rs 共 10,533 行，同时维护 [UnifiedApp 状态](../../runtimes/app-unified/src/main.rs#L585)、[任务轮询](../../runtimes/app-unified/src/main.rs#L6033)、[离页清理](../../runtimes/app-unified/src/main.rs#L8959)、侧栏及中央渲染。macOS 导航单独定义，旧 app-ui 也有同名业务面板。新增页面若只改渲染分支，可能遗漏另一套导航、后台结果消费或离页清理。当前页面名称核对没有发现缺项。

**验收**　新页面至少核对目标 cfg、可见导航、渲染、后台轮询、离页与退出。优先把相同业务的请求参数、在途状态和返回处理放在同一模块，再从主窗口调用。可先用两条更新链验证这种组织方式，避免同时改动无关页面。

## 3. 按功能目录补充验收

以下覆盖 [app-unified/src/features](../../runtimes/app-unified/src/features/) 的 15 个一级目录。表中列出后续验收场景，未观察到的失败不计为已发生缺陷。

| 目录 | 从入口追到的行为 | 尚需验证的边界 |
| --- | --- | --- |
| platform | 启动探测、偏好迁移、导航、托盘和语言回退 | R1、R8，缺工具和损坏配置下仍可进入设置 |
| applications | 清单、集合、多源检查、Finder 请求、废纸篓恢复和自更新交接 | R3，单来源失联不遗留其他轮次报告，恢复目标冲突不覆盖 |
| packages | MacPorts 队列、Brew、mas、Repo Store、Windows 更新与 Linux 库存回读 | R7，Linux 管理器变化或授权取消。pacman 的升级为全系统动作，确认范围应与命令一致 |
| android | ADB 候选与 serial、诊断、备份、设备设置和 CleanAD | R2、R5，双设备切换、断连、恢复目标不符、安装超时后重查 |
| agent | 模型目录、本地会话、RemoteDriver、项目与扩展授权 | [离页清理](../../runtimes/app-unified/src/features/agent/agent_catalog_ui.rs#L36)、撤销信任、远端断连、审批中关闭会话 |
| automation | Activity、启动项、内存提醒、Kudu 触发与历史 | R7，主机忙时推迟，POSIX 仅扫描，取消或中断后核对最终历史 |
| cleanup | 扫描候选、规则导入、风险确认、回收或迁移回执 | Mole 首次安装有副作用且已有提示，离线验证本地结果仍可见。扫描后目标变化应停止处置 |
| storage | 容量快照、对比、磁盘维护及文件粉碎 | NTFS 回退与取消分开验收，快照不可当作文件备份，永久操作单独确认 |
| security | 分引擎扫描、规则维护、威胁候选及处置 | [POSIX YARA](../../runtimes/app-unified/src/features/security/posix_yara_scanner.rs#L406) 缺库、引擎部分失败、文件身份变化时区分未覆盖与无命中 |
| monitoring | 主窗口采样、菜单栏、浮窗和[性能诊断存储](../../runtimes/app-unified/src/features/monitoring/kudu_performance_diagnostics_runtime.rs#L13) | 切页后持续采样成本、传感器缺失、诊断保存失败与云端断开 |
| network | [Unix Hosts](../../runtimes/app-unified/src/features/network/hosts.rs#L415) 重算预览、备份、提权写入并回读，Windows 单独实现 | 预览后原文变化、拒绝授权、备份可恢复性 |
| archives | 多格式预检、受限解码、创建、解压、进度与取消 | [条目及展开上限](../../runtimes/app-unified/src/features/archives/archives.rs#L43)、磁盘不足、重复目标、取消后的暂存清理 |
| downloads | aria2 子进程、RPC 快照、会话续传和终态通知 | R6，服务掉线、重启和长队列 |
| screenshots | 屏幕选择、裁剪标注、OCR、复制与固定预览 | R7，权限被拒、多屏缩放变化、语言包缺失 |
| system | 关于页、Kudu 服务与恢复、驱动、系统精简、计算共享和用户数据迁移 | R1，权限不足、部分成功、重启要求及恢复点状态，分别核对操作回执 |

## 4. 建议处理顺序与验证范围

1. **恢复构建**。先处理 R1，同时核对 R4 的资源清单及 R9 的环境前提，避免编译修复后才发现装包失败。
2. **约束更新目标**。R2、R3 各做独立回归，先用模拟版本和延迟响应验证，再用隔离设备或测试应用包验收。
3. **补齐产品反馈**。确认 R5 的开放范围，处理 R6–R8，按 R10 收拢模块状态，并补上业务库到调用端的异常路径测试。优先覆盖设备备份、POSIX 计划和 Agent 授权，这三个独立包内未检出常规 `#[test]` 标记，其他包或上游仍可能有相关测试。

本轮只改文档。x86_64 macOS 上主程序检查因 R1 失败，另选 12 个包检查通过，核心库 451 项测试通过。未运行 GUI、打包、Windows/Linux 目标或 Android 真机操作。详见[验证记录](../loggers/2026-12-20-module-risk-review.md)。

## 修复跟踪（2026-12-20）

以上为修复前基线。以下按问题编号记录增量。

### R1 · 恢复桌面构建资源

从删除前版本迁移翻译、图标和原许可文本，保留已退役的 Swift 入口与脚本的删除状态。统一端 build.rs 检查必需资源，打包器使用同一图标目录和许可目录。

### R2 · 绑定 CleanAD 确认版本和制品

设备检查生成不可由外部拼装的计划。确认时将所选来源和计划交给 worker。服务比较 serial、已装版本、目标版本及完整制品信息，设备锁内再核对原版本。失效后需重查，安装成功仍展示回读回执。

### R3 · 切换更新通道时清空旧请求和候选

每次自更新检查持有独立接收器和来源通道。切换后丢弃旧接收器、候选和状态，允许自动重查，安装前再次比对。保留关闭自动检查时的手动触发方式。

### R4 · 按实际架构采集并拦截许可缺件

以覆盖主程序的 Finder 扩展架构切片生成目标清单，合并 GUI 与扩展的 normal/build 依赖，纳入 Git 和 vendor。打包器默认遇到缺件失败，已有 Local 脚本按本地预览模式生成并写入 LOCAL-PREVIEW-ONLY.txt。正式流程须用 OSXUTILITY_LOCAL_PREVIEW=0，补齐目标清单中的缺件后再分发。

### R5 · 接通只读配方预览

设备页与 CLI 的覆盖查询共用跨平台预览，标明本端仅可查看步骤。为 PHK110 缺少分支语义的步骤补回阻断标记，维持目录的原有校验和零执行权限。

### R6 · 完整读取下载队列并跟踪本次新增任务

等待和停止队列按 100 条分页并按 gid 去重。任一队列超 10,000 条时报错并保留旧快照。跟踪新增和非终态任务，允许短暂移出快照，首次完成或失败后移除跟踪。

### R7 · 限制后台等待和逐帧事件处理量

OCR 探测、语言和识别分别限时 3、5、60 秒，标准输出限 1 MiB，错误输出限 16 KiB。Linux 包事务等待上限 30 分钟，超时提示状态未知，保留事务并阻止进程内重入。Activity 合并连续进度，队列达 1,024 条后抑制新增日志和进度并记录数量，保留生命周期事件，每帧最多消费 128 条或约 3 ms。

### R8 · 保留迁移结果并允许重新保存

偏好加载返回内存值和可恢复的保存告警，迁移和语言归一化合并写入。设置页可手动重试，常规保存成功也清除告警。读取损坏配置仍走独立错误分支。

### R9 · 允许显式指定 Windows 工具链并区分产物阶段

保留仓库内默认路径，增加 PowerShell 参数 -MinGWBinDirectory 和环境变量 OSXUTILITY_MINGW_BIN。启动时核对 gcc 目标及 windres 可用性，向后续 Cargo 传递同一组路径，区分 Release 编译和部署、发行。仍须提供可信的 Windows GNU 工具链。

### R10 · 把页面路由和应用更新检查移出主窗口

[页面路由](../../runtimes/app-unified/src/features/platform/page_router.rs)统一声明页面及平台条件，非 macOS 侧栏据此生成，导航标签和渲染均作穷尽匹配。保留离页清理的顺序。macOS 仍用分组导航，测试按实际 Page 列表核对。[应用检查](../../runtimes/app-unified/src/features/applications/update_checks.rs)集中持有 Sparkle、Homebrew Cask、App Store 的请求、报告和轮询，重新扫描时一并失效。主入口保留全局轮询和退出逻辑，未移除旧 app-ui。

### 补充回归与交付边界

针对初查第 4 节的独立测试缺口补充 5 项回归。Android 备份检查不覆盖已有导出文件、额外文件阻止删除及非法 ID。POSIX 计划检查更改定义时重算到期基准并保留历史。Agent 检查读取与新建目标的区别，并在目录替换后复核授权范围。只为备份模块增加工作区现有 tempfile 的测试依赖。

本机通过主程序 dev 构建和 541 项库及二进制测试。另有两个隔离测试目标共 15 项通过，部分用例与库测试重复。Linux 两架构使用测试 ELF 验证归档。正式 macOS 打包仍因 72 项许可文本缺件终止，明细见[验证记录](../loggers/2026-12-20-module-risk-review.md)。发行前需按锁定来源补齐并复跑严格模式。Windows 原生构建、Linux 桌面、Apple Silicon 实机、GUI、真实更新源及 Android 设备仍需分环境验收。

### R4 复核结论更新（2026-12-20）

原 R4 修复段记录的 72 项缺件已通过逐包核验补齐。许可文本、来源和版本索引见 `LICENSES/third-party/cargo-missing-SOURCES.tsv`。两个 Darwin 目标的依赖采集均无缺件，macOS 正式严格打包实测成功。更具体的版本和验证命令见[验证日志](../loggers/2026-12-20-module-risk-review.md)。本结论仅适用于当前 Cargo.lock 和实际覆盖的主程序/Finder 依赖树。

## 当前复核与新增风险

原 R1–R10 是修复前检查项，现有修复提交和测试记录分别关闭了资源构建、CleanAD 确认、自更新通道、许可采集、配方诊断、下载队列、后台等待、偏好迁移、Windows 工具路径和页面路由问题。R4 的 72 项许可文本随后已补齐，两个 Darwin 目标采集无缺件，严格 macOS 打包通过。新建的三平台工作流和 README 已提交，但本机没有 GitHub Actions run 结果；Windows 与 Linux 发行环境行为不能由 YAML 静态检查代替。

### R11 · P1 · Windows GitHub Actions 未拉取正式发行所需 LFS 文件

[打包工作流](../../.github/workflows/package-platforms.yml)使用 `actions/checkout@v6`，未启用 LFS，也没有后续定向 `git lfs pull`。checkout 的默认工作区因此可能只包含 LFS pointer。`git check-attr` 确认 ClamAV `clamscan.exe`、WinGet MSIX bundle 和依赖包使用 LFS。Windows `FinalizeRelease` 的 `ReleasePackageService` 会从这些运行时目录复制文件，并要求实际发行文件非空且资源/版本有效。当前工作流的 Windows 发行包可能在准备资源或暂存校验时失败。

**优化方案与验收**　避免盲目拉取整个大型 `runtimes/toolchains` 缓存。先从发行 allowlist 推导 Windows 包必需 LFS 路径，再做 include 受限的 LFS 拉取；拉取后检查目标文件不再以 LFS pointer 格式开头，并按 PE、MSIX、签名数据库或 manifest 预期校验类型和哈希。首次在 GitHub Windows runner 完整运行 FinalizeRelease，保存每阶段日志、ZIP 清单和 sidecar 校验结果。若 checkout action 使用 `lfs: true` 会拉取大量开发工具缓存，应评估成本后再采用。

### R12 · P1 · 仓库含用途未说明的 Hosts 备份文件

`runtimes/backups/hosts` 下有 5 个带 2026 年时间戳的 Git 跟踪 `.bak` 文件。仅检查了路径、数量和 Git 跟踪状态，未读取文件内容，因而不能判断它们是合成测试样本还是来自机器的真实 Hosts 备份，也不能判断是否带有私有内部域名或 IP 记录。Windows release allowlist 的根源和该目录的排除情况应在交付审查中核对。

**优化方案与验收**　确认生成者、用途和保留期限。若是测试样本，迁到明确标注为合成数据的测试 fixture 并核对内容；若来自真实环境，应从版本库和未来发行路径移除，并按需要评估历史提交暴露范围。给发布 allowlist 加自动化负向断言，确认 `runtimes/backups/**`、`reports/**` 和用户目录快照不会进入产物。

### R13 · P2 · 平台与架构验证矩阵不覆盖发布实际环境

GitHub 工作流矩阵目前只构建 Intel macOS、x86_64 Linux 和 x86_64 Windows。Apple Silicon、Linux AArch64、安装后 GUI、签名公证和真实 Android 设备均不在该矩阵中。Linux packager 的 ARM 归档曾通过 ELF 样本验证，但不等同于 Linux GUI 目标构建。Windows 最终阶段还会准备外部发行资源，受网络源可用性和 LFS 检出影响。

**优化方案与验收**　保留 PR 必需矩阵，增加定时或手动的 Apple Silicon/macOS 与 Linux AArch64 构建。为平台分别保存构建日志、产物摘要、解包清单、资源校验和基础启动结果。macOS 签名/公证作为持有发布凭据的受保护发布阶段，不混入普通 PR。Android 设备测试维持单独设备矩阵和外部操作记录。

## 优化路线

1. **先恢复 Windows CI 的可复现输入**　处理 R11，使用最小 LFS 文件集和必需资源检查；验证 Windows 完整 FinalizeRelease。当前 workflow 语法检查已过，平台打包尚未运行。
2. **清理仓库与交付边界**　确认 R12 文件来源，再自动比较 LFS、Cargo/Git 依赖、上游 manifest、许可证清单与发行 allowlist。生成 SBOM 与包内文件 hash manifest，并拒绝 pointer、未登记二进制和工作区个人备份。
3. **补全平台证据**　按 R13 建立架构矩阵。每个平台至少保存构建日志、产物摘要、解包清单和基础启动结果；真实权限、系统写入与设备行为分开验收。
4. **收敛重复入口与共享状态**　继续跟踪 app-ui 与 app-unified 的功能差异。完成用途核对后再决定 app-ui 作为迁移参考、测试 fixture 或可移除成员；不要在 parity 未确认前直接删除。按业务目录逐步把主窗口状态和 worker/pending 结果下沉，保留全局退出与轮询协调职责。
5. **稳定跨模块契约**　为 app-core 的危险操作、备份恢复、更新计划、取消和审计结果建立 contract tests，再用各平台 fake provider 和真实 runner 分层验证。每个功能应有“无权限、部分成功、取消、超时、重新打开后恢复”边界记录。

本次追加只依据 tracked 文件清单、源码调用、workflow YAML 和现有验证日志做静态复核。未访问备份内容、未执行 Windows/Linux runner、未核验 GitHub Actions 历史，也未触发实际外部资源下载。R11 已由 LFS 属性和发行必需文件调用点证实为工作流缺项，R12 来源仍待内容所有者解释。

## R11–R13 修复跟踪（2026-12-31）

### R11 · Windows 发行输入

[工作流](../../.github/workflows/package-platforms.yml)在编译前运行[定向校验](../../scripts/release/verify_windows_lfs.py)。仅拉取 Windows 暂存所复制的 ClamAV、WinGet、字体三个目录，逐文件比对 HEAD 的大小、SHA-256 和二进制标识。发行服务再检查暂存文件头，拦截残留指针。YARA-X 在准备阶段由 Rust 更新，包内使用规则库和许可文件。

同时修正发行子进程切回仓库工具链、干净检出许可换行和配置白名单问题。两种换行各锁定一个内容摘要。四份多语言帮助及提示词列入清单，两个迁移来源文件仅允许存在于源码目录。复核结果见[日志](../loggers/2026-12-20-module-risk-review.md)。

### R12 · Hosts 备份

5 份快照均由 `eddf11bf8` 引入。路径、时间戳和文件名格式与 Windows Hosts 更新功能一致，未发现测试或发行引用。每份有 37 条生效的 GitHub 相关公网映射，未见生效的内网地址。无法确认具体生成者，按本机运行数据处理。已从索引移除并忽略整个 `/runtimes/backups/hosts/`，保留本机原件，恢复需求由本机管理。未改变写入前备份和校验流程。

历史提交仍可读取旧快照。其他检出目录更新前如需保留原件，应先另行保存。未重写公开历史，未将映射明细写入报告。Windows 白名单新增备份、报告、用户快照和隔离目录的反例。

### R13 · 平台与架构验证

新增 Apple Silicon 和 Linux AArch64，连同原三项共五个原生任务。编译前检查 Rust host，归档后检查实际程序、资源、清单与启动结果。见[构建矩阵与验证边界](2026-12-20-github-actions-platform-packaging.md)。Windows 保持现有 x64 GNU 发行目标。普通打包不使用正式签名凭据，不执行设备写入。

### R13 原生编译阻断跟进

首次五目标任务确认 Windows 的 LFS 步骤成功。Linux 在读取受保护缓冲区时类型不匹配，Windows 在检查快捷方式硬链接数和转换 COM 接口时编译失败。同步核对了 Windows 诊断文件的标识比较。改用稳定的 Win32 句柄信息，保留拒绝重解析点、多链接快捷方式及文件替换的要求。Linux 显式传递字节切片并回归测试读取上限。Windows 失败摘要使用 UTF-8 输出，避免打印非 ASCII 消息时丢失诊断。

交叉检查进一步定位到扫描工作区重复借用与 Windows GUI 错误。修正清理面板可见性、历史事件语言、工具栏分支、Win11 目录选择、Defender trait 引用、USB 借用和 Win32 BOOL 读取。菜单栏与应用组导入限定 macOS，跨平台包管理入口统一查询仓库安装状态，macOS 继续按实际任务互斥。未更改扫描、清理或安装的执行策略。

### Hosts 更新后完整性（2027-01-01）

各平台的更新规划器输出 `# AntiDefender Hosts begin/end`，原完整性检查只识别 `# fetch-github-hosts begin/end`，导致更新后指纹被清除，托管区块被误报成未托管。现在保存和检查指纹时接受两种成对标记，拒绝混用和重复区块。未改变远程来源格式、授权和系统写入命令。既有文件没有历史指纹时显示缺少指纹，检查不会把当前文件自动认定为可信基线。
