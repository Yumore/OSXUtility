# Windows 功能现状与 GitHub 来源对照表（更新于 2026-11-20）

**日期：** 2026-11-20
**状态：** 本次复核确认 Windows 激活 PowerShell 模块没有产品或发行调用点，已退役其模块、上游诊断脚本和专属 Pester 测试；Rust GUI/CLI、原生 WMI 状态读取、固定 `/ato` 确认流程继续保留。Hosts 写入旧 PowerShell 逻辑已迁至 Rust CLI 兼容入口，PowerShell 仅保留参数转发；仓库外调用者仍未知，未执行 Hosts 写入或实机验收。驱动库存/主动导出、PnPUtil XML 优先枚举、Kudu YARA 手动更新与 Tasks XML 只读 advisory 均已有源码实现；Win11Debloat 独立 1.0 `Settings` 分类导入现可加载随附默认配置且只更新本地 profile。Sandbox/WSL/VirtualMachinePlatform 状态查询已由 Rust DISM API 接管；管理员成功查询仍待实机验证。Rust 发行链改造的 PowerShell AST 与必需路径静态复核已通过，但未构建/准备资源/生成 ZIP；旧版 PnPUtil 文本回退、其他 Windows 版本验证和上游版本差异迁移仍未完成。POSIX Kudu 定时系统扫描现已加入 Rust 调度，但只覆盖应用运行时的 `cleaner:system` scan-only 流程，Linux/macOS 运行行为及完整 Kudu 迁移仍待验证。
**范围：** 用户提出的 Windows 系统优化、系统精简、杀毒清理、系统激活、驱动管理

## 结论摘要

- 2026-11-20 Defender CLI 入口清理：旧 `InvokeDefenderMaintenance.ps1` 只转发参数到 Rust CLI，已删除；当前文档示例直接调用 `antidefender-cli.exe`。Rust 模式解析与运行分派静态对照覆盖原入口的 19 个模式。Windows 目标构建和运行未验证。
- 不直接导入整套 PowerShell/XAML GUI 或第二套工具。AntiDefender 已有大量 Rust 页面和 provider，应先复用并按功能核对缺口。
- 构建/发行入口现指向 Rust `-MainOnly` GUI/CLI 与 CLI `PrepareReleaseAssets`；发行 allowlist 排除旧 C# Engine、MaterialSkin、捆绑 PowerShell 7 及旧脚本，只保留 app 运行依赖和 Rust 消费的数据/规则。该结果是脚本静态复核，不是已验证 ZIP。
- Windows 激活 Rust GUI/CLI 主链路已实现；本机 WMI 读取和 `/ato` 真实执行未验证。
- 系统优化、精简、恶意软件清理和驱动管理都有 Rust 调用链，但功能覆盖并不完整。WinUtil Rust 能力映射见本表 L83–98；WinUtil 26.10.28 来源已固定到完整 commit，并记录 `tweaks.json`、`preset.json` 原始文件 SHA-256；68 个 tweak ID 已完成首轮逐项状态对照，其中 15 个目标/动作可匹配、35 个部分覆盖、14 个缺失，另有 4 个按边界不纳入。AppxDefault 的 18 个 ID 已独立映射并接入 Win11Debloat AppX 选择预设；这只完成来源映射与选择能力，不代表自动移除或全量 WinUtil 迁移。DNS provider/预设与通用系统更新仍未全量迁移。文件未 vendoring 到本仓库。其他已确认差异包括 Win11Debloat Windows App/OEM AppX 候选、Kudu 扫描覆盖与较新规则版本、PnPUtil 旧版文本回退及跨版本/语言兼容验证。
- 截至 2026-11-05 重新核对官方 release 页：WinUtil 最新为 26.10.28（`a94bf5d`），Win11Debloat 最新为 2026.10.30（`5d88bfe`），Kudu 最新为 v3.12.0（`0748de3`，2026-11-02）。本地 Win11Debloat 源脚本基线仍固定于 2026.08.24；Rust Chrome AI 策略及 24 个 2026.10.30 AppX 候选按独立数据补丁纳入。Kudu 业务源码仍固定 v3.8.0，而 Windows 清理规则数据已对齐 v3.12.0。其余版本差异需按稳定 ID、规则和实际 provider 继续复核。
- RAPR 仓库标注 GPL-2.0，文档警告误删驱动可能导致设备失效或系统无法启动；只作行为与风险参考。
- 所有激活能力限定正版授权；不检索或集成第三方激活器。
- HTCondor 已由用户确认是笔误，因此不作为软件候选。
- 旧维护引擎 `-ConfigDirectory` 配置根覆盖此前未在 Rust CLI 等价接通；当前源码已接入审计、迁移预检/执行/还原、软件目录扫描和清理，并对显式目录或必需配置文件缺失 fail closed。默认发现顺序保持不变；workspace `cargo check` 已通过，Windows 真实配置文件行为尚未验证。Win11 兼容性模式不纳入此适配：历史入口曾将参数传给 `Get-DefenderWin11UpgradePreflight`，但旧模块 `scripts/modules/Win11UpgradeCompatibility.psm1` 的预检只读注册表、未读取配置；旧 Apply 函数也没有 `ConfigDirectory` 参数或配置读取。`scripts/archive/DefenderMaintenanceRelease.ps1` 中出现的旧策略读取属于 `BuildDefenderExe.ps1` 明确排除的归档副本，不代表当前可达行为。

## 来源与本地实现

| 用户功能 | GitHub 来源/许可证 | 来源主要功能 | 本工程静态实现 | 当前判断与整合方式 |
|---|---|---|---|---|
| 系统优化 | [ChrisTitusTech/winutil](https://github.com/ChrisTitusTech/winutil)，MIT；26.10.28 固定 commit `a94bf5d7008ddf87731a476f148c1334cca10ed2` | Tweaks/预设、隐私、性能/游戏、电源计划、服务、网络/DNS、Windows Update 与修复 | Rust 页面与 provider 按下方逐项表；本地仅保留 MIT 许可证和来源指针，不 vendoring 上游源码。固定配置：`config/tweaks.json` SHA-256 `01CBA2F0CDF31E3B8E8EABFF50DDC6BDD0A40EB26A3FFB226DA9864BFCB6BEA0`；`config/preset.json` SHA-256 `1A82437C16F0867137836E177990A7A993614132BCD9DD2607C03C3234DDEB73` | **部分覆盖，首轮逐 ID 对照完成但实现不完整。** 68 个 tweak ID：15 个目标/动作可匹配、35 个部分覆盖、14 个缺失、4 个不纳入。另有 18 个 AppxDefault ID 已按固定来源映射到本地精确 AppX 包 ID，并提供 Win11Debloat 选择预设；预设只更新本地选择，不执行移除，不能视为完整 WinUtil AppX 生命周期迁移。预设数量为 Standard 12、Minimal 4、Advanced 17、AppxDefault 18。DNS provider 与通用 Windows Update 工作流仍缺；未覆盖项必须另行审查恢复和系统影响，不执行 WinUtil 脚本 |
| 系统精简 | [Raphire/Win11Debloat](https://github.com/Raphire/Win11Debloat)，MIT；源脚本固定于 2026.08.24，Rust 配置另含 2026.10.30（`5d88bfe`）Chrome AI 策略与 AppX 数据 | 预装应用移除、隐私/遥测、界面配置、配置导入导出等 | `scripts/thirdParty/win11Debloat/Config/{Features.json,Apps.json,DefaultSettings.json}`；Rust 目录、AppX 适配、注册表快照/恢复和配置导入/导出 | **部分覆盖，存在具体版本差异**。Chrome AI 机器策略已作为独立、默认关闭的 Rust feature 纳入；Apps.json 含 166 个目录条目、167 个唯一 ID（其中 AppX 163 项/163 个 ID，WinGet 3 项/4 个 ID），包括 24 个新增默认关闭的候选和 1 个 WinUtil AppxDefault Copilot 条目。AppX provider 上限为 166。Rust 分类导入现接受独立的 Win11Debloat 1.0 `Settings` 文件（含随工程提供的 `DefaultSettings.json`），按应用、系统 tweaks 与部署字段归类；导入只更新本地 profile，不直接应用系统设置。原有 `Microsoft.News`、`EclipseManager` 保留。`DisableDriverUpdates` 现作为默认关闭的 Rust feature 接入常规质量更新驱动排除策略，并沿用预览、注册表备份、确认、状态检测及撤销流程；上游工具主题/语言选择属于其自身 UI，不视为 Windows 系统设置缺失 |
| 杀毒清理 | [AdventDevInc/kudu](https://github.com/AdventDevInc/kudu)，MIT；Rust 业务代码基于 v3.8.0，本地 Windows 清理数据已同步至 [v3.12.0](https://github.com/AdventDevInc/kudu/releases) | Kudu 包含本地清理、安全扫描、隔离、隐私与系统维护 | `app-integration/kudu_malware_scan.rs`、`app-core/malware_scan_core.rs`、Windows/POSIX 恶意软件 provider、Windows 应用清理规则资源；另有 Defender/ClamAV/YARA-X 引擎 | **部分移植，不能称完整覆盖。** Kudu YARA 缓存已有手动更新、完整 bundle SHA-256 校验、平台规则筛选、YARA-X 编译验证、缓存切换与回退；SHA-256 不证明发布者身份。POSIX 现有手动云端规则更新和受限 YARA-X 扫描，并将摘要授权与允许名单接入共享隔离流程；范围仅为现有 Downloads、Desktop、Documents，仍缺上游扫描阶段。扫描器仍显式标记 partial（`KUDU_SCAN_FULL_COVERAGE_MIGRATED = false`）。Windows 应用清理规则现与 v3.12.0 的 152 个 Windows 条目逐项对齐；其他扫描算法和后续上游语义仍需独立核验。隔离/恢复已实现，不重复增加 AV 引擎 |
| 系统激活 | 不选 GitHub 激活器；使用 [Microsoft Software Licensing WMI](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/sppwmi/software-license-provider-) 和 [Slmgr 官方参数](https://learn.microsoft.com/en-us/windows-server/get-started/activation-slmgr-vbs-options) | Windows 自身提供授权状态与激活尝试能力 | `runtimes/app-core/src/windows_activation.rs` 定义状态/许可确认；`app-platform-windows/src/windows_activation.rs` 读取 WMI 并固定系统 `cscript.exe`/`slmgr.vbs /ato`；`app-integration/src/windows_activation.rs` 封装受控调用；GUI `windows_activation_panel.rs` 与 CLI `windows_activation_cli.rs` 已接入 | **Rust UI/CLI 主链路已实现，真实 WMI 与激活行为未验证。** Retail/OEM/MAK 和组织/KMS 通道均受许可条件及确认门控；只在通知状态显示可用的 `LicenseStatusReason` 十六进制码；不读、不展示、不保存产品密钥 |
| 驱动管理 | [lostindark/DriverStoreExplorer](https://github.com/lostindark/DriverStoreExplorer)，GPL-2.0；[PnPUtil 官方文档](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pnputil-command-syntax) | 驱动库枚举、筛选、导出、安装和删除；不当删除可能使设备失效 | app-core/app-platform-windows/app-ui 的 Kudu 驱动管理链路含库存浏览、搜索/筛选/排序、所选/全部包主动导出、Windows Update 更新、旧包回滚导出/恢复及指定包清理 | **库存与主动导出已有 Rust 源码实现，RAPR 能力仍不完整。** PnPUtil 结构化 XML 优先读取；不支持时显式回退并标注旧文本兼容模式，解析失败不报告空库存。任意 INF 安装仍缺；本机 Windows 11 预览版命令核验和 workspace 编译通过，但其他版本/语言环境、绑定与大小数据未实机验证。不复制 RAPR GPL 代码、不支持强制删除在用驱动 |

## 本地调用链核对

以下对应关系来自当前 Rust 源码静态追踪，明确区分页面入口、领域契约和 Windows 执行 provider。出现 provider 不表示与上游完整等价；尚未逐条映射的能力继续保留为缺口候选。

| 功能 | UI/入口 | app-core 契约/策略 | Windows 或集成执行层 | 已确认边界/待比对点 |
|---|---|---|---|---|
| 系统优化：隐私、服务、启动、游戏/性能 | `runtimes/app-ui/src/app.rs` 路由：`Page::AppPrivacy` L26222、`ServiceManager` L26228、`Startup` L26234、`KuduGameMode` L26229、`KuduPerformanceMonitor` L26197；独立面板为 `kudu_privacy_shield_panel.rs`、`kudu_game_mode_panel.rs`，服务/启动/性能由 `app.rs` renderer 实现 | `runtimes/app-core/src/kudu_privacy_shield.rs` 的 `KuduPrivacyShieldProvider`/`run_kudu_privacy_operation`；`kudu_service_manager.rs` 的 `KuduServiceManagerProvider`、安全目录和恢复校验；`kudu_startup.rs`、`kudu_game_mode.rs`、`kudu_performance_monitor.rs` | `runtimes/app-platform-windows/src/kudu_privacy_shield.rs`、`kudu_service_manager.rs`、`kudu_startup.rs`、`kudu_startup_actions.rs`、`kudu_game_mode.rs`、`kudu_performance_monitor.rs` | 有可扫描、可恢复的单项操作；隐私盾牌的固定计划任务读写和 Recovery 已复用 Task Scheduler 2.0 COM，存在性枚举错误失败关闭，写入后复读确认；真实 Windows 任务语义及 COM 阻塞行为未验收。电源计划仅通过游戏模式保存/恢复，不是通用计划管理器。未见与 WinUtil 推荐预设对应的 preset schema、DNS 服务商配置或通用系统更新管理页。具体 tweak 仍以来源、影响和恢复路径为准。
| 系统精简：应用、隐私/遥测、系统配置 | `Page::KuduDebloater`、`KuduWin11DebloatConfig` 及 `kudu_debloater_panel.rs`、`win11_debloat_config_panel.rs` | `win11_debloat.rs`、`win11_debloat_state.rs`、`win11_debloat_backup.rs`、`win11_debloat_telemetry_tasks.rs` | `app-platform-windows/src/win11_debloat_{apps,apply,backup_store,catalog,dism,edge,registry,restore,restore_point,start_menu,state,store_suggestions,telemetry_tasks}.rs`；`app-integration/src/win11_debloat_app_removal.rs`、`win11_debloat_optional_features.rs` | 本地基线有 103 项系统功能和 141 项应用目录，另补入 1 项 Chrome AI 机器策略 feature 及 24 个 Windows App/OEM AppX ID；合并目录为 165 条记录/166 个 ID。具备注册表状态备份/恢复、最近配置及分类配置导入导出；Widgets、Store 与 Sandbox/WSL/VirtualMachinePlatform 状态探针现均走 Rust 只读链路，DISM 成功查询仍待管理员环境验收。Windows Update 驱动策略由驱动管理页只读检查，并在扫描和安装前复查；状态读取异常或值格式错误时停止操作。配置文件与上游 schema 的兼容性仍待核对；上游界面语言/主题偏好不等同 Windows 系统 tweak。
| 杀毒清理：多引擎扫描、规则与隔离 | `Page::KuduMalwareScan`、`KuduMalwareQuarantine`；`kudu_malware_quarantine_panel.rs` | `malware_scan_core.rs` 的 `KuduMalwareScanProvider`、检测归一化/可信路径策略；`malware_actions.rs` 的隔离动作契约 | `app-integration/src/kudu_malware_scan.rs`（本地 Kudu/YARA 缓存更新、检查与扫描聚合）；`app-platform-windows/src/malware_actions.rs`（隔离、校验、恢复）；统一扫描入口另接 Defender/ClamAV/YARA-X | 隔离/恢复及 Kudu YARA 手动更新链路已有 Rust 源码实现：固定 HTTPS 来源、SHA-256 内容校验、YARA-X 编译、缓存切换/回退。SHA-256 不证明发布者身份。Kudu 专属扫描仍显式标为 partial（`KUDU_SCAN_FULL_COVERAGE_MIGRATED = false`）；规则缺失/失效会跳过签名类别并返回部分覆盖。上游 v3.11/v3.12 的 Windows 扫描规则差异仍待逐项迁移，不得宣传完整查杀。
| 安全定义更新 | `Page::SecurityUpdates`、`render_definition_update`；CLI `-Mode UpdateDefinitions` | `definition_update.rs` 的 `DefenderUpdateOptions` 与顺序更新策略；联合扫描复用同一选项；`combined_scan.rs::validate_request` 在执行组件前拒绝 LocalScan 的更新选项 | `app-integration/src/definition_update.rs` 将来源、可选 UNC 路径和“跳过 Defender 签名更新”传给 Defender provider | 独立更新页与 `UpdateThenScan` 共用 Defender 签名来源、跳过选项和 UNC 路径；跳过仅标记 Defender 步骤，ClamAV/YARA-X 更新照常运行。`LocalScan` 不触发定义更新；`app-core` 在组件调用前失败关闭拒绝跳过签名更新、非默认来源或 UNC 路径，GUI 自动入口使用本机扫描默认值。`UpdateThenScan` 更新部分失败时仍扫描已就绪引擎并把总结果保留为 partial；取消更新则不启动扫描。Defender 签名更新不是 Windows Update 管理。静态源码接线不代表真实更新源/UNC 分享可达。
| Windows 激活：正版诊断与修复 | `Page::WindowsActivation`、`windows_activation_panel.rs`；CLI `windows_activation_cli.rs` | `windows_activation.rs` 的 `WindowsActivationProvider`、许可状态/确认类型和通道门控 | `app-platform-windows/src/windows_activation.rs` 读取 Software Licensing WMI 并构造固定命令；`app-integration/src/windows_activation.rs` 经 `ProcessRunner` 执行 | Rust UI/CLI 主链路已存在。静态代码限制 WMI 字段并固定 `ms-settings:activation`、系统 `cscript.exe` + `slmgr.vbs /ato`；真实 WMI 输出、设置页启动、`/ato` 结果均未实机验证。不得读取或展示产品密钥。
| Windows 驱动管理 | `Page::KuduDriverManager`、`kudu_driver_manager_panel.rs` | `kudu_driver_manager.rs` 的 `KuduDriverManagerProvider`：`scan_packages`、`scan_updates`、`apply`、`clean_packages`、`restore_exported_driver`；变更请求要求 `confirmed` | `app-platform-windows/src/kudu_driver_manager.rs`：PnPUtil 枚举、原生 WMI 设备绑定查询及 WUA 的 HardwareID/DriverVersion/DriverDate 补充、原生 Registry OEM 文件夹映射、按包导出回滚副本、主动导出、Windows Update 更新安装、指定包清理与备份 INF 恢复；UI 含第三方包浏览、筛选、排序、虚拟列表与显式导出流程 | 库存浏览与用户主动导出、结构化 XML 枚举及显式兼容降级已有 Rust 源码实现；活动绑定、DriverInfFiles 映射和 WUA 扫描所需的当前驱动信息不再启动 PowerShell。WUA 搜索、隐藏状态、下载和安装由 Windows Update Agent COM 接口执行；Win11Debloat 仅以一个默认关闭的 `DisableDriverUpdates` FeatureId 管理质量更新驱动策略，没有并行 UI 状态副本；驱动扫描读取同一组本机策略状态，命中则跳过 WUA 搜索，安装前及下载完成后复查，策略关闭/状态未知时拒绝安装。固定驱动更新策略查询已改用 Registry API，读取失败/类型不符时失败关闭。当前驱动信息 WMI 只读补充有 8 秒/50,000 行上限；失败或类型异常时字段留空且 WUA 更新仍返回；HardwareID ASCII 比较保留旧 PowerShell `-eq` 的大小写不敏感语义。本机 WMI 数据形状、日期/时区及其他 Windows 版本/语言环境尚未实机验证。任意 INF 安装仍未实现；包大小是内容估算，不代表实际释放空间。删除前重新检查绑定并先导出回滚副本；活动状态读取失败会拒绝删除，PnPUtil 命令不带 `/force`。

### 可执行的缺口判断

- **已实现但未运行验证：** Rust 激活状态模型、Windows provider、GUI 页面和 CLI 命令已接入；WMI/激活命令真实运行验证仍待安排。
- **已确认已有基础，不作为新功能从零建设：** Android 以外的 Windows 驱动管理、Windows 11 精简、系统优化和恶意软件扫描均有 app-core → provider → UI 链路；应先逐项差异核验，不能以“缺少功能”名义再做重复入口。
- **已确认缺口/风险：** Rust 本地没有 WinUtil preset schema、通用 Windows Update 管理或 DNS provider 应用设置；WinUtil 26.10.28 快照逐条映射仍待固定上游源码与配置后完成。Win11Debloat 配置导入/导出与上游 schema 的完整兼容性；驱动排除策略已接入但仍需 Windows 实机验收；Kudu YARA 扫描完整性/行为差异；PnPUtil 旧版文本回退及跨 Windows 版本/语言验证；RAPR 任意 INF 安装。Win11Debloat 新增的 24 个 Windows App/OEM AppX ID 已逐项核对并加入默认关闭目录。Kudu Windows 清理规则已与 v3.12.0 的 152 条 Windows 条目对齐；YARA 缓存手动更新、驱动库存和用户主动导出已有源码实现，但尚无 Windows 实机行为验收。高风险 tweak、绕过激活、强制删除在用驱动继续排除。
- **仍待逐项证据化：** Win11Debloat 配置导入/导出与上游 schema 的兼容性、WinUtil 所有具体 tweak/fix 的一一对应、Kudu 从 v3.8.0 到 v3.12.0 的完整差异。未完成全量条目比对前不宣称与上游等价。

### 旧维护 CLI 的配置目录兼容

- 旧 `scripts/InvokeDefenderMaintenance.ps1` 的 `-ConfigDirectory` 会优先选择自定义配置目录；实际影响 `Audit`、`PrepareMigration`、`ApplyMigration`、`SoftwareMove` 和 `Clean`。旧 `Common.psm1` 对遗漏的单份配置文件还会继续搜索产品默认目录。
- Rust CLI 现已把可选配置目录接到旧入口涉及的五个模式，并为新增 `RevertMigration` 还原入口提供同一 allowlist 覆盖。省略参数时仍走可执行文件祖先目录、当前目录和嵌入配置的既有顺序；显式提供时先解析为现存目录，目录不可用或所需 `MigrationAllowlist.json` / `CleanupPolicy.json` 缺失或无效则报错，不回退到默认配置。与旧 PowerShell `Get-DefenderConfiguration` 的“单份自定义文件缺失则继续搜索产品默认配置”不同，这是有意更严格的 fail-closed 边界，避免漏配时误用另一套迁移/清理策略。
- workspace `cargo check` 已通过；未运行测试、GUI、Windows 系统操作。此能力属于 Rust CLI 配置接口兼容，不是新增 Windows 优化功能；配置文件的真实 Windows 读取/错误行为仍待运行验证。

### README 旧维护命令与 Rust CLI 映射（2026-11-06）

核对范围为 `README.md` 中“旧版 PowerShell 维护脚本”列出的 `Scan`、`DefenderManage`、`ClamScan`、`RootkitDetect` 示例，以及 `runtimes/app-cli/src/main.rs` 的 `Mode::parse`、分派与各模式参数解析。Rust CLI 的实际调用形式是 `antidefender-cli.exe -Mode <模式> ...`；下表只证明文档示例在当前 Rust CLI 中有相应模式和参数路径，不代表旧 PowerShell 脚本的报告格式、日志字段、环境预检或退出码都逐项兼容。

| README 旧脚本示例 | 当前 Rust CLI 入口/实现 | 映射状态与兼容差异 |
|---|---|---|
| `Scan`：默认快速、完全、自定义路径、启动扇区扫描/禁用修复、CPU/超时/HRESULT、取消 | `Mode::Scan` → `run_defender_scan` → `parse_defender_scan_request` → `WindowsDefenderScanner`；支持 `Default`/`Quick`/`Full`/`Custom`、`BootSectorScan`、`DisableRemediation`、`CpuThrottling`、`TimeoutDays`、`ReturnHR`、签名更新来源/UNC、跳过更新和 `CancelScan`。联合扫描 UI/CLI 也支持四种扫描类型 | **README 所列示例均有 Rust 参数路径。** `CustomPath` 与启动扇区/禁用修复只允许用于 `Custom`；联合扫描的扫描类型仅作用于 Defender，自定义路径会传给全部已选引擎；`CancelScan` 不接受其他扫描选项。扫描默认会更新 Defender 安全智能，因此不能当作不联网的只读候选。`-ReturnHR` 仍传给 Defender 扫描器并在扫描结果中输出实际扫描退出码；但 `antidefender-cli.exe` 进程自身按 Rust 状态归一为 0/1/2，而不是把 HRESULT 作为 CLI 进程退出码。CLI 报告封装也不承诺等价旧脚本。 |
| `DefenderManage` 只读：排除检查、MAPS 连接验证、文件信任检查、动态签名、自定义 ASR、ECS、隔离列表、OSCA | `Mode::DefenderManage` → `parse_defender_management_request` → `DefenderManagementCommand` → `WindowsDefenderManagement` / `MpCmdRun.exe` | **全部有 Rust CLI command variant。** 这些命令仍由 Windows 随附的 Defender 命令行组件执行，并要求提升权限；`ValidateMapsConnection` 明确会验证云连接，属于网络检查，不纳入无网络候选。 |
| `DefenderManage` 写入：收集诊断、按威胁名/文件路径还原隔离项、删除定义、启用 Defender | 同一 CLI 模式；`DefenderManagementRequest::validate_and_build_arguments` 校验参数，所有改变状态的命令须同时带 `-Apply -ConfirmationPhrase DEFENDER-MANAGE` | **已接入 Rust CLI 与确认门控。** 这类操作会写入系统/收集诊断，不属于本次只读迁移候选；README 仍保留旧脚本示例供追溯。 |
| `ClamScan`：默认用户目录扫描、指定路径、显式 `ScanLevel Custom` | `Mode::ClamScan` → `parse_clamav_scan_request` → `WindowsClamAvScanner`；默认目标来自系统 Users 目录，自定义目标由 `CustomPath` 决定 | **README 所列形式均有 Rust 参数路径。** 请求模型只携带 `custom_path`，所以 `ScanLevel` 用于校验兼容参数；实际目标由是否提供 `CustomPath` 决定。数据库缺失时扫描流程可能下载病毒库，故不属于可靠的无网络候选。 |
| `RootkitDetect`：无参数只读检测 | `Mode::RootkitDetect` → `run_rootkit_detection_mode` → Windows rootkit provider；参数校验要求为空 | **已实现 Rust 只读路径。** 当前 CLI 已有对应模式，无需新增占位入口。 |

README 示例中未发现缺少 Rust CLI 实现的安全只读功能：`RootkitDetect` 已存在；Defender 管理只读子命令已枚举为 Rust command variant；其余涉及扫描更新、云连接或有副作用。`Audit` 也已作为 Rust CLI 模式实现，但不是该 README 旧脚本章节中的示例。基于此，不新增命令或占位代码；本次只补充迁移证据与剩余语义边界。

旧维护脚本仍保留在源码树，Rust GUI/CLI 不会以这些脚本作为功能执行后端。当前 Rust 应用调用链未发现 PowerShell 业务桥接：Delivery Optimization 缓存检查/清理已迁至 Windows 磁盘清理 COM 处理器，见本计划同名审计章节。仓库本地 `runtimes/powershell/pwsh.exe` 是独立的 PowerShell 7 运行时路径；Rust release allowlist 在 `release_orchestration.rs::is_excluded_manifest_path` 中排除 `runtimes/powershell/`。构建/发行 wrapper 使用维护者的 PowerShell 7 启动 Rust 编排器，这些情况均不表示 GUI/CLI 将 PowerShell 7 打包为应用运行时。

`scripts/BuildDefenderExe.ps1` 与 `scripts/release/FinalizeAntiDefenderRelease.ps1` 由维护者的 PowerShell 7 启动 Rust 构建/发行编排器；这是构建引导层，不是应用功能调用，也不代表 PowerShell 7 进入发行包。原 `scripts/StartDefenderMaintenanceMenu.ps1` 仅启动根目录 Rust GUI，仓库可达性复核后已于 2026-11-20 删除；用户直接运行 `AntiDefender.exe`。`scripts/UpdateChocolateyPackages.ps1` 与 `scripts/UpdateInstalledSoftware.ps1` 曾作为兼容转发器，已于 2026-11-18 删除；当前通过 `antidefender-cli.exe -Mode=UpdateSoftware` 直接选择 `WinGet`、`Chocolatey` 或 `StoreOnly`。所有更新都要求显式 `-Apply -ConfirmationPhrase UPDATE-SOFTWARE`，不会静默更新。Rust `UpdateSoftware` 支持 WinGet、Chocolatey 与 `StoreOnly` 请求；StoreOnly 直接调用现有 Store CLI provider，若其不可用则仅通过随包 WinGet 的 `msstore` 源回退，不执行普通 WinGet 或 Chocolatey 包清单/升级。`scripts/release/AntiDefenderEngineRelease.ps1` 和旧维护引擎仍是可单独查看/运行的遗留源码，但当前 Finalizer 不调用该旧 release 脚本。保留这些脚本不表示 Rust GUI/CLI 会把它们作为功能执行后端。

### Hosts 写入兼容入口迁移到 Rust（2026-11-07）

`scripts/hosts/ApplyHostsUpdate.ps1` 现只保留 `RequestPath`、`RequestHash` 两个旧参数并转发到 `antidefender-cli.exe -Mode=ApplyHostsUpdate`。Rust CLI 限定请求路径为 `downloads/HostsUpdate-{32位十六进制}/request.json`，拒绝 downloads、请求目录和请求文件重解析点，复核请求 SHA-256、当前 Hosts 摘要和预览结果摘要，并维持原有 `request.json.result.json` 字段与每日 `reports/YYYYMMDD` 日志路径。执行复用 `WindowsHostsUpdater`：管理员检查、请求/预览重算、原字节备份校验、原子替换、写后验证、失败恢复及 DNS 刷新均由 Rust provider 负责。

仓库内静态搜索没有发现脚本之外的调用者或生成该请求格式的代码；仓库外调用关系无法确认。GUI 的 `Page::HostsUpdate` 仍走交互式差异预览与显式确认；兼容 CLI 为维持旧契约继续接受已绑定请求、原 Hosts 摘要和结果摘要的请求，不新增参数或交互提示。该 CLI 不绕过 provider 的管理员、路径、身份、摘要、备份、原子替换和失败恢复检查。

**迁移与退役边界：** Rust 已承接请求执行逻辑，旧 PowerShell 主体不再执行 Hosts 写入；`scripts/modules/HostsUpdate.psm1` 仍保留为上游/历史参考，待全量迁移验收后的工程清理阶段再决定退役。`Sha256Sums.txt` 由发行编排统一重算，本次未手动改写。兼容 CLI 保持旧摘要确认契约；真实管理员写入、备份恢复和 DNS 刷新仍须在隔离 Windows 环境验收，本次未运行该命令。

## 上游功能逐项映射

### WinUtil：Tweaks、预设、Power Plan、DNS、更新与修复

**来源证据状态（2026-11-07）：** WinUtil 来源固定为完整 commit `a94bf5d7008ddf87731a476f148c1334cca10ed2`（[官方 commit](https://github.com/ChrisTitusTech/winutil/commit/a94bf5d7008ddf87731a476f148c1334cca10ed2)），按 MIT 许可记录。上游文件未复制进本仓库；对官方原始字节复算：`config/tweaks.json` 69,645 字节、SHA-256 `01CBA2F0CDF31E3B8E8EABFF50DDC6BDD0A40EB26A3FFB226DA9864BFCB6BEA`，含 68 个 ID、26 个 `InvokeScript` 项和 3 个 `service` 项；`config/preset.json` 1,776 字节、SHA-256 `1A82437C16F0867137836E177990A7A993614132BCD9DD2607C03C3234DDEB73`，预设 ID 数为 Standard 12、Minimal 4、Advanced 17、AppxDefault 18。可复查：[tweaks.json](https://raw.githubusercontent.com/ChrisTitusTech/winutil/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json)、[preset.json](https://raw.githubusercontent.com/ChrisTitusTech/winutil/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/preset.json)。固定来源不等于全量映射完成；以下仍是“Rust 本地能力 vs 上游功能面”的部分对照，逐 ID/动作、安全边界和缺口审查尚需继续完成。本表不执行 WinUtil 脚本。

#### 首批逐 ID 语义核对：位置、服务与遥测

| 固定 ID | preset | 上游动作摘要 | Rust 对照与结论 |
|---|---|---|---|
| `WPFTweaksLocation` | Standard、Advanced | 将 `lfsvc` 设为 Disabled（撤销值固定写回 Manual），另写 HKLM `ConsentStore\location\Value=Deny` (REG_SZ)、传感器 `SensorPermissionState=0` 和 `SYSTEM\Maps\AutoUpdateEnabled=0` | Windows 隐私 Material 页新增独立 Location 分类，分别实现服务启动类型、REG_SZ 与两项 DWORD 设置；撤销值遵循固定来源的 Manual / Allow / 1 / 1。每次变更另把实际当前值和类型写入 Kudu 恢复日志；新行标注 WinUtil 来源。**四项动作已迁入，预设编排/一键 preset 工作流仍未迁移；未做 Windows 实机验证。** 来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L106-L141)。 |
| `WPFTweaksServices` | Standard、Minimal、Advanced | 五个服务的固定启动类型集合：CscService、DiagTrack、MapsBroker、StorSvc、SharedAccess | Rust 服务管理器提供单项安全分类和变更确认；隐私页另含 DiagTrack、MapsBroker 单项服务操作。缺少对这五项的同源 preset、完整状态快照及统一恢复契约。**部分能力重叠，不等价于该 preset。** |
| `WPFTweaksTelemetry` | Standard、Minimal、Advanced | 多个 HKCU/HKLM 注册表值、DiagTrack/WerSvc 服务项及 `InvokeScript`/`UndoScript`；部分 `OriginalValue` 使用 `<RemoveEntry>` 哨兵 | Rust 隐私页按固定 setting 提供单项快照与回退；虽有遥测相关设置重叠，但路径、值、目标范围和撤销语义未全部一致，也不执行上游脚本。**部分覆盖；需逐动作绑定并定义安全恢复，不能直接载入 preset。** |

第一批核对了 3/68 个 ID；依据是固定配置字段与 Rust 源码，未在 Windows 上应用或恢复任何设置。

#### 第二批逐 ID 对照：已有 Rust 行为的匹配程度

| 固定 ID | Rust 对应能力 | 结论与差异 |
|---|---|---|
| `WPFTweaksPreventDeviceMetadataFromNetwork` | Win11Debloat `DisableDeviceAutoAppDownload` + `Disable_Device_Auto_App_Download.reg` | 注册表键和值相同，撤销目标也为删除该策略值；写入走 Rust 预览和应用前快照。**动作匹配，端到端 preset 流程不同。** |
| `WPFTweaksStorage` | Win11Debloat `DisableStorageSense` + `Disable_Storage_Sense.reg` | `StoragePolicy\01=0` 与固定上游目标值一致；本地 UI 采用 Rust profile 预览/快照/整份恢复。**动作匹配，交互与恢复粒度不同。** |
| `WPFTweaksDeliveryOptimization` | Kudu 隐私页 `service-delivery-optimization` | `DODownloadMode=0` 写入路径和值一致；Rust 在变更前把实际旧值记入可恢复事务。**操作和原值恢复匹配。** |
| `WPFTweaksDisableStoreSearch` | Win11Debloat `DisableStoreSearchSuggestions` ACL 操作 | 两者都对当前用户的 `store.db` 添加 Everyone 拒绝完全控制；Rust 保存原 DACL、检测外部变化并拒绝覆盖，恢复比上游 grant 更精确；若文件缺失还会创建空占位文件。**目标动作匹配，缺失文件行为不同。** |
| `WPFToggleWindowSnapping` | Win11Debloat `DisableWindowSnapping` + 两向 `.reg` 资源 | 本地写入/撤销值与上游的 `WindowArrangementActive=0/1` 相同。**注册表动作匹配；profile 取消勾选不会单独执行撤销。** |
| `WPFToggleDarkMode` | Win11Debloat `EnableDarkMode` + `Enable_Dark_Mode.reg` | 两项主题值与上游启用态相同；WinUtil 另执行主题/Explorer 脚本，本地只在应用 profile 时写注册表，Explorer 重启是独立可选项。**部分匹配。** |
| `WPFToggleHiddenFiles` | Win11Debloat `ShowHiddenFolders` + `Show_Hidden_Folders.reg` | `Hidden=1` 目标一致；本地静态撤销文件写 `Hidden=2`，上游恢复值为 `0`；WinUtil 还会重启 Explorer，本地重启可选。**部分匹配。** |
| `WPFToggleShowExt` | Win11Debloat `ShowKnownFileExt` + `Show_Extensions_For_Known_File_Types.reg` | `HideFileExt=0` 目标一致；WinUtil toggle 会重启 Explorer，本地重启是独立可选动作。**部分匹配。** |
| `WPFchangedns` | Kudu 网络整理页 DNS 只读枚举/连接计时 | 现有实现可查看网卡 DNS 并手动测 TCP 连接；没有服务商选择、网卡写入或回滚。**只读诊断部分覆盖。** |

这批新增核对 9/68 个 ID；与首批合计 12/68。上述项目仅为固定源数据到 Rust 现有调用链的静态对照，不代表全量 WinUtil 功能、默认预设或实际系统行为已迁移。

#### 其余 56 个 tweak ID 对照索引

以下条目完成了来源目标与本地 Rust 候选的静态初筛。`精确动作` 表示目标写入与来源对齐，不表示 WinUtil 页面工作流已逐项复刻；`部分`、`缺失`、`不纳入` 分别表示作用域/恢复/副作用不一致、没有可匹配的 Rust 功能、或按已批准边界排除。

| 固定 ID | 状态 | Rust 候选与主要差异 |
|---|---|---|
| `WPFAddUltPerf` | 部分 | `kudu_game_mode` 只切换到 High Performance 计划并保存当前计划恢复，不创建 Ultimate Performance 计划。 |
| `WPFMultiplaneOverlay` | 缺失 | 无专用 Rust 项；涉及图形驱动/MPO 设置，需支持精确状态恢复。 |
| `WPFOOSUbutton` | 不纳入 | 上游下载并启动外部工具，违反本项目不动态下载执行第三方程序的边界。 |
| `WPFRemoveUltPerf` | 部分 | 本地可恢复原活动电源计划，但不移除 Ultimate Performance 计划。 |
| `WPFToggleBatteryPercentage` | exact target/action | 已加入 Rust `EnableBatteryPercentage`，默认关闭；使用 HKCU `Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\IsBatteryPercentageEnabled=1`，应用快照会还原原值或值原本不存在状态。无电池设备可能没有可见变化。 |
| `WPFToggleBingSearch` | 部分 | Kudu 有同名策略值，但写入方向与上游启用态相反；Win11Debloat Bing 策略使用另一组键。 |
| `WPFToggleDetailedBSoD` | exact target/action | 已加入默认关闭的 Rust `EnableDetailedBsod`，设置 HKLM `SYSTEM\CurrentControlSet\Control\CrashControl\DisplayParameters=1` 与 `DisableEmoticon=1`；Rust 预览、操作前快照和写后读回用于保护并恢复本机原值。仅影响下一次实际蓝屏，不会主动触发蓝屏。来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L1284-L1308)。 |
| `WPFToggleDisableLockscreen` | exact target/action | 已加入默认关闭的 Rust `DisableLockscreen`，以 HKLM `SOFTWARE\Policies\Microsoft\Windows\Personalization\NoLockScreen=1` 跳过锁屏页；复用 Rust 预览/确认、操作前原值快照和写后读回。说明保留登录验证并提示共享设备隐私风险。来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L1710-L1725)。 |
| `WPFToggleGameMode` | 部分 | Kudu 游戏模式会改电源、服务、进程等更广范围，不等于上游两个 GameBar 用户值。 |
| `WPFToggleHideSettingsHome` | 部分 | 本地 `DisableSettingsHome` 写 HKLM `hide:home`；上游写 HKCU `show:home`，范围与方向均不同。 |
| `WPFToggleLoginBlur` | exact target/action | 已加入 Rust `EnableLoginBlur`，默认关闭；在 HKLM `SOFTWARE\Policies\Microsoft\Windows\System` 写 `DisableAcrylicBackgroundOnLogon=0`。应用前快照恢复原值/原缺失状态；预览显示计算机级权限要求，组织策略可能覆盖设置。 |
| `WPFToggleLongPaths` | exact target/action | 已加入默认关闭的 Rust `EnableLongPaths`，设置 HKLM `SYSTEM\CurrentControlSet\Control\FileSystem\LongPathsEnabled=1`，由应用前快照恢复真实原值或原缺失状态。该机器级操作经预览、确认及写后读回复核；需要管理员权限。只有声明 `longPathAware` 的应用才使用长路径，现有进程可能需重启。来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L1879-L1895)、[Microsoft 长路径文档](https://learn.microsoft.com/windows/win32/fileio/maximum-file-path-limitation)。 |
| `WPFToggleMouseAcceleration` | 部分 | 本地只提供关闭鼠标加速度；上游 toggle 提供启用态，操作方向不同。 |
| `WPFToggleNewOutlook` | 缺失 | 无专用 Rust 项；上游改动多项 Office 用户策略，须逐项确认目标范围及原值。 |
| `WPFToggleNumLock` | exact target/action | 已加入默认关闭的 Rust `EnableNumLockOnStartup`，把 HKU `.DEFAULT` 与 HKCU `Control Panel\Keyboard\InitialKeyboardIndicators` 都设为字符串 `2`，使用 Rust 操作前快照分别恢复这两个位置的真实原值；设置在下次启动时生效。来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L1576-L1600)。 |
| `WPFToggleS3Sleep` | 缺失 | 无专用 Rust 项；上游删除 `PlatformAoAcOverride`，恢复需保留键存在状态并先核对设备睡眠能力。 |
| `WPFToggleScrollbars` | exact target/action | 已加入 Rust `AlwaysShowScrollbars`，默认关闭；使用 HKCU `Control Panel\Accessibility\DynamicScrollbars=0`，撤销由应用前快照还原真实原值或原本不存在状态。 |
| `WPFToggleStandbyFix` | 部分 | 本地待机联网项写 HKLM AC/DC 值；上游写 HKCU AC 值，作用域和方向不一致。 |
| `WPFToggleStartMenuRecommendations` | 部分 | `DisableStartRecommended` 的用户范围、撤销键及上游 Spotlight 副作用不完全相同。 |
| `WPFToggleStickyKeys` | 部分 | `DisableStickyKeys` 使用的 Flags 值/撤销值与上游值不一致。 |
| `WPFToggleTaskbarAlignment` | 部分 | `TaskbarAlignLeft` 固定设左对齐并用删除式撤销；上游 toggle 直接切换 0/1。 |
| `WPFToggleTaskbarSearch` | 部分 | 本地可隐藏搜索或显示图标；本地撤销回到搜索框，和上游默认值不同。 |
| `WPFToggleTaskView` | 精确动作 | 本地隐藏/显示任务视图按钮的注册表端点与上游 0/1 一致。 |
| `WPFToggleVerboseLogon` | exact target/action | 已加入默认关闭的 Rust `EnableVerboseLogon`，设置 HKLM `SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System\VerboseStatus=1`；走应用前快照，恢复真实原值或原缺失状态。该机器级操作需要管理员权限，组织策略可能覆盖。来源：[WinUtil pinned config](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json)。 |
| `WPFTweaksActivity` | 部分 | Kudu 有活动历史/发布活动项，但 `EnableActivityFeed` 极性不同，且缺 `UploadUserActivities`。 |
| `WPFTweaksBlockAdobeNet` | 不纳入 | 上游依赖远端 hosts 清单、删除文件并改 ACL；撤销不保证恢复原始文件内容。 |
| `WPFTweaksBraveDebloat` | 部分 | 本地 `DisableBraveBloat` 只覆盖策略子集；撤销删除整个策略键，可能连带其他策略。 |
| `WPFTweaksConsumerFeatures` | 部分 | 本地 `DisableSuggestions` 覆盖建议应用等行为，但没有上游 `DisableWindowsConsumerFeatures` 策略。 |
| `WPFTweaksDeleteTempFiles` | 部分 | Kudu Temp 清理会保护较新的项目；不等于递归清空用户和系统 Temp，也不提供文件恢复。 |
| `WPFTweaksDisableBGapps` | 缺失 | 未找到 Rust 对应项。 |
| `WPFTweaksDisableBitLocker` | 部分 | Rust 只禁用自动设备加密；不解密已加密系统盘，不能视为上游 `Disable-BitLocker` 等价。 |
| `WPFTweaksDisableExplorerAutoDiscovery` | 缺失 | 未找到 Rust 对应项。 |
| `WPFTweaksDisableIPv6` | 缺失 | 未找到 Rust 对应项；修改会影响网络栈及依赖 IPv6 的应用。 |
| `WPFTweaksDisableNotifications` | 部分 | 本地 `DisableNotifications` 只改 Toast 开关，缺上游 Notification Center 策略。 |
| `WPFTweaksDisableWarningForUnsignedRdp` | 缺失 | 未找到 Rust 对应项；涉及远程桌面客户端安全警告。 |
| `WPFTweaksDiskCleanup` | 部分 | Rust 提供 Cleanmgr/DISM 组件清理；不含 `/ResetBase`，避免旧组件删除后无法卸载更新。 |
| `WPFTweaksDisplay` | 部分 | 本地 `DisableAnimations` 只覆盖动画设置，不覆盖上游其余显示项；撤销值也不同。 |
| `WPFTweaksEdgeDebloat` | 部分 | 本地 Edge policy 只覆盖子集，且 `HideFirstRunExperience` 极性与上游相反。 |
| `WPFTweaksEndTaskOnTaskbar` | 部分 | `EnableEndTask` 写入目标相同，但本地撤销写 0，上游恢复为删除值。 |
| `WPFTweaksHiber` | 缺失 | 未找到对应 `powercfg` 休眠/撤销操作；注册表快照不能覆盖该命令语义。 |
| `WPFTweaksIPv46` | 缺失 | 未找到 Rust 对应项；修改 IPv4/IPv6 优先级须按设备保存并恢复原值。 |
| `WPFTweaksLogiBlock` | 不纳入 | 上游清空安装目录后再加 ACL deny，撤销只移除 deny，无法恢复已删文件。 |
| `WPFTweaksRazerBlock` | 不纳入 | 上游清理 Razer 目录并修改全局驱动安装设置，撤销不恢复已删文件。 |
| `WPFTweaksRemoveEdge` | 部分 | Rust `ForceRemoveEdge` 要求强确认并创建还原点；没有与上游自动 Winget 重装等价的回滚。 |
| `WPFTweaksRemoveHomeAndGallery` | 部分 | 本地将 Home、Gallery 和 Explorer 默认位置拆成多个功能，另写 HKLM 导航项。 |
| `WPFTweaksRemoveOneDrive` | 部分 | 本地 WinGet 通用卸载可处理应用；缺少用户目录 ACL 保护、FileCoAuth/Explorer 处置、残留清理和重装闭环。 |
| `WPFTweaksReservedStorage` | 缺失 | 无对应 DISM 保留空间操作；上游还要求大型功能更新前重新启用。 |
| `WPFTweaksRestorePoint` | 部分 | 本地可在应用前创建还原点；不会像上游尝试启用系统保护或改变创建频率，保护关闭时会停止后续应用。 |
| `WPFTweaksRevertStartMenu` | 缺失 | 无该版本特定的 FeatureManagement 开关；开始菜单清理/替换布局不等价。 |
| `WPFTweaksRightClickMenu` | 部分 | `RevertContextMenu` 注册表目标基本相同；本地 Explorer 重启默认关闭，上游会停止 Explorer。 |
| `WPFTweaksSvcHostSplitting` | 缺失 | 无对应 Rust 项；上游按物理内存动态计算阈值，撤销又写固定值，不是静态对称切换。 |
| `WPFTweaksTeredo` | 缺失 | 无 `netsh`/Teredo 恢复映射；网络兼容性与默认状态需单独设计。 |
| `WPFTweaksUTC` | 缺失 | 无对应 Rust 项；影响双启动时间解释，需保存实测原值。 |
| `WPFTweaksWidget` | 部分 | 本地会移除 3 个包，上游移除 2 个；本地无等价包恢复闭环。 |
| `WPFTweaksWindowsAI` | 部分 | 本地分散控制 Recall、Click to Do、服务和 Notepad AI，不等于上游 AI 包移除组合，且无包恢复闭环。 |
| `WPFTweaksWPBT` | 缺失 | 无对应 Rust 项；设置会影响厂商启动时运行程序，需精确保留原值。 |

**固定 commit 的 68 个 ID 初筛汇总（2026-11-20 更新）：** 15 个目标/动作可匹配、35 个部分覆盖、14 个缺失、4 个按已批准边界不纳入。目标/动作匹配不等于 WinUtil preset 或逐项撤销工作流完全一致；Win11Debloat profile 的整份快照恢复和 UI 行为差异见上方执行语义说明。不得直接导入整个 preset。

**Preset 引用完整性（2026-11-07）：** 固定 `preset.json` 四个数组均无内部重复；Standard、Minimal、Advanced 的所有条目都能在 `tweaks.json` 找到。AppxDefault 的 18 个 `WPFAppx...` 条目不属于 `tweaks.json` 的键，已沿 pinned `appx.json` 映射为精确 PackageId，并加入 `scripts/thirdParty/win11Debloat/Config/Apps.json` 的 `WinUtil AppxDefault (18 apps)` 选择预设；18 个本地 ID 与固定来源映射完全一致。此预设只更新 profile 中的选择，移除流程会显示每项推荐等级和影响说明，并需单独勾选确认、输入 `REMOVE-WIN11-DEBLOAT-APP`；AppX 移除无自动重新安装回滚。预设会选中全部 18 项，其中 `Microsoft.GetHelp` 仍标记为 `unsafe`，Copilot、Bing Search、Start Experiences 和 Calculator 标记为 `optional`；本地风险级别不会被预设改写。

**WinUtil AppxDefault Rust 配置迁移（2026-11-07）：** 本地新加单独的 `Copilot (AppX)` 条目（AppId `Microsoft.Copilot`，目录默认不选、推荐级别为 optional），与另一个 WinGet `Microsoft Copilot`（ID `XP9CXNGPPJ97XX`）保持不同安装方法。新预设包含 18 个 pinned AppxDefault PackageId；点击仅替换本地选择集，不运行卸载，并会选中该 Copilot AppX 项。目录显示各应用推荐等级和影响说明，`Microsoft.GetHelp` 继续为 `unsafe`，另 3 个项目为 `optional`；AppX 移除沿用确认复选框和精确确认短语。没有自动恢复安装行为，也未做 Windows 实机验证。

**Rust 配置执行语义（2026-11-07）：** Win11Debloat Rust profile 的 `RegistryUndoKey` 目前只被解析、校验并作为资源存在性检查；`build_win11_debloat_registry_preview` 只为勾选为 true 的功能读取 `RegistryKey`，取消勾选不会自动生成单功能撤销动作。注册表写入通过“预览 → 手动备份 → 明确确认”，执行前再捕获实际受影响值，回滚依赖本机快照。因此，即使某 WinUtil ID 的目标键和值与现有 `.reg` 相同，也只能先判断为目标动作重叠；撤销/交互等价性仍要单独验证，不能把 WinUtil 的 `OriginalValue` 当成本机原值。

| WinUtil 功能面 | Rust 本地调用链证据 | 覆盖判断 |
|---|---|---|
| Tweaks、隐私及预设 | `runtimes/app-ui/src/app.rs`（`Page::AppPrivacy` 路由 L26222、页面函数 L19919）+ `runtimes/app-ui/src/kudu_privacy_shield_panel.rs`（`show` L309）+ `runtimes/app-core/src/kudu_privacy_shield.rs`（类别 L4、provider L795、操作 L892）+ `runtimes/app-platform-windows/src/kudu_privacy_shield.rs`；按 Telemetry、Ads、Search、Sync、Services、Tasks、AI、Browser 八类读取固定的注册表/计划任务/服务设置，并支持单项应用与回退 | **部分覆盖。** 有可恢复的本地单项设置和首轮 tweak ID 对照；AppxDefault 已映射为 Win11Debloat 应用选择预设。仍没有与 WinUtil `Standard/Minimal/Advanced` 一一对应的 preset schema/操作流程，也没有覆盖全部 tweak/fix 的来源语义、交互和恢复路径；“推荐服务”不是 WinUtil tweak preset 的等价物 |
| 性能监控 | `runtimes/app-ui/src/app.rs`（renderer L21249；路由 L26197）+ `runtimes/app-core/src/kudu_performance_monitor.rs`（provider L70）+ `runtimes/app-platform-windows/src/kudu_performance_monitor.rs` | **本地监控能力存在。** 读取 CPU/内存/磁盘/网络统计、进程、温度与磁盘健康；这是监测/诊断链，不证明覆盖 WinUtil 的全部 performance tweaks/fixes |
| 游戏模式 | `runtimes/app-ui/src/kudu_game_mode_panel.rs` + `runtimes/app-core/src/kudu_game_mode.rs`（选项 L25、`SystemPowerPlan` L49、provider L228）+ `runtimes/app-platform-windows/src/kudu_game_mode.rs` | **局部覆盖且使用场景不同。** 存在游戏时段服务/进程/内存/注册表/电源等选项及快照/撤销；不等于 WinUtil 全量系统 tweak 集，也不据此推断服务/电源默认值等价 |
| 电源计划 | `runtimes/app-core/src/kudu_game_mode.rs`（`SystemPowerPlan` L49、provider L228）及 Windows provider `runtimes/app-platform-windows/src/kudu_game_mode.rs` | **局部覆盖。** 游戏模式按自己的规则切换并保存原状态；未发现通用电源计划选择/管理入口，也未证明与 WinUtil 电源计划项或其预设值等价 |
| 服务管理 | `runtimes/app-ui/src/app.rs`（renderer L20046）+ `runtimes/app-core/src/kudu_service_manager.rs`（安全分类 L7、provider L123）+ `runtimes/app-platform-windows/src/kudu_service_manager.rs` | **有受限本地管理。** 扫描服务状态/启动类型/依赖，按安全目录分类、筛选及批量设置，保存恢复记录；不能代替 WinUtil 对各服务 tweak 的逐项来源映射或 preset |
| 启动与运行 | `runtimes/app-ui/src/app.rs`（renderer L20769）+ `runtimes/app-core/src/kudu_startup.rs`（provider L76）+ `runtimes/app-platform-windows/src/kudu_startup.rs` / `kudu_startup_actions.rs`，以及性能监控页 | **有本地盘点/操作入口。** 覆盖启动注册表、启动目录、计划任务及启动事件摘要；不表示 WinUtil 所有 startup tweak/fix 已逐项匹配 |
| 网络与 DNS | `runtimes/app-ui/src/app.rs`（网络页路由 L26117）+ `runtimes/app-ui/src/kudu_network_cleanup_panel.rs`（DNS 测量任务 L233）+ `runtimes/app-core/src/kudu_network_cleanup.rs`（DNS 数据 L33、provider L70–78）+ `runtimes/app-platform-windows/src/kudu_network_cleanup.rs`（TCP 探测 L294–341、网卡 DNS 枚举 L349–374）；游戏模式 DNS cache 动作见 `runtimes/app-core/src/kudu_game_mode.rs` L59 | **仅部分覆盖。** DNS 地址只读显示，TCP 探测不发送 DNS 查询、不改配置、不持久化，且只近似连接延迟。仍缺 DNS provider preset/切换、DHCP 恢复和加密 DNS 配置；网络写入/回退必须先独立审核。DNS cache flush 不等于 resolver provider 配置 |
| Windows Update/更新 | `runtimes/app-core/src/kudu_driver_manager.rs` 与 `runtimes/app-platform-windows/src/kudu_driver_manager.rs` 通过 WUA 处理驱动更新；`DisableDriverUpdates` 只控制常规质量更新中的驱动排除；WinGet/Chocolatey/Scoop/npm 页管理应用包。另有游戏模式的 `ServiceWuauserv` 可选项（`kudu_game_mode_panel.rs` L14、`kudu_game_mode.rs` L31、L78–90、Windows apply L186） | **通用系统更新管理未迁移。** 未找到通用 OS 更新检查、安装、暂停/恢复或策略选择工作流。游戏模式现有可选项能暂时停止/禁用 Windows Update 服务，默认不启用并由游戏模式记录/恢复；它是已存在的独立高影响操作，不等同更新管理，也不应被拿来替代上游 preset。新增完整 Windows Update 管理需单独审批；不会将禁用/延迟安全更新默认加入普通 tweak preset |
| 修复/Fixes | `runtimes/app-ui/src/app.rs`（renderer L21148）+ `runtimes/app-core/src/kudu_disk_repair.rs`（工具枚举 L5、provider L41）与 `runtimes/app-platform-windows/src/kudu_disk_repair.rs` 对 SFC/DISM/CHKDSK 提供显式运行、日志和结果；网络清理、Windows 版本/升级兼容另有独立流程 | **部分覆盖。** 当前能确认这几类固定修复入口；没有本地 WinUtil fix 源清单，不能证明其余 fixes 已移植。每个缺口须有准确修复对象、权限、影响说明、确认及恢复路径后再纳入 |
| 应用安装器/包管理 | Rust 软件管理页检查/更新已安装 WinGet、Chocolatey、Scoop、npm/Store 应用，具体范围按模式限定 | **不等价于 WinUtil 安装器。** 当前 UI 是应用管理/更新工作流，没有 WinUtil 软件选择目录或静默安装 catalog 的一一对应机制；不重复引入第二套安装商店 |

**差异状态归类：**

- **本地已有、但不等于 WinUtil 覆盖：** 隐私单项设置、服务管理、启动项盘点/管理、游戏模式和电源快照、性能监控、网络缓存清理、DNS 只读展示/连接测量、SFC/DISM/CHKDSK，以及 WUA 驱动更新。各项证据见表中相应 Rust 路由、契约和 provider 行号。
- **本地缺失：** WinUtil `Standard/Minimal/Advanced` tweak preset schema/流程、DNS provider 配置/切换和通用 Windows Update 管理；68 个 tweak ID 的首轮对照已量化为 15 个目标/动作可匹配、35 个部分覆盖、14 个缺失、4 个不纳入，但这些分类还不证明上游交互、安全与回滚完全一致。
- **明确排除：** 将上游管理员 PowerShell 启动器、远程下载执行脚本、PowerShell/XAML UI/运行时或第二套软件安装 catalog 直接带入 AntiDefender；Windows 安全更新禁用/延迟也不作为默认 tweak。项目既有边界、安装器差异和启动器排除说明分别见本文 L8–10、L98、L107。
- **需单独审批后纳入实现范围：** DNS provider 写入/切换及恢复、完整 OS 更新工作流、WinUtil 未映射或高影响 tweaks/fixes 的批量 preset 应用。AppxDefault 只提供已映射 AppX 包的本地选择预设，移除仍按现有安全确认执行，不能据此扩展其他批量变更。候选须先固定上游版本与逐项操作定义，再单独审查影响、权限、备份/撤销和交互确认；游戏模式中既有的 `ServiceWuauserv` 不扩张为这些能力。

现有来源说明记录 WinUtil 26.10.28（`a94bf5d`）发布与 MIT 许可，并引用 [Tweaks guide](https://github.com/ChrisTitusTech/winutil/blob/26.10.28/docs/src/content/docs/guides/tweaks.mdx)、[DNS provider 配置](https://github.com/ChrisTitusTech/winutil/blob/26.10.28/config/dns.json)。这些链接支持历史来源记录，但不能替代本地固定 snapshot 和逐条差异表。本工程不采用上游管理员 PowerShell 启动器或“一条远程 PowerShell 命令下载并执行”方式。

### Win11Debloat：本地 2026.08.24 快照与 2026.10.30 release 对照

本地快照来源路径为 `scripts/thirdParty/win11Debloat/Config/Features.json`、`Apps.json`、`DefaultSettings.json`；执行层核对文件为 `win11_debloat_catalog.rs`、`win11_debloat_apply.rs`、`win11_debloat_backup_store.rs`、`win11_debloat_restore.rs`、`win11_debloat_apps.rs`。上游同名配置位于 [Config](https://github.com/Raphire/Win11Debloat/tree/master/Config)。

本地数据资源为 `scripts/thirdParty/win11Debloat/Config/{Features.json,Apps.json,DefaultSettings.json}`；执行层由 Rust 解析目录、备份/恢复策略并调用受约束的 AppX/注册表/任务适配器。当前快照已经包含广泛应用目录、HP OEM 应用移除、遥测、Windows Update 自动重启/Delivery Optimization/设备伴随应用选项以及可撤销设置；Windows Update 的目录项不等于操作系统更新安装器。

本地 `scripts/thirdParty/win11Debloat/UpstreamSource.txt` 的 PowerShell 源码基线固定 2026.08.24 / `f431c56`；基础配置为 `Features.json` 1.0（103 项）和 `Apps.json` 1.1（141 个条目/142 个 ID）。Rust 配置另含来自 `5d88bfe` 的 Chrome AI feature、24 个 AppX 候选，以及依据该 release 合并 PR #870 接入的 `DisableDriverUpdates` feature。上游 [2026.10.30 release](https://github.com/Raphire/Win11Debloat/releases/) 还增加 Windows App 和额外 OEM 应用、Windows Update 驱动更新策略及工具自身 UI 语言/主题设置，并移除两个搜索开关。

- **已补入的独立功能：** `DisableChromeAI` 使用 2026.10.30 上游机器策略 `.reg` 数据，写入 `HKLM\SOFTWARE\Policies\Google\Chrome` 下 16 个 DWORD 值；目录明确默认关闭，沿用 Rust 注册表快照/恢复和写后复读路径。该策略适用于本机 Chrome 策略，可能显示“由组织管理”，不代表关闭 Google 账户服务或其他设备上的 AI 功能。
- **已接入的更新策略：** `DisableDriverUpdates` 是唯一默认关闭的 Win11Debloat driver-policy FeatureId，按上游 apply/undo 注册表值接入常规质量更新驱动排除；质量更新之外的安全、关键、功能更新和新设备驱动行为保持 Windows 原有语义。策略通过 Win11Debloat Rust 通用工作流进行状态读取、预览、本机备份、显式确认与撤销，且需要重启；WUA 驱动扫描读取同一注册表策略并在命中时跳过，安装入口与下载后提交前均复查并拒绝策略关闭或未知状态，不另存一份设置。**仍未覆盖：** 统一 Windows Update 暂停/恢复及 OS 更新安装策略管理。Windows 11 系统深色/浅色设置本地已有 `EnableDarkMode` 等具体目录项；上游“Win11Debloat 自身界面主题/语言选择”是工具 UI 偏好，本工程不将其当作 Windows 系统设置迁入。
- **已补入的 Windows App/OEM AppX 候选：** 依据 pinned 官方 [`Config/Apps.json`](https://github.com/Raphire/Win11Debloat/blob/5d88bfe9ef2be5a8a643166a6400eb78a30c46ec/Config/Apps.json)（`5d88bfe9ef2be5a8a643166a6400eb78a30c46ec`）及官方 [`en-US`](https://github.com/Raphire/Win11Debloat/blob/5d88bfe9ef2be5a8a643166a6400eb78a30c46ec/Config/Languages/en-US/Apps.json)、[`zh-CN`](https://github.com/Raphire/Win11Debloat/blob/5d88bfe9ef2be5a8a643166a6400eb78a30c46ec/Config/Languages/zh-CN/Apps.json) 应用名称映射，新增以下 24 个独立记录：`Microsoft.MicrosoftPCManager`、`MicrosoftCorporationII.Windows365`、`Microsoft.SurfaceHub`、`AD2F1837.OMENCommandCenter`、`AcerIncorporated.AcerCareCenterS`、`B9ECED6F.ASUSPCAssistant`、`B9ECED6F.Glidex`、`SAMSUNGELECTRONICSCoLtd.SamsungQuickShare`、`9426MICRO-STARINTERNATION.MSICenter`、`SAMSUNGELECTRONICSCO.LTD.PCGallery`、`SAMSUNGELECTRONICSCoLtd.SamsungFlux`、`SAMSUNGELECTRONICSCoLtd.SamsungNotes`、`B9ECED6F.ScreenPadMaster`、`SAMSUNGELECTRONICSCO.LTD.SamsungStudio`、`SAMSUNGELECTRONICSCO.LTD.SamsungScreenRecording`、`SAMSUNGELECTRONICSCO.LTD.Bixby`、`SAMSUNGELECTRONICSCO.LTD.SamsungWelcome`、`SAMSUNGELECTRONICSCO.LTD.SmartThingsWindows`、`SAMSUNGELECTRONICSCoLtd.MultiControl`、`SAMSUNGELECTRONICSCoLtd.SecondScreen`、`SAMSUNGELECTRONICSCO.LTD.PENUP`、`9426MICRO-STARINTERNATION.BusinessCenter`、`AcerIncorporated.AcerRegistration`、`E0469640.SmartAppearance`。其中官方英文/简中语言数据明确将 `MicrosoftCorporationII.Windows365` 显示为 Windows App；其余条目均来自官方 AppId 数据及 OEM 语言映射。它们使用精确 AppX package name（不是 PackageFamilyName 猜测），每项单独呈现，`SelectedByDefault=false`、`Recommendation=optional`、`RemovalMethod=Appx`。`Microsoft.MicrosoftPCManager` 以独立 opt-in 记录加入，不扩展已有 Microsoft PC Manager 默认选择，也不改变旧配置中的 alias 完整性。
- **本轮目录计数与保留项：** 本地原目录 141 个记录/142 个展平 ID；上游 2026.10.30 目录 162 个记录/164 个展平 ID；两方共有 140 IDs，上游新增 24 IDs、本地独有 `Microsoft.News` 与 `EclipseManager` 2 IDs。为避免无关删除和配置兼容变化，两个本地独有项保留；合并结果是 165 个记录/166 个 ID。未猜测或补入上游 pinned catalog 和语言映射都没有提供的其他 OEM 包名。
- **安全匹配与确认：** `runtimes/app-ui/src/app.rs` 的 Win11Debloat 面板逐项呈现选择、AppId、说明及移除范围；用户勾选所选清单确认框并输入精确短语 `REMOVE-WIN11-DEBLOAT-APP` 后才发起移除。AppX provider 在执行前要求所选 ID 精确出现在冻结目录中；CurrentUser 按 `Package.Name` 不区分大小写精确相等匹配，AllUsers 同样精确匹配，并仅按 `PackageName` 的 `AppId + '_'` 边界或精确 DisplayName 匹配预配包。AppX 上限由 141 调整为实际全目录 166 个 ID，支持 UI 全选；独立 WinGet provider 上限保持 141。OEM 设备设置、性能、屏幕/摄像头、电话互联和云电脑客户端均标为 optional/default-off，描述对应的设备依赖或功能损失；移除不可通过注册表备份恢复。
- **已覆盖机制，格式等价未验证：** Rust 有最近使用配置、注册表状态快照/恢复、分类配置 JSON 导入导出；需要对照上游数据 schema、app-removal scope 和恢复失败行为，机制存在不表示可互换其文件。
- **上游搜索开关移除：** 2026.10.30 release 移除了 `DisableSearchHistory` / `DisableSearchHighlights`；本地当前 `Features.json` 目录也未包含这两项，因此没有确认到仍暴露的对应旧 UI 项。
- **安全边界：** AppX 移除保持目录白名单与确认流程；不迁入可能影响硬件更新支持的驱动更新策略，除非完成策略级备份、回退和确认设计。

### Kudu：扫描、隔离、恢复与清理

Kudu Cloud 本地密钥设置由 `app-platform-windows/src/kudu_config.rs` 通过 Electron safeStorage 格式加密，并在 GUI/CLI 成功输出中脱敏。Rust CLI 的密钥写入现要求非交互式 `config set cloud.apiKey --stdin`，拒绝终端交互输入及通过进程命令行参数传递明文；不读取或上传密钥。外部依赖 argv 写入的脚本需调整，仓库内未发现此类调用。

上游应用清理规则入口为 [rules](https://github.com/AdventDevInc/kudu/tree/main/rules)；本地对应扫描文件为 `runtimes/app-core/src/malware_scan_core.rs`、`runtimes/app-integration/src/kudu_malware_scan.rs`，隔离文件为 `runtimes/app-core/src/malware_actions.rs` 与 `runtimes/app-platform-windows/src/malware_actions.rs`。YARA 规则与云端更新语义需单独按扫描器行为核对，不能由清理规则目录推定。

**POSIX Kudu 定时系统扫描（2026-11-19）：** macOS/Linux 统一 Automation 页现在读取并保存共享 Kudu 计划，只呈现 `cleaner:system` 任务；计划只在应用运行期间生效。Darwin/Linux 扫描规则编译自仓库已有的 `scripts/kudu/upstream/rules/{darwin,linux}/system.json`，本次未改动规则文件或导入新的上游源码。上游仓库为 [AdventDevInc/kudu](https://github.com/AdventDevInc/kudu)，`scripts/kudu/SourceManifest.json` 保留 v3.8.0 / `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9` 来源，许可证为 MIT，现有许可证副本继续保留；此 slice 的本地修改限于 Rust store、clock/runtime、scanner、history store、runner 与统一 UI。POSIX runner 忽略已保存计划的 `auto_apply`，跳过其它遗留任务并报告 partial；扫描历史只写类别和数量。需要提升权限的规则会跳过，Linux 托管 `journal-vacuum` 保持 unsupported，DST 缺失时刻跳过、重复时刻选择较早 UTC 时间。扫描深度、条目数、项目数及运行时有上限；扫描仅提供候选，runner 不调用删除接口。扫描使用路径级元数据检查而非 descriptor-relative 遍历，存在并发文件系统变化与检查竞态的可能；后续任何自动清理实现都需重新处理该边界。锁定离线 macOS `cargo check -p app-unified` 通过；未运行测试、实际调度/扫描、GUI 或 Linux 目标构建，因此不代表运行时或跨平台验收，也不改变 Kudu 全覆盖仍为 partial 的判断。

截至 2026-11-05，上游 GitHub Release 最新为 v3.12.0（2026-11-02，`0748de31bd4e97bf198f14e281cda5403e8e3e3f`），而 `scripts/kudu/SourceManifest.json` 固定在 v3.8.0 / `f7fbe86`（2026-10-16）。v3.11.0 增加 Antigravity、Hugging Face、LM Studio、Ollama、Insomnia 清理规则；v3.12.0 又增加 CapCut、DaVinci Resolve、Adobe logs、Camera Raw 规则，并增加 Figma Linux 规则。**截至 2026-11-06，本地 Windows `kudu-app-cleaner-win32.json` 已补齐 v3.11/v3.12 新增的 Windows 规则，清单共 152 个 ID；Ollama 仅匹配固定日志文件名，日志规则设年龄门槛，可重建缓存明确标为可选。Figma Linux 项不适用于本平台，未移植。** v3.12.0 还新增遇到占用项时提示用户关闭浏览器/阻塞应用的交互；AntiDefender 已在 Kudu 系统清理的明确 sharing/lock violation 失败路径接入 Restart Manager，对单个已确认普通文件候选进行只读进程查询并展示进程名/PID，建议用户手动关闭后重扫，不结束进程、不自动安排重启删除。目录、重解析点、其他错误与查询失败均保留原有清理错误；真实 Windows 锁定文件行为尚未验证。[上游版本与变更](https://github.com/AdventDevInc/kudu/releases/)。另外，固定 Kudu `malware-scanner.ipc.ts` 文件与 v3.12.0 tag 同路径文件在换行归一后完全相同（SHA-256 `B267E793A20B6692E79C0201D450614489AB26BE970AF63DF727348B548589C9`）；主扫描器的 PE/LNK、Hosts、Registry/计划任务检测因此可按同一源码语义迁移。但其他源码、平台 API 和发行行为仍未全量比对。本工程的安全链路以 Rust scanner 与 quarantine provider 为主，但 Kudu 扫描完整性尚未达到完整迁移：

| 上游职责 | 本地链路 | 判定 |
|---|---|---|
| 文件安全扫描和 YARA 规则 | `app-core/src/malware_scan_core.rs` 负责类别、结果归一与风险策略；`app-integration/src/kudu_malware_scan.rs` 从用户数据目录读取/更新 Kudu YARA 缓存、运行 YARA-X，并执行有界脚本、PE/LNK、Hosts、固定 Run/RunOnce 注册表与 Tasks XML 检查；`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 固定为 `false` | **部分覆盖。** Kudu 缓存已有显式手动更新、SHA-256 校验、YARA-X 编译、缓存切换和回退；校验哈希不证明发布者身份。脚本内容启发式检查 10 种固定扩展名，保留“至少两个指示器、base64 PE 例外”阈值并从 ≤5 MiB snapshot 分析，结果摘要绑定扫描字节。Phase 3 PE/LNK 现只分析信任级别为 none 的受限普通文件 snapshot：PE 复用 19 个导入 API、4-import 锚点与打包/熵/W+X 阈值，结构偏移和节范围作 checked arithmetic；有效 Authenticode 签名仅在 WinVerifyTrust 对同一锁定 snapshot 句柄验证且前后 SHA/身份一致时抑制命中，使用本地缓存对整条链执行撤销检查且不联网；撤销相关 HRESULT（包括已撤销与无法完成检查）、链状态不完整或缓存缺失均归 Unknown，保留 PE heuristic finding 并标 Partial；SHA/身份复核失败、畸形或超限输入不命中并标 Partial。LNK 只检查固定 76 字节/`0x4c` 头与静态命令指示器，不执行内容或记录原始命令。超限、快照/身份/摘要复核失败都会使总结果 partial。Phase 5 Hosts 检查使用 `GetSystemWindowsDirectoryW` 定位系统目录，仅产生独立只读 advisory。Phase 6 仅只读枚举四个固定 HKCU/HKLM Run/RunOnce 键，沿用已审核启发式并跳过已有可信安装路径；位置只显示固定 hive/key ID，详情不含值名称、完整路径或命令。访问拒绝、字符串格式异常或扫描上限会使 Persistence 为 Partial，不进入隔离/允许列表，也不计入文件命中数。Tasks XML 从 GetSystemWindowsDirectoryW 固定定位，显式沿用上游 Microsoft/MicrosoftEdge 子目录排除；拒绝重解析点，限制 1 MiB/文件、32 MiB 累计、每文件 20,000 个 XML 元素/64 层嵌套、Command 16 KiB/Arguments 32 KiB、10,000 个目录条目、深度 3 与 30 秒。编码、XML、身份复核和访问错误均标 Partial；只输出序号 ID、固定位置与通用原因，不输出任务名、路径或命令。Kudu 上游在 Windows 明确跳过 Phase 7 原生 AV；Rust 同样跳过，并说明 Defender 状态未经检查。这项不计为迁移缺口，也不证明 Defender 实时保护已开启。计划任务 XML 已有固定目录只读 advisory 切片；YARA 扫描算法、规则来源真实性与 v3.8 后扫描语义也仍未完成等价审查。
| 隔离、恢复和允许列表 | `app-core/src/malware_actions.rs` 定义动作契约；`app-platform-windows/src/malware_actions.rs` 校验扫描根目录、快照/摘要、隔离清单、目标路径和恢复覆盖风险 | **核心隔离/恢复已覆盖。** 恢复须选定真实隔离项并校验目标；不把 advisory 命中静默升级为删除。
| 系统/应用缓存清理 | 多个 `kudu_*` core、Windows provider 与面板分别负责缓存、回收站、磁盘维护、软件残留、重复/大文件和清理预览；应用清理清单由 `kudu-app-cleaner-win32.json` 驱动 | **Windows app 规则已同步到 Kudu v3.12.0。** 本地 152 个 ID/路径与固定上游 Windows `apps.json` 对齐；新增候选包括应用缓存/日志/崩溃转储与可选重建缓存。Ollama 只保留固定日志名白名单；Linux-only Figma 不移植。其他 Kudu 系统清理/YARA 行为仍是独立差异，不能据此声称整个 Kudu 完整覆盖。
| Windows ARM64 与 UI 本地化 | 当前 Rust 构建目标为项目配置的 Windows GNU 目标；GUI 语言/资源由本项目维护 | **产品平台/维护成本决策。** 本轮没有增加 ARM64 构建或导入 Kudu Electron 本地化框架。

**持久化扫描迁移前置审查（2026-11-06）：** Windows `Run`/`RunOnce` 和计划任务发现属于非文件 advisory，不能放入文件 `MalwareThreat` 并进入隔离/允许列表账本。共享 advisory 模型现已加入；Hosts、注册表 Run/RunOnce 与 Tasks XML 使用此独立结果通道。文件 finding 的选择、全选、隔离和加白现要求有效 64 位十六进制 `scan_sha256`。UI 中无摘要 finding 不可选择或处置。注册表扫描仅枚举四个固定键，值名称与命令不进入结果；读取异常/权限拒绝/超限会标为 Partial。Tasks XML 固定定位 `System32\Tasks`，只返回序号 ID、固定位置及通用原因，不输出任务名、路径或命令；访问、身份、编码/XML 解析异常或上限会标 Partial。Persistence 仅在四个固定注册表键和有界 Tasks XML 遍历均完整时标为 Done，否则保持 Partial。advisory 不计入文件扫描数，也不自动禁用、删除、隔离或加白。Run/RunOnce 与 Tasks XML 共用最多 256 条 Persistence advisory 输出上限，截断时标 Partial。

**已由源码确认的恶意软件扫描差异：** 固定 Kudu v3.8.0 上游 `scripts/kudu/upstream/src/main/ipc/malware-scanner.ipc.ts` 的 Phase 4 在 `analyzeScriptContent` 中检查 `.ps1`、`.bat`、`.cmd`、`.vbs`、`.vbe`、`.wsh`、`.wsf`、`.js`、`.jse`、`.hta` 内容；命中阈值是至少两个固定指示器，base64 PE 标记单独足够，结果名/来源/严重级别分别为 `Heuristic.Suspicious.Script`、`heuristic`、`high`。Rust `runtimes/app-integration/src/kudu_malware_scan.rs` 已实现该指示器集合和阈值，但受限于 5 MiB 快照、拒绝重解析点、复核扫描字节 SHA-256 并将该摘要绑定威胁授权；超限、快照/身份/摘要异常、发现阶段不完整或总扫描时间耗尽会使 `Scripts` 状态为 `Partial` 并令总结果 partial。不可读项不静默跳过。Phase 3 现只分析信任级别为 none 的 PE/LNK 普通文件 snapshot（上限 50 MiB），PE 复用 app-core 的固定 API/阈值；DOS/PE/节表及 raw section 边界使用 checked arithmetic，不完整或超 64 节时跳过命中并标 Partial。`WinVerifyTrust` 使用同一锁定 snapshot 句柄，对整条链执行撤销检查并限定本地缓存、不联网，前后复核 SHA/文件身份；只有链可信且确认未撤销才抑制 PE 命中；撤销相关 HRESULT（包括已撤销与无法完成检查）、链状态不完整或缓存缺失均归 Unknown、保留 finding 并标 Partial，SHA/身份复核失败则不产生命中并标 Partial。LNK 依固定头和上游命令指示器作纯文本匹配，finding 只保存脱敏指示器，不执行文件/命令、不记录原始命令行。Phase 5 Hosts 重定向与固定上游的域名/目标精确匹配语义一致，现作为独立 `SystemIntegrity` advisory 扫描由 `GetSystemWindowsDirectoryW` 定位的系统 Hosts 文件。Phase 6 的四个 HKCU/HKLM Run/RunOnce 键现以 Registry API 只读枚举，按上游可信路径跳过、临时路径、编码 PowerShell、脚本 LOLBin、隐藏目录及合法点目录例外规则检测；结果仅含固定位置标签、脱敏 ID 与通用原因，不含值名称、完整路径或命令。访问拒绝、畸形字符串和大小/数量/输出上限令 Persistence 保持 Partial。计划任务 XML 现有独立只读扫描 advisory，但仍不能据此认为 Kudu 扫描等价；对应的 Hosts、启动项和计划任务页面是独立业务流程。`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 继续保持 `false`；YARA 扫描算法、规则来源真实性与 v3.8 后扫描语义也仍需单独迁移或验收。

Kudu 的安全说明指出其清理行为具备文件移除风险；清理项依赖规则和用户确认。因此差异项需区分“规则覆盖不足”和“Rust 引擎缺失”，不能直接引入上游二进制/GUI。被占用项提示是人工关闭建议，不应在未确认时终止应用；若后续迁移，必须只在清理命中已被系统锁定时展示，不自动关闭进程。[来源](https://github.com/AdventDevInc/kudu)。

### DriverStoreExplorer/RAPR：驱动包操作

官方 README 列出驱动列表管理、导出选中/全部驱动，以及添加/安装和清理旧包等操作。[来源](https://github.com/lostindark/DriverStoreExplorer)。本地 provider 的逐项结果：

| RAPR 能力 | 本地 provider 方法 | 结论 |
|---|---|---|
| 列出、筛选已安装驱动 | `scan_packages_internal`、`read_active_driver_names`、`read_oem_folder_map`；`kudu_driver_manager_panel.rs` 库存视图 | Provider/UI 已实现第三方包库存、搜索、筛选、排序与虚拟滚动；绑定及大小分别保留未知态。优先解析 `pnputil /enum-drivers /format xml`，结构模式失败时回退到现代/旧式文本并显式标注；文本包名记录与解析结果不一致或无法区分空库存时返回错误。XML 路径只在本机 Windows 11 预览版做了命令格式核验，其他 Windows 版本和语言仍待验证。
| 更新检查与安装 | `scan_updates_internal`、`install_updates`、trait `scan_updates`/`apply` | 现有路径使用 Windows Update 驱动，未见独立“从任意 INF 安装”工作流；Android USB INF 安装属于另一个已批准的 Android 阶段。
| 备份/导出与恢复 | `export_driver`、`list_rollback_backups`、`restore_exported_driver` | 已有删除前回滚副本和受限恢复；新增用户主动导出所选/全部现存第三方包，重新枚举核对 OEM INF 身份，使用固定 PnPUtil `/export-driver` 并新建不覆盖的目标目录。任意 INF 安装仍未实现。
| 删除指定驱动和清理旧包 | `clean_packages_internal`/`clean_packages`，UI 选择待清理包；安装更新时按策略清理已替代项 | 有按明确包名清理路径；不支持 `/force` 或盲删当前设备正在使用的包。

RAPR 的“强制删除正在使用的驱动”不纳入。Windows 官方 PnPUtil 提供显式 INF `/add-driver ... /install`、导出及删除参数；文档指出 `/force` 可在使用中删除包，因此本地实现不得开启该参数。[Microsoft PnPUtil syntax](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/pnputil-command-syntax)。

### WindowsActivation PowerShell 模块退役（2026-11-17）

- Rust `app-platform-windows` 原生读取 Software Licensing WMI；`app-core` 约束许可通道和组织确认；`app-integration` 对激活进程输出作产品密钥字段脱敏；Rust GUI/CLI 只允许固定系统 `cscript.exe` + `slmgr.vbs /ato`，且需要显式确认。产品密钥不读取、不保存、不展示。
- 全仓调用检索表明旧 `scripts/modules/WindowsActivation.psm1` 仅由其专属 `scripts/WindowsActivation.Tests.ps1` 加载；没有产品或发行路径引用。现已删除这两个 PowerShell 文件以及专用上游 `Check-Activation-Status-WMI.ps1`，保留 CAS MIT 和 CLIC MIT 许可证文本与来源/提交/哈希记录。`SourceManifest.json` 标记该源为历史退役实现。
- Rust 单元源码已覆盖许可状态分类、显式组织确认、WMI 枚举边界、状态原因码和密钥样式输出脱敏。macOS 主机的锁定 Cargo 检查不会编译 Windows WMI/API 分支；本次未运行测试、Windows 构建、实际状态查询或 `/ato`。
- 根目录 `Sha256Sums.txt` 已删除该模块的哈希项，并清除此前已不存在的 12 个 C#/PowerShell 文件旧条目；检查后所有剩余清单路径均存在。

Task 4/5 本轮完成驱动和 Windows 集成的关键 Rust 调用链复核。WinUtil Task 5 的本地能力映射已按上表补充入口及 Rust 源码行号；但本地没有 WinUtil 固定源码/配置快照、来源 manifest 或逐文件 SHA，无法完成所记录 26.10.28 / `a94bf5d` 的上游条目逐项差异审计。版本依据是本表历史核对记录（本表 L13、L23、L107），不是本轮在线复核；上游 Tweaks 与 DNS 文件链接见 L107。Win11Debloat 新增 AppX ID 已逐项核对并纳入独立默认关闭目录；本地配置导入/导出与上游 schema 的兼容性、WinUtil 全部 tweaks/fixes，以及 Kudu 从 v3.8.0 到 v3.12.0 的完整逐项等价仍未审完。不得将本轮静态审计描述为全量功能对等，也不把字符串未命中单独作为“缺失”证据。

## Android 连接相关的 Windows 功能

Android 清理属于独立子项目，不与 Windows 系统驱动管理混为一项。上游 [android-ad-cleaner](https://github.com/rddmwmddr/android-ad-cleaner) 为 MIT；Android Platform-Tools 使用 [官方版本说明](https://developer.android.com/tools/releases/platform-tools)，Google 手机 USB 驱动使用 [官方说明](https://developer.android.com/studio/run/win-usb)，非 Google 设备引导到相应 OEM 官方驱动。详情见《安卓清理全功能移植与 Windows 功能整合需求》和《Android 清理全功能 Rust 移植实施计划》。

## 许可证与安全筛选

- WinUtil、Win11Debloat、Kudu 均为 MIT；若复制任何实质代码/数据，必须在来源和许可证清单保留版权与许可通知。优先根据功能规格以 Rust 重写，避免混入 PowerShell UI/运行时。
- DriverStoreExplorer/RAPR 为 GPL-2.0；本工程只借鉴其用户可见功能与风险说明，不复制代码或二进制。
- Windows 激活不采用 GitHub 第三方激活工具；授权状态以 Windows 自身接口为准。组织批量/KMS 激活只有用户确认设备由组织合法管理时才开放 /ato。
- 驱动安装优先使用官方来源、签名验证和显式包选择；不得绕过 Windows 驱动签名检查。
- 所有高影响系统操作保留预览、确认、操作日志、错误状态与可用恢复路径。

## 盘点限制

本表来自源码静态阅读和截至 2026-11-06 的 GitHub/官方文档检索。未运行候选工具、未执行 Windows 系统更改、未连接设备、未进行构建或测试。页面存在只能证明本地有对应模块，不能单独证明与上游功能完全等价。

## Rust 发行运行时范围（2026-11-06）

- Finalizer 通过 `BuildDefenderExe.ps1 -MainOnly` 生成 Rust GUI/CLI，再调用 `antidefender-cli.exe -Mode PrepareReleaseAssets` 更新并校验 ClamAV/YARA-X runtime、规则和病毒库。此 CLI 操作会修改本地运行时/病毒库，未在本次执行。
- 发行 runtime 允许列表为 `clamAv`、`winget`、`yaraX` 和可选 `myFonts`。保留 `configs/`（排除仅用于构建的 `.cargo/`）、Win11Debloat 的三份 Rust 配置 JSON、C Cleaner Plus 的 10 个 Rust 规则 JSON、应用资产及必要产品/运行时许可证。
- 旧 C# Engine/launcher/bootstrap、MaterialSkin、捆绑 PowerShell 7、旧 PowerShell 脚本和源代码不进入发行包。当前 Rust GUI/CLI 运行调用链未发现 PowerShell 子进程；Delivery Optimization 缓存清理已改为 Windows 磁盘清理 COM 处理器。Rust 源码中保留的 PowerShell 字符串属于检测/拒绝规则、兼容性测试、注释或发行清单元数据；维护者构建 wrapper 和旧维护脚本仍是独立入口。仓库本地 `runtimes/powershell` 由发行 allowlist 排除。AppX、Windows Update Agent、DNS、GPU 和磁盘相关已迁移项由 Rust/Windows API 执行。PowerShell 属于操作系统组件，不作为发行 runtime。
- PowerShell AST 解析和静态文件/必需项检查通过。没有运行 BuildDefenderExe、CLI 资源准备、ValidateOnly、ZIP、Rust workspace 检查、测试或 Windows 实机；发行内容及真实运行行为仍待后续授权验收。

## 网络整理页 DNS 只读诊断与连接测量（2026-11-06）

- Rust Windows provider 通过 `GetAdaptersAddresses(AF_UNSPEC)` 枚举网卡的 IPv4/IPv6 DNS 地址，页面按网卡展示；该查询只读，不提供 DNS 服务商预设、切换或恢复，也不修改任何网络设置。
- 用户手动点击后，Rust Windows provider 依次对 Google `8.8.8.8:53` 与 Cloudflare `1.1.1.1:53` 建立 TCP 连接并立即关闭，每端超时 1.5 秒。只测建连时间，不发送 DNS 查询数据；结果仅在页面内存中显示，既不自动选择服务商，也不保存或改动网卡设置。该请求会访问固定公共端点，未点击时不发起探测。
- 该能力只迁入 WinUtil “Fastest”功能中的测量部分。WinUtil 还会把较快的服务商应用到 IPv4/IPv6；本工程没有接入该写操作，也未迁入默认/DHCP恢复、过滤型服务商或 DoH 设置。
- 后续 UI 整理项：面板 `is_busy()` 的 API 注释仍只写扫描/清理，未提到 DNS 测量；重新扫描网络数据时也未清空上一轮 DNS 计时结果，可能留下过期显示。本次按范围只记录，未改代码。
- DNS 查询失败、数据超过 1 MiB、网卡超过 256 个、单网卡 DNS 地址超过 32 个、地址结构截断或地址类型未知时，整份 DNS 摘要按失败处理并显示警告；原有 DNS/ARP/Wi-Fi/网络历史扫描仍继续。IPv6 非零 scope ID 纳入显示，避免链路本地地址丢失网卡范围。
- 本次新增连接测量经静态源码审查；未实际连接这两个公共端点，未在真实 Windows 网络接口上观察 DNS 配置，也未运行测试、Cargo 构建或 GUI。当前环境的 `rustup`/`rustfmt` 命令不可用，未能执行 formatter 检查；这些检查不能替代 Windows 网络与 UI 行为验证。

## 2026-11-18 软件更新 CLI 入口清理

`scripts/UpdateChocolateyPackages.ps1` 和 `scripts/UpdateInstalledSoftware.ps1` 及其归档 PowerShell 实现已删除；仓库中没有产品、构建或发行代码调用这些入口。直接运行 `antidefender-cli.exe -Mode=UpdateSoftware`，并指定 `-Engine=WinGet`、`-Engine=Chocolatey` 或 `-Engine=StoreOnly`；需要 `-Apply -ConfirmationPhrase UPDATE-SOFTWARE` 才执行更新，可选 `-LogPath`，Chocolatey 模式可传 `-ChocolateyPath`。Rust 更新器继续负责 Store 预检及仅 Store 回退，不会由旧 PowerShell 实现启动。
