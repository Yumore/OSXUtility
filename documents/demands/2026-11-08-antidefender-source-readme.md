# 2026-11-18 AntiDefender 原工程说明与 Rust 迁移状态

来源：迁入前的 `~/workspace/Library/AntiDefender/README.md`。本文记录该来源的功能说明，并随 Rust 迁移同步修订当前实现状态。

---

# AntiDefender

AntiDefender 的桌面主程序和维护 CLI 使用 Rust。旧 PowerShell 维护引擎及其界面依赖保留在源码树供迁移追溯；Rust GUI/CLI 与正式发行流程不调用或打包它们。部分 Windows 适配仍调用操作系统自带的 Windows PowerShell 5.1；该系统组件不随应用打包。

产品入口是 `AntiDefender.exe` 和 `antidefender-cli.exe`。Rust 主界面的清理与升级操作会先展示确认。不要移动 `Program Files` 或注册表安装的软件；工具会把这些软件列为人工卸载后重装的建议项。

`scripts/BuildDefenderExe.ps1` 无参数调用与 `-MainOnly` 都通过 Rust 发行编排器构建并部署根目录的 Rust GUI `AntiDefender.exe`、`antidefender-cli.exe` 和 SHA-256 清单；`-MainOnly` 保留为兼容别名。可选的 `-LauncherOutputPath` 仅允许指向项目 `outputs/` 内的文件，构建后额外复制 GUI；该参数不能与 `-MainOnly` 同时使用。此构建入口不准备发行资源或生成 ZIP。发行入口 `scripts/release/FinalizeAntiDefenderRelease.ps1` 也转交给 Rust 编排器；Rust CLI 准备 ClamAV/YARA-X 规则和病毒库，并生成按版本保存的 ZIP 与 SHA-256 文件。发行包不包含旧 C# 引擎、MaterialSkin 或捆绑 PowerShell 7。Rust workspace 清单位于工程根目录，crate 源码位于 `runtimes/app-*/`；应用图标位于 `assets/`，配置位于 `configs/`，ClamAV 活动病毒库位于 `databases/clamAv/current/`，ReversingLabs YARA 规则位于 `databases/yaraX/`，临时构建产物（含 Cargo 的 `outputs/cargo-target/`）位于 `outputs/`，发行 ZIP 与 SHA-256 sidecar 按版本保存在 `releases/`，日志和报告按日期保存在 `reports/YYYYMMDD/`。下载归档与解压暂存位于 `downloads/`；Rust/MinGW 构建工具链位于 `runtimes/toolchains/`。病毒库与第三方运行库保存在本机且不纳入 Git；Rust crate 源码仍纳入 Git。ClamAV 的原生病毒引擎仍使用官方 Windows x64 组件；YARA-X 使用应用内嵌 Rust crate。旧 PowerShell 参考模块和本机 YARA-X CLI 暂未清理。发行程序目前未签名。

在本机 PowerShell 7 中运行以下命令构建 Rust 主程序和 CLI：

```powershell
.\scripts\BuildDefenderExe.ps1
# 兼容旧调用：行为与无参数调用相同
.\scripts\BuildDefenderExe.ps1 -MainOnly
```

## Rust 主程序构建

Rust 主程序和配套 CLI 可单独使用工程本地 Rust 工具链构建：

本机需要 Rust/Cargo、项目本地 MinGW-w64 工具链和 PowerShell 7 构建脚本宿主；PowerShell 7 不作为应用运行库打包。Rust 工具链位于 `runtimes/toolchains/`，目标、链接器和 `outputs/cargo-target/` 产物目录配置位于 `configs/.cargo/config.toml`。

```powershell
.\scripts\BuildRust.ps1 -Action Release
```

Kudu、WindowsClear 和 C Cleaner Plus 的独立 GUI 已由 Rust 页面承接并从构建、启动与发行流程退役。上游源码仍保存在 `scripts/<组件>/upstream/` 供移植核对；正式发行包只带必要许可证和来源说明，不包含这些源码或独立 GUI 程序。

## 操作日志

Rust 主程序、维护 CLI 和每日计划任务都会把操作日志写入工程根目录的 `reports/YYYYMMDD/`。每次运行使用独立的 `run-<RunId>.log`；单段达到 10 MiB 后按序号轮转。启动时清理超过 30 天的日志；目录总量超过 1 GiB 时，按最旧文件清理到 800 MiB。主程序事件只由主程序写入一次。

日志按步骤记录模式、更新器/外部工具调用、耗时、退出码和结果；本工具枚举或处理的文件会逐项记录完整路径。外部扫描器只会记录其实际输出的文件名，例如 MpCmdRun.exe 未报告单个扫描文件时，日志只记录扫描目标和统计结果。日志不记录确认短语或认证信息。启动时若日志目录不可写，任务会失败；运行期间发生磁盘写入错误时，业务继续，主程序或命令行会报告日志不完整，最终任务状态也会标记为 Partial。

日志时间格式为 `yyyy年MM月dd日 HH:mm:ss.fff`，日志行不显示 `[run=...]` 和 `[mode=...]` 字段。

## 主界面工具

- 主界面程序为工程根目录的 `AntiDefender.exe`，Rust CLI 为同目录的 `antidefender-cli.exe`；新计划任务名为 `AntiDefenderAutoUpdate`。源码树中的旧 PowerShell 引擎不进入应用发行包。
- 主界面底部“引擎更新”会更新并校验 ClamAV 官方运行时、ClamAV 病毒库、ReversingLabs YARA 规则库和 Windows Defender 安全智能；YARA-X Rust 引擎随 AntiDefender 更新，状态检查不会下载独立 `yr.exe`。菜单不显示 AntiDefender 自动更新计划任务状态，已有计划任务仍按原计划执行。Dism++ 已从 AntiDefender 的菜单、引擎更新和发布运行时中移除；Windows 自带的 DISM 命令仍用于其他系统维护功能。
- 系统清理、磁盘、隐私、卸载、迁移和计划任务功能使用 AntiDefender 自有 Rust 页面。Kudu、WindowsClear 和 C Cleaner Plus 的独立窗口已退役；选定功能由 Rust 页面实现。Win11Debloat 使用随包固定配置和 Rust 页面；Windows AppX 与可选功能适配使用 Rust Windows API 和系统 DISM。当前 Rust 应用 crate 中未发现直接启动 Windows PowerShell 的调用；旧 PowerShell 维护/构建脚本仍保留在源码仓库，另按迁移计划处理。应用仍不能完整移除其他用户已注册的 AppX 包，此类限制会报告为失败。
- “软件更新”先由用户选择 WinGet 或 Chocolatey。运行开始时检查当前用户的 Microsoft Store 注册状态；若 Store 包仍在设备上但未注册到当前用户，则尝试按微软支持的方式重新注册。随后先升级所选引擎管理的软件，再调用 Microsoft Store CLI 更新 Store 应用；CLI 不存在或不支持更新命令时，改用工具随包的 App Installer/WinGet 组件及 `msstore` 源。若设备上完全没有 Store 包或 Store 被策略禁用，会记录原因并继续所选引擎，不会尝试微软不支持的静默安装。Chocolatey 使用本机已安装的官方 CLI，只升级已由 Chocolatey 管理的软件包；若未安装，界面提供官方安装说明，不会自动安装 CLI。
- “更新Hosts”位于“结束当前任务”前，使用内置解析器校验 Hosts 条目。可选 Licoy、maxiaof 或自定义 HTTPS 来源；下载后先展示完整映射和冲突，点击“应用”才备份并更新系统 Hosts，取消不写入。备份位于 `runtimes/backups/hosts/`，诊断记录位于 `reports/YYYYMMDD/`。
- 软件搬家先让用户选择非系统固定盘，再扫描并逐项给出建议目录；扫描不会自动创建目录或移动程序。
- 旧隔离数据迁入 `runtimes/quarantine/`，运行日志统一保存在 `reports/YYYYMMDD/`。

## 旧版 PowerShell 维护脚本（源码保留，不随 Rust 发行包提供）

以下命令仅用于迁移追溯和本地旧脚本兼容核对；当前产品功能请使用 Rust GUI 或 CLI。它们不代表发行包包含 PowerShell 维护引擎。

`scripts/InvokeDefenderMaintenance.ps1` 现在只保留旧参数入口并转发到仓库根目录已构建的 `antidefender-cli.exe`；使用前需要先构建 CLI。原 PowerShell 维护实现已归档到 `runtimes/backups/legacy/scripts/`。`-SkipSignatureUpdate` 可用于 Rust CLI 支持该选项的扫描/定义更新模式；`CombinedScan` 的 `LocalScan` 模式会拒绝定义更新选项。

`scripts/release/AntiDefenderEngineRelease.ps1` 也保留兼容入口，将原有维护模式和参数转发到 Rust CLI；原 PowerShell 实现已归档至 `runtimes/backups/legacy/scripts/release/`。

Defender 引擎检查直接运行 `antidefender-cli.exe defender engine-check`。Rust 诊断按原顺序检查 Defender 平台目录、Program Files、Program Files (x86) 和 PATH，并读取 MpCmdRun 文件版本；扫描器执行时只从原有系统目录解析 MpCmdRun，不会执行 PATH 中的同名程序。完成替代与调用点审计后，活动 PowerShell 转发入口及归档实现均已删除。

### Defender 扫描（旧版 `-Mode Scan`）

扫描模式需要管理员权限，会先更新安全智能，再启动扫描。MpCmdRun 命令与选项依据 [Microsoft Defender 防病毒命令行参数](https://learn.microsoft.com/zh-cn/defender-endpoint/command-line-arguments-microsoft-defender-antivirus) 实现。

```powershell
# 默认快速扫描（先更新签名再扫描）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan

# 已有签名由管理员确认时，跳过本次扫描前的 Defender 签名更新
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -SkipSignatureUpdate

# 完全扫描
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -ScanLevel Full

# 自定义扫描：扫描指定文件或目录
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -ScanLevel Custom -CustomPath "C:\Users\me\Downloads"

# 自定义扫描 + 启动扇区扫描 + 检测后不执行清理
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -ScanLevel Custom -CustomPath "D:\Data" -BootSectorScan -DisableRemediation

# 限制 CPU 占用、设置扫描超时天数、返回实际 HRESULT
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -ScanLevel Full -CpuThrottling 30 -TimeoutDays 2 -ReturnHR

# 取消正在进行的快速/完全扫描
.\scripts\InvokeDefenderMaintenance.ps1 -Mode Scan -CancelScan
```

扫描参数：

| 参数 | 说明 |
| --- | --- |
| `-ScanLevel Default\|Quick\|Full\|Custom` | 对应 MpCmdRun `-ScanType 0\|1\|2\|3` |
| `-CustomPath` | 自定义扫描目标（仅 `Custom`） |
| `-BootSectorScan` | 启用启动扇区扫描（仅 `Custom`） |
| `-DisableRemediation` | 检测后不执行清理（仅 `Custom`） |
| `-CpuThrottling <1-100>` | 最大 CPU 使用率百分比 |
| `-TimeoutDays <1-30>` | 扫描超时天数（完全扫描默认 7，其余默认 1） |
| `-ReturnHR` | 返回扫描命令的实际 HRESULT 而非 0/2 |
| `-SignatureUpdateSource Default\|UNC\|MMPC` | 签名更新来源 |
| `-UncPath` | 与 `-SignatureUpdateSource UNC` 配合，指定 UNC 共享路径 |
| `-CancelScan` | 取消活动扫描 |

## Defender 管理命令（`-Mode DefenderManage`）

一次执行一条文档化的 MpCmdRun 命令。全部命令需要管理员权限。只读命令只写报告；会修改 Defender 状态的命令必须带 `-Apply -ConfirmationPhrase "DEFENDER-MANAGE"`。

```powershell
# 只读：验证文件/目录是否被排除
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand CheckExclusion -TargetPath "C:\Users\me\Downloads\app.exe"

# 只读：验证云保护 (MAPS) 连接
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand ValidateMapsConnection

# 只读：检查文件信任状态
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand TrustCheck -TargetPath "C:\Windows\System32\notepad.exe"

# 只读：列出动态安全智能 / 自定义 ASR 规则 / ECS 连接 / 隔离项 / OSCA 状态
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand ListDynamicSignatures
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand ListCustomAsr
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand DisplayEcsConnection
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand ListQuarantine
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand Osca

# 写入：收集诊断日志（可选 -DlpTrace 与 -SupportLogLocation）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand CollectDiagnostics -Apply -ConfirmationPhrase "DEFENDER-MANAGE"

# 写入：按威胁名还原隔离项（-RestoreAll 还原全部同名项）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand RestoreQuarantine -ThreatName "Trojan:Win32/Example" -Apply -ConfirmationPhrase "DEFENDER-MANAGE"

# 写入：按隔离文件路径还原隔离项
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand RestoreQuarantine -TargetPath "C:\...\quarantined.exe" -Apply -ConfirmationPhrase "DEFENDER-MANAGE"

# 写入：还原签名定义（-DefinitionAction All|DynamicSignatures|Engine）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand RemoveDefinitions -DefinitionAction All -Apply -ConfirmationPhrase "DEFENDER-MANAGE"

# 写入：重新启用 Defender
.\scripts\InvokeDefenderMaintenance.ps1 -Mode DefenderManage -DefenderCommand EnableAntivirus -Apply -ConfirmationPhrase "DEFENDER-MANAGE"
```

只读命令：`CheckExclusion`、`ValidateMapsConnection`、`TrustCheck`、`ListDynamicSignatures`、`ListCustomAsr`、`DisplayEcsConnection`、`ListQuarantine`、`Osca`。

写入命令（需要 `-Apply -ConfirmationPhrase "DEFENDER-MANAGE"`）：`CollectDiagnostics`、`RestoreQuarantine`、`RemoveDefinitions`、`EnableAntivirus`。

> 高级回滚类命令（如 `-RevertPlatform`、`-ResetPlatform`、`-RevertEdr`、`-AddDynamicSignature`、`-RemoveDynamicSignature`、`-RegisterWmiSchema`、`-Trace`、`-HeapSnapshotConfig`、`-DeviceControl`、`-CaptureNetworkTrace`）风险较高，本工具暂不封装，请直接按官方文档在提升的命令提示符中执行 MpCmdRun。

## ClamAV 扫描（`-Mode ClamScan`）

移植自 [BaguetteAV](https://github.com/baguette168/BaguetteAV)，把其基于 libclamav 的扫描能力改写为对 `clamscan.exe` / `clamdscan.exe`（ClamAV 引擎，GPL v2）命令行工具的封装。全盘扫描对应 BaguetteAV 的 `C:\Users` 递归扫描。

**运行依赖**：ClamAV 官方 稳定版 Windows x64 预编译包位于 `runtimes/clamAv/`，并保留许可证；对应源码归档位于 `downloads/`。联合查杀和每日更新会先从 ClamAV 官方 GitHub Releases 比较官方最新稳定二进制版本，按官方 SHA-256 digest 校验后切换运行时，再更新签名库；二进制更新失败会停止联合查杀。活动病毒签名数据库位于 `databases/clamAv/current/`，运行时自动生成 `FreshClam.conf`。

首次使用需要网络连接并下载官方签名数据库，之后沿用软件目录下的本机数据库。

```powershell
# 全盘扫描（递归扫描 C:\Users，对应 BaguetteAV 的“全盘扫描”）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode ClamScan

# 自定义扫描指定目录
.\scripts\InvokeDefenderMaintenance.ps1 -Mode ClamScan -CustomPath "D:\Downloads"

# 等价写法（显式声明自定义扫描）
.\scripts\InvokeDefenderMaintenance.ps1 -Mode ClamScan -ScanLevel Custom -CustomPath "D:\Downloads"
```

扫描结果按 ClamAV 退出码归类：`0` 无威胁（Success）、`1` 发现威胁（Partial）、其他为错误（Partial/Failure），并解析出病毒库签名数、扫描文件数与威胁明细。

## YARA-X 规则扫描

Windows 联合查杀会在 Windows Defender 和 ClamAV 后运行 YARA-X。YARA-X 引擎由应用内嵌的 `yara-x` Rust crate 提供，扫描和规则编译通过 Rust worker 执行；发行包不再包含独立 `yr.exe`。规则来自 ReversingLabs 官方 YARA 规则库（MIT License），更新以 Git 提交 SHA 固定版本，下载后先用当前 crate 编译，成功后才切换活动规则库；更新失败时沿用上一份有效版本。

Security 中的独立 ReversingLabs YARA-X 页面支持 Windows、macOS 和 Linux：Windows 默认扫描 `C:\Users`，POSIX 默认扫描当前用户目录，也可选择自定义路径。macOS 打包会在源工程存在有效活动规则库时，只复制活动版本、清单和 MIT 许可证到 `Contents/Resources/databases/yaraX/`。Linux 运行时须能从可执行文件的父目录找到 `databases/yaraX/`。POSIX 扫描会核对引擎版本、规则清单、许可证及编译文件 SHA-256，并限制单文件大小、扫描文件/目录数量、匹配数量、单文件扫描时间和总时长；符号链接会跳过并使结果标记为不完整。规则命中只供复核，不自动删除或隔离文件。ReversingLabs 规则的 POSIX 在线更新与 Linux 安装包资源集成仍未迁移。

Kudu 恶意软件扫描使用另一套云端 YARA bundle，不与 ReversingLabs 数据库混用。POSIX 现在提供手动规则更新和 YARA-X 签名扫描，按 Darwin/Linux 文件名标记过滤 bundle；SHA-256 和编译成功后安全切换活动缓存，并保留上一有效缓存。SHA-256 检查内容完整性，不代表发布者签名。扫描命中复用 POSIX 文件摘要授权、隔离和允许名单流程。该扫描仍只覆盖目前 Kudu POSIX provider 配置的 Downloads、Desktop、Documents，Kudu 其余上游扫描阶段仍未全部迁移。

## Rootkit 检测（`-Mode RootkitDetect`）

移植自 BaguetteAV `RootkitDetector.cpp` 的 5 项检测逻辑：

1. **隐藏进程**：交叉比对 .NET/Toolhelp32 与 WMI 两套进程枚举，找出只出现在一侧的 PID（带二次核对以降低误报）。
2. **可疑服务**：服务二进制路径位于 `\temp\` 或 `\appdata\local\temp`。
3. **可疑启动项**：Run / RunOnce 启动项值包含 `\temp\`、`\appdata\local\temp` 或 `.tmp`。
4. **Hosts 劫持**：安全类域名（如 microsoft.com、avast.com 等）被解析到非本机地址。
5. **可疑驱动**：运行中的驱动名称含 `hide`、`hook`、`stealth`、`rootkit`。

```powershell
.\scripts\InvokeDefenderMaintenance.ps1 -Mode RootkitDetect
```

检测为只读，不修改任何内容；发现可疑项时状态为 `Partial`，否则为 `Success`。

## 许可与致谢

- **BaguetteAV**：本项目 `ClamAVScan`、`RootkitDetect` 模块移植自 [baguette168/BaguetteAV](https://github.com/baguette168/BaguetteAV)（MIT License）。
- **ClamAV**：随包提供的官方 1.4.6 LTS Windows x64 引擎使用 GPL v2；随发布文件保留官方许可证、第三方许可证和对应 1.4.6 源码归档。病毒签名数据库由 FreshClam 从 ClamAV 官方 CDN 下载，不随应用发布。
- **YARA-X**：应用内嵌 Rust crate 按其 BSD 3-Clause 许可证保留随包许可文件；独立 Windows CLI 不进入发行包。
- **ReversingLabs YARA Rules**：规则源仓库使用 MIT License；本工具随规则库保留其 LICENSE 文件、上游仓库地址和固定提交 SHA。

# AntiDefender
