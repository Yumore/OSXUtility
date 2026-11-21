# 2026-11-21 Rust 跨平台整合记录

- 2026-11-19 Batch 32：将 Machunt 可选的最近 12 小时 macOS unified-log triage 接入原生 Rust 与 Material UI。查询固定参数、默认关闭，30 秒超时、1 MiB 排空式 stdout 上限、最多 40 行及每行 512 字符；部分结果有显式提示，匹配行只在当前报告内，自动化历史仅存摘要。锁定离线 macOS `app-unified` host Cargo check、定向格式检查、本地化静态检查、差异检查和 planning 校验通过。未运行测试、macOS 实际查询或 GUI。旧 Machunt 脚本保留，整体 Rust 迁移仍未完成。

- 2026-11-18 Cleaner Plus 计划预设/日志数据目录：计划预设与 app-cli 生成的定时清理日志改为使用所选 Cleaner Plus 数据目录；预设首次迁入时优先保留旧 Rust 固定目录数据，再补旧 Python 定位目录数据。目录切换会按源修改时间迁移日志副本，限制为 100,000 个扫描项、20,000 个有效日志、单文件 64 MiB、总量 2 GiB；超限时保留当前选择与旧源。旧 Rust 固定目录和旧 Python `scheduled_logs` 仍只读展示。预设迁移沿用普通文件/重解析路径检查与 4 MiB 上限，已有目标优先。定向格式和差异检查通过；带 stub 平台函数的临时 host harness 对相关非 Windows 模块路径类型检查通过。未获得 Windows 目标编译，未运行测试或真实计划任务/日志操作。
- 2026-11-18 Cleaner Plus 软链接历史数据目录迁移：软链接历史和中断迁移日志改为跟随 Rust Cleaner Plus 数据目录。首次访问及切换配置目录时，从旧 Python 定位目录复制缺失的普通文件；分别限制为 1 MiB 和 4 MiB，目标已有文件优先且保留旧源。定向 rustfmt、差异检查及带 stub 重解析检查器的临时 host harness 通过（后者仅覆盖数据目录/locator 模块的非 Windows 路径）。macOS 完整 `app-platform-windows` crate 检查被 Windows-only API/条件编译路径阻断，未形成 Windows 目标编译验证；未运行测试或文件操作。
- 2026-11-18 Cleaner Plus 文件管理器启动诊断迁移：统一清理页的路径菜单在 Finder、Explorer 或 `xdg-open` 无法启动时，向共享 Activity 会话日志记录固定、限量的通用诊断；页面继续显示原始错误以便当前操作排查。仅识别进程启动失败，不把路径前置检查或不支持平台误记为启动故障。锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 与 `git diff --check` 通过；`rustfmt --check` 在本文件另两处未修改代码上报告既有格式差异。未运行测试、GUI 或实际文件管理器操作；旧 Python 主程序其它页面和日志仍待审计。

- 旧 Cleaner Plus 定时清理日志现由统一 Rust 面板从已知旧配置目录只读发现并预览；不迁动、不删除源日志，按修改时间排序并最多显示 200 条，单条预览仍限制为 2 MiB 普通文件。标签显示 Rust 或旧配置目录路径，区分同名文件。`rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；当前主机没有 Windows Rust 标准库，Windows provider、真实历史目录和 UI 未验证；未运行测试。
- Windows Rust Release GUI 构建入口已由 `app-ui` 切换到 `app-unified`，部署文件仍命名为 `AntiDefender.exe`；统一版窗口标题按目标平台显示 `AntiDefender` 或 `OSXUtility`，Windows 构建通过 MinGW `windres` 嵌入 AntiDefender 图标。旧 `app-ui` 暂留作迁移对照，不再参与正式 Release GUI 构建。macOS 锁定离线 `cargo check -p app-unified` 与 Release 构建（含 Finder 扩展）通过，生成的主程序为 15 MiB；`app-cli` host 检查被已有 `app-platform-windows` Windows-only 条件代码错误阻断。macOS 本机不具备 Windows Rust target，Windows Release 构建和运行未验证。
- 统一源码归并：Kudu 引擎偏好模型移入 `app-core`；Kudu 计划任务运行器的唯一源码移入 `app-unified`，旧 `app-ui` 仅按路径复用该文件。`app-unified` 不再通过源码路径依赖 `app-ui`。定向格式检查、`git diff --check` 和离线 macOS `cargo check -p app-unified` 通过；Windows 计划任务提供器及旧 UI crate 未作 Windows 目标编译。

- 从本机 AntiDefender 工作树迁入五个 Rust crate、Cargo 锁文件、配置、图标、许可证、脚本、需求文档与 Win11Debloat 运行资源；逐目录 `diff -qr` 确认五个 crate 与来源一致。本机下载、病毒库、已编译程序、发行包和运行报告也已在根目录保留。
- 新增 `app-unified` 共用 egui 入口。编译目标决定平台适配分支，运行时探测可选工具；应用列表与单文件 ClamAV 扫描在后台线程执行。
- macOS 主机 `cargo check -p app-unified --locked` 与 `cargo build -p app-unified --locked` 均通过。编译器仅提示上游依赖 `block 0.1.6` 未来版本兼容警告。
- 未构建 Windows/Linux 目标，未运行 GUI、ClamAV、安装包或系统修改操作。原 SwiftUI 工程未变更；完整功能迁移继续按需求文档推进。
- 后续文件迁移：合并原工程 `scripts`、`licenses` 和 `documents`，逐文件核对 2309 个非 Finder 元数据文件，缺失或内容差异均为 0；源 README 归档于需求文档。根目录已经包含用户迁入的数据库、下载、发行包、报告及 Windows 可执行文件。对比后移除本会话创建的重复 `rust/` 副本，统一使用根目录 Cargo 工作区；根目录 `cargo build -p app-unified --locked` 通过。原目录的 `.git` 和 `.DS_Store` 属于仓库/Finder 元数据，未复制；原 `.gitignore` 的生成物规则已合入本工程。大型本地运行/发行材料保留在工作区并从新仓库的 Git 跟踪中排除。
- 自动化规则与操作历史迁移：新增 Material Automation 页，跨平台内存阈值/持续时间告警、24 小时内存与进程历史、持久化告警和操作记录；监控采样随 5 秒自动刷新在 app 运行期间持续执行。ClamAV 扫描、进程结束、Windows/Linux/macOS 启动项操作及大文件/重复项/空目录移入废纸篓现在写入用户历史。macOS 手动/自动 purge 需确认且默认关闭，使用系统授权并仅在成功后启动 5 分钟冷却；Windows/Linux 不提供 purge。`cargo fmt -p app-unified`、`git diff --check`、`cargo build --locked --offline -p app-unified -j 6` 通过，构建未新增警告。未运行测试、系统修改或 GUI；Windows/Linux 构建与运行仍待验证。紧急 swap 条件使用 `sysinfo` swap 使用量增长率近似，未达到原 Swift 系统指标的采集精度。
- ClamAV 隔离迁移：命中项需要位于本次扫描目标内、普通文件、非符号链接且通过大小与 SHA-256 限额，用户确认后复扫该文件并确认仍是同一病毒名，再次核对指纹后移入系统废纸篓；成功后移除当前命中并记录动作。`cargo fmt -p app-unified`、`git diff --check` 及 macOS 离线开发版构建通过；未运行感染样本、废纸篓操作、测试或 UI，Windows/Linux 行为未验证。
- TwinClams 社区签名迁移：新增按文件和响应流设上限的 HTTPS 下载，校验 UTF-8 与 LDB/HDB 结构，使用 ClamAV 验证暂存目录后原子激活到用户目录中的版本库；扫描显式加载全部检测到的官方目录及最新有效社区目录，更新和扫描互斥并写入自动化历史。沿用既有 BSD 2-Clause 署名和许可证；macOS 离线开发版构建通过，未连接网络下载、安装规则、运行 ClamAV 验证、测试或 UI，Windows/Linux 真实行为待验收。
- macOS Library 残留扫描迁移：检查 12 类用户数据目录及 Group Containers，根据应用 bundle ID 排除当前安装的软件；Group Containers 仅当所有已识别应用 Team ID 完整可读且目标 Team ID 未安装时列出。限制 30 秒、200,000 个子项和 1,000 个候选；跳过隐藏项、符号链接和应用包。逐项确认后再次校验路径、当前安装清单、顶层修改时间和子树体积，再使用系统废纸篓并写入自动化历史。macOS 离线开发版构建通过，未运行扫描、废纸篓操作、测试或 UI；精确 App Group entitlement 所有权、卸载联动和缓存规则仍待迁移。
- ClamAV 计划扫描迁移：安全页新增关闭/每日/每周设置及持久化目标路径；应用运行期间到期后才启动，并等待其他 ClamAV 扫描、签名更新和隔离操作结束。完成、失败或异常退出会更新时间并写入操作历史，避免重复重试。此项只覆盖 ClamAV，不代表 BeagleX 复合安全计划调度；应用关闭期间无后台任务。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过，构建保留依赖 `block v0.1.6` 的 future-incompatibility 警告；未运行计划扫描、测试或 UI。
- BeagleX 路径标记检查迁移：将原 21 组恶意软件家族路径字符串规则接入 macOS Security 页，只读检查当前用户 LaunchAgents、系统 LaunchAgents/LaunchDaemons、`/tmp` 和 Downloads；扫描循环设置 10 秒限时、50,000 个条目、5 层深度和 500 条结果上限，跳过隐藏项、符号链接和应用包目录。命中标作可能特征而非感染证明，不提供自动隔离。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过；未实际运行扫描、测试或 UI，BeagleX 其他扫描器与综合流程待迁移。
- Hosts 托管区块完整性迁移：Hosts 页可检查 `/etc/hosts` 中 GitHub 托管区块的唯一性、顺序及 SHA-256 指纹；首次优先沿用旧 Swift app preference，Rust Hosts 更新成功后将基线以 0600 临时文件原子替换写入用户配置目录，随后自动复查并记录操作历史。macOS/Linux 状态分别放入 Application Support 与 XDG 配置目录。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过，保留依赖 `block v0.1.6` 的 future-incompatibility 警告；未读取或修改真实 Hosts 文件、测试或 UI，Windows 检查与三平台变更实测待验收。
- BeagleX 进程可见性交叉检查迁移：macOS Security 页比较 `proc_listallpids` 与 `/bin/ps -A -o pid=` 三次快照，仅记录持续三次一致的 PID 差异并显示可读取的进程路径；设 250,000 PID 与 200 条结果上限。此检查只读，差异是复核信号。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线开发版构建通过，保留依赖 `block v0.1.6` 的 future-incompatibility 警告；未实际运行扫描、测试或 UI，跨平台构建和进程竞态未验收。
- BeagleX 网络进程签名审计迁移：macOS Security 页枚举已建立 TCP 连接的进程并核验非系统路径的代码签名；未签名、无法验证或超时项只作为人工复核信号，不自动结束或隔离。设置 30 秒总限时、3 秒单命令限时、每个输出流 2 MiB 上限、100 次签名检查与 100 条结果上限；跳过/截断情况可见，并记录操作历史。`cargo fmt -p app-unified`、`git diff --check`、macOS release 构建及 `.app` 打包和本机签名校验通过；许可证收集提示 35 个依赖缺少许可证文件，包只供本地预览。未实际运行扫描、测试或 UI；BeagleX 综合调度及权限/Machunt 审计仍待迁移。
- BeagleX 敏感权限审计迁移：macOS Security 页只读查询当前用户 TCC 数据库，兼容 `auth_value` 与旧版 `allowed` 授权列，对五类敏感权限聚合后仅检查持有至少两类的应用。Spotlight 定位应用并通过 `codesign -v` 复核；无法读取数据库时提示 Full Disk Access/schema 问题，未签名或未定位的应用只显示为复核项。使用 3 秒子进程超时、30 秒扫描限时、2 MiB 输出上限、512 字符诊断文本上限、500 个应用和 200 条结果上限，与其他安全操作互斥并记录历史。`cargo fmt -p app-unified`、`git diff --check`、macOS release 构建及 `.app` 打包和本机签名校验通过，最新包为 `dist/OSXUtility-Unified-Release-2026-11-08-v6.app`；35 个依赖缺少许可证文件，包仅供本地预览。未读取 TCC 数据库、运行审计、测试或 UI，Machunt 和综合调度仍未迁移。
- Machunt v2.0.0 Rust 接线：Material Security 页调用 [mobinert/machunt](https://github.com/mobinert/machunt) 原样保留的 MIT Bash 扫描器资源，JSON/脱敏/app-integration 模式关闭 Apple Events、持久基线、桌面副本和提权；在私有临时目录中运行，设 180 秒进程组超时和 2 MiB JSON 上限。解析旧集成支持的服务、启动项、进程、Hosts/DNS、驱动告警，显示 300 条上限、未提权说明和其他未显示模块数量；打包脚本一并放入 Machunt 原脚本及许可证。本机核对脚本和许可与源文件逐字节相同。`cargo fmt -p app-unified`、`git diff --check`、macOS release 构建、`.app` 打包和签名校验通过，最新包为 `dist/OSXUtility-Unified-Release-2026-11-08-v7.app`；35 个 Cargo 依赖缺少许可证文件，包仅供本地预览。未实际运行扫描、测试或 UI；Machunt 仍作为 MIT 第三方脚本资源，BeagleX 综合调度及 Windows Defender 操作待迁移。
- BeagleX 启动项签名审计迁移（v9 初版）：Material Security 页只读核对已启用 LaunchAgents/LaunchDaemons 的可执行字段、目标文件和 `codesign -v` 签名；不启停或移除项目。无法解析的 plist 不误报为缺少可执行入口。签名工作阶段设 30 秒预算、每次签名 3 秒、最多 100 个签名检查和 200 条发现；当时的清单继承启动管理器 20,000 项/64 MiB 上限。随后综合审计批次为该检查接入专用 500 plist/16 MiB/30 秒清单和 3 秒 plutil 限时。v9 包路径与本机签名校验记录保留在该批次产物说明；未运行审计、测试或 UI。
- BeagleX 综合安全审计与计划：新增独立 Rust 编排，将 ClamAV 多路径只读扫描、受限 BeagleX 启动项/网络进程/权限/路径标记/进程可见性检查、Hosts 完整性和 MIT Machunt 汇总到分区结果；部分检查失败、Machunt 未映射模块或命中列表触顶时显示覆盖缺口，不报告无条件干净。结果按严重度排序，汇总最多 1,000 条、UI 显示最多 300 条。启动项清单最多 500 个 plist 候选、16 MiB 和 30 秒，单次 plutil 最多 3 秒；代码签名最多 100 项、每次3秒、最多 200 条发现和 100 条警告。新增独立关闭/每日/每周计划和运行历史，首次加载时导入旧 macOS UserDefaults；ClamAV 与 BeagleX 计划互不覆盖，均只在应用运行期间执行。ClamAV 多目标进程限时 10 分钟、每流输出 2 MiB；15 分钟预算到期后不启动后续检查，已开始检查按自身限时结束。复核时收紧启动项警告总量上限，并确保 plutil 的输入/输出线程在命令退出后均回收。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check`、release 构建及 v13 `.app` plist/签名校验通过。35 个依赖缺少本地许可证文件，该包仅供本地预览。未运行安全扫描、测试或 UI。
- Windows Defender 操作迁移：统一 Material Security 页调用仓库现有 Defender 扫描和管理 provider，提供默认/快速/完整/自定义扫描、扫描选项、更新签名、取消扫描和 12 类 MpCmdRun 管理命令；具有系统影响的命令需要勾选授权并输入确认短语，命令及扫描结果写入自动化历史。后台输出在 UI 最多显示 12,000 字符，与其他安全操作互斥。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 与 release 构建通过，`.app` Info.plist 和本机签名校验通过，最新包为 `dist/OSXUtility-Unified-Release-2026-11-08-v14.app`。35 个依赖缺少许可证文件，包仅供本地预览。Windows 目标构建、MpCmdRun、管理员授权和界面未验证，没有执行 Defender 操作或测试。
- Windows YARA-X 安全页迁移：统一 Material Security 页接入已有 YARA-X Rust 扫描和维护 provider，可扫描当前用户目录或自定义路径、取消扫描、检查内置引擎及更新 ReversingLabs 规则。规则来源为 [ReversingLabs/reversinglabs-yara-rules](https://github.com/reversinglabs/reversinglabs-yara-rules)，上游 `develop` 提交 SHA 被写入版本清单；复用 provider 的 HTTPS 下载、固定 worker、归档/编译产物哈希、MIT 许可及引擎版本校验，版本目录验证成功后再切换活动规则指针；命中只供复核，不自动处置。provider 最多保留 500 条匹配，UI 最多显示 300 条并写入自动化历史，YARA-X 与其它安全操作互斥。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check`、release 构建、`.app` plist 与本机签名验证通过，最新包为 `dist/OSXUtility-Unified-Release-2026-11-08-v16.app`。35 个依赖缺少本地许可证文件，该包仅供本地预览。Windows 构建、网络规则更新、真实扫描及 UI 未验收；没有执行扫描、更新或测试。
- Windows 全量安全定义更新：Security 页复用 `WindowsDefinitionUpdater` 的顺序流程，展示 ClamAV 运行时、YARA-X 引擎/规则、ClamAV 数据库和 Defender 签名各步骤，允许仅跳过 Defender 步骤、选择签名来源及取消当前更新；按 provider 契约，仅 ClamAV 运行时更新失败会停止序列，其余组件失败会保留逐项结果并继续。更新前检查管理员权限，后台运行、结果记入自动化历史，并与其它扫描/维护任务互斥。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 和 release 构建通过，最新 `.app` 为 v18，Info.plist 与本机签名校验通过。打包提示 35 个依赖缺少本地许可证文件，包仅限本地预览。Windows 编译、管理员拒绝路径、联网更新和 GUI 未验证，没有执行更新或测试。

- Windows 联合安全扫描迁移：统一 Material Security 页接入已有 CombinedScanner，按 Defender、ClamAV、YARA-X 顺序运行勾选引擎，显示就绪检查进度、未就绪跳过原因、定义更新各步骤和引擎结果，并提供取消；支持本地定义或先更新再扫描、Defender 扫描级别、自定义路径与高级参数。统一安全操作锁阻止与 Defender/YARA-X/定义更新并发，结束结果记入自动化历史。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 与 release 构建通过，v21 `.app` 的 Info.plist 和本机签名校验通过。打包提示 35 个依赖缺少本地许可证文件，包仅限本地预览。Windows 目标构建、管理员权限路径、引擎扫描和 GUI 未验证，没有执行扫描、更新或测试。
- Windows Rootkit 启发式审计迁移：统一 Material Security 页复用现有 `run_rootkit_detection` 与 `WindowsRootkitAudit`，只读核对进程枚举差异、服务/启动项路径、Hosts 和运行中驱动名；按检查项显示可用性、扫描数量、错误及发现，最多展示 500 条，结束写入自动化历史并与其它安全操作互斥。界面说明结果仅为启发式复核信号，且 provider 没有进度/取消接口，WMI 查询可能耗时。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 与 release 构建通过，v22 `.app` 的 Info.plist 和本机签名验证通过；35 个依赖缺少许可证文件，包仅限本地预览。仅安装 macOS Rust 目标，Windows 编译和实际 WMI/UI 未验证；没有运行审计或测试。
- Windows 引擎偏好与就绪状态迁移：Security 页复用已有 `engineDefaults.scan` 和 `engineDefaults.software` 配置，提供自动/指定扫描与软件更新引擎设置，异步保存并在失败时回滚；联合扫描和 Windows 软件更新扫描分别按保存值预选引擎，仍可逐次调整。手动刷新会逐项检查 Defender、ClamAV、YARA-X 就绪状态，并只读检查 WinGet、Chocolatey、Scoop、npm 可用性和待更新数量，不执行安装/更新；结果刷新与安全操作互斥。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 与 release 构建通过，v23 `.app` Info.plist 和本机签名校验通过；打包提示 35 个依赖缺少本地许可证文件，包仅供本地预览。Windows 目标和设置持久化/各 provider 运行未验收，没有执行更新或测试。

- Windows 多管理器软件更新迁移：Packages 页复用 `WindowsKuduSoftwareUpdater`，根据保存的默认设置检查 WinGet、Chocolatey、Scoop、npm（自动模式检查全部），展示各管理器可用性、过期数量及已安装/待更新软件。单项更新沿用逐项确认，并校验来源白名单和包 ID 后调用 provider；扫描仅读取状态，更新需用户确认。包扫描/更新和偏好保存/就绪检查互斥，双方在运行时禁用对应控件并显示等待状态。`cargo fmt -p app-unified`、`git diff --check`、macOS 离线 `cargo check` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过；生成 `dist/OSXUtility-Unified-Release-2026-11-08-v25.app`，最终包 Info.plist 和严格签名校验通过，二进制为 x86_64 Mach-O。打包提示 35 个依赖缺少本地许可证文件，包仅供本机预览。当前仅安装 macOS Rust target，Windows 目标构建、实际扫描/更新和 UI 未验证；没有执行包操作或测试。
- Windows 软件卸载功能迁移：新增 Windows 专用 Material 导航页，复用 AntiDefender 现有注册表卸载清单、标准卸载、卸载后残留审计、隔离与还原 provider。面板保留名称/发布者搜索、排序、90 天未启动筛选、共享组件保护、高风险确认和 100 项分页；卸载及残留处置均需逐项或批量确认，残留先复核，再生成可恢复清单。后台操作显示 loading、支持轮询，并允许取消可取消的操作；卸载、Windows 包扫描/更新、引擎就绪检查、Defender/YARA/ClamAV 扫描、官方/社区签名更新及隔离确认互斥；后台启动入口也会检查 Windows 软件操作状态，扫描及处置结果写入自动化历史。`cargo fmt -p app-unified`、`git diff --check` 和 macOS 离线 `cargo check` 通过，但 macOS 构建按 cfg 不会编译 Windows 专用面板；本机没有 Windows target，Windows 编译、卸载器运行和 UI 尚未验证。未运行卸载、残留隔离、还原或测试。
- 2026-11-12 Windows Kudu 应用缓存与系统清理页迁移：在统一 Material Cleanup 下新增 Windows 专用页，复用 Kudu 系统清理扫描和原生维护 Rust provider。接入后台进度、取消、已安装软件库存、按名称/发布者搜索与缓存/安装体积排序、按应用批量选择、逐规则候选复核、可选重置提示、浏览器关闭选项、二次确认及 provider 的回收站前身份复验；维护操作显示影响与确认短语，成功/失败写入统一操作历史，并保留跳转软件卸载页。Kudu 扫描、处置和原生维护与 Windows 包/卸载和安全操作互斥。Rust 源文件通过 `rustfmt` 与 `git diff --check`；macOS `cargo check --locked --offline -p app-unified -j 6` 通过，提示上游依赖 `block 0.1.6` 的 future-incompatibility warning。Windows 模块受 `cfg(windows)` 排除，且本机未安装 Windows Rust 标准库目标，不能据此证明该模块可编译。未运行扫描、维护命令、回收站操作、测试或 UI；Windows 真机验证及收据页迁移仍待处理。
- 2026-11-12 Windows Kudu 清理收据迁移：在统一 Cleanup 新增 Windows 专用收据页，接入异步列表和分页明细、30 分钟内的失败项重试、重试前确认、收据清空确认和 JSON 导出。清理和重试执行后尝试生成并保存收据；收据页和应用缓存页共享 cleaner 与历史 provider，确保失败项重试使用原扫描会话。重试成功创建关联子收据；即使收据写入失败，也会同步清理列表中的成功项并显示错误。清空成功时同时清除内存重试缓存；UI 操作与包管理、卸载及安全操作互斥。Windows 专用改动由 rustfmt 解析；macOS `cargo check` 仅覆盖非 Windows 代码，不能验证此面板的 Windows 类型检查。未执行清理/重试/清空、测试或 UI；Windows 目标编译及真机行为仍待验证。
- 2026-11-12 macOS 缓存规则清理迁移：新增 macOS Rust Cleanup 页，接入本工程原有 Adieu、MacAegis、AIMacCleaner 26 条缓存、浏览器、开发、包管理与日志路径规则；支持按名称/路径、类别和扩展名筛选，展示来源、风险提示和估算大小，逐项或按当前可见结果选择。扫描跳过越出用户目录、Trash、符号链接和应用包路径，限制 200,000 个根展开/目录项、20,000 个文件和 30 秒；移入废纸篓前重查规范路径、文件类型、大小与修改时间。操作记录写入统一历史。`rustfmt`、`git diff --check` 与 macOS `cargo check --locked --offline -p app-unified -j 6` 通过，保留 `block 0.1.6` future-incompatibility warning。未运行真实扫描、废纸篓操作、测试或 UI；Mole 固定版本安装/dry-run 结果合并及 Windows 目标构建仍待迁移/验证。
- 2026-11-12 Mole 清理预览迁移：macOS Rust 清理页在用户主动扫描时查找或从固定 Mole `V1.69.0` 提交安装到当前用户 `~/.local/bin`，随后仅调用 `mo clean --dry-run`，读取 Mole 预览路径并按当前用户目录边界、Trash、符号链接、应用包、文件类型和扫描上限复核后合并到候选列表。只由 OSXUtility 的确认操作将所选文件移入废纸篓；Mole 命令超时、输出及预览文件大小有限制，拒绝使用未刷新的旧预览。上游安装脚本使用参数传入固定版本和用户安装前缀，不将脚本写入工程或随应用打包。`rustfmt`、`git diff --check`、macOS `cargo check --locked --offline -p app-unified -j 6` 通过，保留现有 `block 0.1.6` future-incompatibility warning；未执行真实安装、Mole 扫描、废纸篓操作、测试或 UI。Windows 目标构建及其他 Windows/Linux 专项清理仍待迁移/验证。
- 2026-11-12 Windows 计划清理接入统一 Automation：新增 Windows 专用 Material 卡片，复用现有 `WindowsScheduledCleanupTaskManager`、`app-core` 计划模型和 Rust ScheduledCleanup CLI。支持后台读取任务、每日/每周/小时/分钟/登录触发设置、常规清理/空目录/快捷方式隔离/只读残留审计、永久删除/回收站/Rust 隔离模式、明确输入确认短语后创建或更新；旧版 C Cleaner Plus 任务需重新填写计划并勾选复核、输入独立迁移短语才转入 Rust。支持确认后的立即运行和删除、计划日志列表/安全读取/打开目录，并将成功任务操作写入统一历史。`rustfmt`、`git diff --check`、macOS `cargo check --locked --offline -p app-unified -j 6` 通过；macOS cfg 不包含本 Windows 专用面板，本机缺少 Windows Rust target，故 Windows 类型检查、任务计划程序操作、计划清理执行和 UI 均未验证；未运行任务或测试。
- 2026-11-12 macOS 最近卸载历史迁移：统一 Applications 页新增 Rust Material 历史面板，读取兼容旧 Swift `uninstall-history.json` 的记录与参考日期编码；展示应用、版本、原路径及 Trash 可用状态，后台检查路径，支持逐项复核后恢复、忘记单条历史和刷新。恢复限制在当前用户 Trash/卷 Trash 及原 `/Applications`、用户 Applications 或 Library 范围；目标冲突时不覆盖，管理员授权只用于恢复到固定 `/Applications` 目录。历史文件读取上限 8 MiB，写入使用临时文件原子替换并限制为用户权限，解析失败时保留原文件。操作在后台执行并进入统一自动化历史。`rustfmt`、`git diff --check` 与 macOS `cargo check --locked --offline -p app-unified -j 6` 通过，保留 `block 0.1.6` future-incompatibility warning；未实际读取/恢复历史记录、请求授权、运行测试或 UI。
- 2026-11-12 macOS 应用卸载及历史生成迁移：Applications 页新增 Rust Material 审阅面板，枚举 `/Applications` 与 `~/Applications` 的非系统 `.app`，按 Bundle ID 和唯一应用名发现常见 Library 残留，供用户逐项勾选；卸载需二次确认，重新核对应用身份、目录指纹、残留路径和大小，再移入当前用户 Trash，并写出旧 Swift 格式兼容的恢复历史和自动化操作记录。扫描/复核共用 30 秒、200,000 项预算，每应用最多 500 个残留；重复 Bundle ID 的应用仍列出，但不提供残留候选；符号链接不作为候选。`/Applications` 的管理员授权只移动直接子级应用，提权脚本再次核对 Bundle ID、Trash 所有权/权限及目标未占用；现有 Trash 权限不会被更改。刷新扫描会清空旧残留选择。`rustfmt`、`git diff --check`、macOS `cargo check --locked --offline -p app-unified -j 6` 通过，保留依赖 `block 0.1.6` future-incompatibility warning。未运行真实应用扫描、Trash 操作、管理员授权、测试或 UI；精确 App Group entitlement 归属仍待迁移和验收。
- 2026-11-12 macOS 卸载 App Group 所有权迁移：卸载面板按应用本体和 PlugIns、XPCServices、LoginItems、SystemExtensions 中的签名 entitlement 收集 App Group；仅把精确声明且扫描到的唯一所有者作为明确候选，Team ID 唯一但无精确声明的同前缀目录标记为低置信度候选。所有权扫描限制 8 秒、1,000 个顶层应用、20,000 个目录项、单次 codesign 1 秒及每路输出 1 MiB；库存不完整时隐藏候选。执行前重扫并要求唯一所有权，应用移入 Trash 后再扫一次，仅当不再发现其他所有者时移动组目录；组路径须为当前用户 Library/Group Containers 的直接子级。`rustfmt`、`git diff --check` 与 macOS 离线 `cargo check --locked --offline -p app-unified -j 6` 通过，保留 `block 0.1.6` future-incompatibility warning。未运行应用签名扫描、卸载、Trash 操作、测试或 UI；macOS Cleanup 独立孤儿扫描仍只按 Team ID 过滤 Group Containers，跨平台构建与运行未验收。
- 2026-11-12 应用集合功能迁移：统一 Applications 页新增 Material 集合页签与应用行菜单，支持新建集合、删除、按应用 Bundle ID/路径加入或移除，以及按当前集合筛选。macOS 首次加载只通过 CoreFoundation 读取旧 `com.yumore.OSXUtility` 域的 `applicationUninstallerCollections` Data 值，验证旧 JSON 后复制到 Rust 用户配置；原偏好不删除。Rust 版跨平台集合文件和当前集合选择以原子替换保存，限制集合、名称、应用键和文件大小，Unix 配置目录/文件权限分别设为 0700/0600；CRUD 结果进入自动化操作记录。`rustfmt`、`git diff --check` 与 macOS `cargo check --locked --offline -p app-unified -j 6` 通过，保留依赖 `block 0.1.6` future-incompatibility warning。未实际读取用户旧偏好、操作集合、运行测试或 UI；Windows/Linux 目标构建及集合跨版本界面行为未验收。
- 2026-11-12 macOS Group Containers 共享签名所有权：把卸载面板所用的签名库存扫描抽为共享 Rust 模块，覆盖四个标准应用目录和应用内 PlugIns、XPCServices、LoginItems、SystemExtensions 的 App Group entitlement。卸载残留面板只显示无已安装 entitlement 所有者且 Team ID 未安装的 Group Containers；移动前复核同一条件。Cleanup 孤儿扫描复用该索引，只有完整扫描没有 entitlement 所有者或对应 Team ID 应用时才列出/移动组目录。签名库存超过 8 秒、1,000 个顶层应用或 20,000 个目录项，以及任一必要签名读取不完整时，残留扫描跳过 Group Containers。没有 Group Containers 目录时不启动签名库存；删除其他孤儿类别也不额外运行签名扫描。Material 提示、需求现状表和清理记录已同步。`rustfmt`、`git diff --check` 与 macOS 离线 `cargo check --locked --offline -p app-unified -j 6` 通过；未运行孤儿扫描、废纸篓操作、测试或 UI。
- 2026-11-12 macOS 应用清单元数据迁移：统一 Applications 页从 `.app/Contents/Info.plist` 显示名称、短版本和构建号，并标记 Sparkle feed 配置及 App Store receipt；如安装 MacPorts，则批量调用 `port provides` 识别由端口拥有的应用。扫描跳过隐藏项、符号链接及应用包内部目录，限制 30 秒、200,000 个目录项、1,000 个应用；plist 仅接受不超过 1 MB 的普通文件，`plutil` 每次限 1 秒，转换输出限 8 MB，MacPorts 每批最多 100 个路径、每次限 3 秒，超出/失败项计入界面跳过数。`rustfmt`、`git diff --check` 和 `cargo check --locked --offline -p app-unified -j 6` 通过；未运行应用扫描、MacPorts 查询、测试或 UI，Windows/Linux 不提供同类 macOS bundle 元数据。
- 2026-11-12 Sparkle 更新只读检查迁移：Applications 页可手动检查已安装应用的 Sparkle appcast，显示当前/最新版本和安全 HTTPS 发布链接，不下载或替换应用。最多 6 路并行、100 个应用、60 秒总预算、单源 15 秒/5 MB；XML 最多 10,000 项、字段 4 KiB。检查前验证 feed HTTPS、主机和无 URL 凭据；curl 的重定向也限制为 HTTPS，macOS 最低版本不满足的项目会跳过。`rustfmt`、`git diff --check` 与 `cargo check --locked --offline -p app-unified -j 6` 通过，未连接 appcast、运行更新检查、测试或 UI；签名归档下载、EdDSA 校验和安全安装仍待迁移。
- 2026-11-12 Windows 桌面通知身份迁移：Rust Windows 平台 crate 为下载通知创建当前用户开始菜单 `.lnk`，设置固定 AUMID `com.yumore.OSXUtility.Unified`，并将 AUMID 显式传给 notify-rust。已有快捷方式先检查是否为重解析点、硬链接或其他程序目标；冲突时拒绝修改。新快捷方式经随机同目录临时文件保存后用不覆盖目标的 `MoveFileW` 发布；COM apartment 和 PROPVARIANT 均在错误路径清理。`cargo fmt`、macOS 目标 `cargo check --locked --offline -p app-unified -j 6` 与 `git diff --check` 通过。Windows 标准库目标未安装，Windows 类型检查、快捷方式创建和 toast 实际运行未验证；未运行测试或通知 UI。
- 2026-11-12 Windows Hosts 完整性检查迁移：Hosts Material 页现通过 `WindowsHostsUpdater` 读取系统 Hosts 文件并显示真实路径；托管区块标记与 SHA-256 比较逻辑共用三平台 Rust 实现，指纹保存在当前用户 `%APPDATA%/OSXUtility/`，Windows Hosts 更新成功后尝试保存新基准；如回读或状态写入失败，会保留 provider 的写入结果并附告警。检查和状态写入均在后台执行，写入使用同目录临时文件、`create_new` 和原子替换；POSIX 配置文件权限保持 0600。`rustfmt`、`cargo fmt --check`、macOS `cargo check --locked --offline -p app-unified -j 6` 与 `git diff --check` 通过；未运行测试、读取或修改真实 Hosts 文件、Windows 目标编译或 UI。
- 2026-11-12 macOS 菜单栏指标入口迁移：统一 Rust 主程序开始运行后创建原生菜单栏状态项，从现有监控快照显示 CPU、内存、根卷占用和网络收发速率；菜单提供打开与退出应用操作，自动刷新关闭时显示“Monitoring paused”。使用 `tray-icon` 0.25.1（MIT OR Apache-2.0，`https://github.com/tauri-apps/tray-icon`），未修改上游源码。Rust 主程序退出后状态项随进程退出，不负责登录时独立启动；GPU、温度、风扇和持久化登录代理仍由后续迁移处理。macOS 主机 `cargo check --locked --offline -p app-unified -j 6`、格式和差异检查通过；未运行测试或图形界面，实际状态项显示与点击行为仍待 GUI 验收。
- 2026-11-12 macOS 菜单栏指标偏好迁移：统一 Rust Monitoring 页可开关菜单栏状态项并选择 CPU、内存、根卷和网络指标；关闭时隐藏状态项，没有可显示指标时同样隐藏；GPU、温度和风扇选项保留并标记为当前监控器不可用。首次运行读取旧 `com.yumore.OSXUtility` CoreFoundation 偏好并导入，Rust 后续设置保存在 `~/Library/Application Support/OSXUtility/menu-bar-monitoring.json`；读取上限 8 KiB，拒绝符号链接、非普通文件和其他用户所有的文件，写入用同目录临时文件原子替换，目录/文件权限为 0700/0600。`cargo fmt -p app-unified -- --check`、macOS 主机 `cargo check --locked --offline -p app-unified -j 6` 和 `git diff --check` 通过；未运行测试或 GUI，旧 Swift 登录代理及 GPU/传感器采集仍待迁移。
- 2026-11-13 macOS 菜单栏登录代理迁移：在统一 Rust 可执行文件中加入 `--menu-bar-agent` 入口，使用 winit 0.30.13 的 accessory 主线程循环和 tray-icon 管理菜单栏 helper；helper 每两秒采样 CPU、内存、磁盘和网络并复用 JSON 菜单偏好，避免枚举全部进程。Rust Monitoring 页加入用户登录项状态及安装/移除操作，启用菜单栏监控偏好后主程序启动会确保 LaunchAgent 存在；helper 菜单打开统一 app 或安全卸载自身 LaunchAgent 后退出。打包脚本把同一 Rust 二进制作为 `LSUIElement` helper 放入主 `.app` 内并先签名嵌套 bundle。启动项 plist 和目录经过类型、所有权、链接数、路径及权限检查，使用同目录临时文件原子写入，launchctl 命令限时 5 秒；无法识别的旧本地 plist 会保留并记录错误，不阻断 Rust 启动项控制。`cargo fmt`、macOS `cargo check --locked --offline -p app-unified -j 6`、打包脚本 `bash -n` 与 `git diff --check` 通过；release `.app` 打包、两个 plist 检查及主 app ad-hoc 签名验证通过，未安装/移除 LaunchAgent或运行 helper/UI。旧 Swift `SMAppService.loginItem` 状态与迁移清理、GPU/传感器采集仍待处理。

- 发布验证补充：macOS `cargo build --release --locked --offline -p app-unified -j 6` 成功，二进制为 x86_64 Mach-O；补齐 Cargo 源码缓存后生成 `dist/OSXUtility-Unified-Release-2026-11-13.app`，Info.plist 和 ad-hoc 签名验证通过。许可收集列出 45 个 Cargo 包缺少本地许可文件，因此只限本地预览、不可分发；未改 Cargo.lock。
- 2026-11-13 macOS ServiceManagement 登录项迁移：Rust 主 app 启动时动态检查 `SMAppService` Objective-C 类，在 macOS 13+ 调用旧菜单栏 helper 的 `loginItemServiceWithIdentifier` 与 `unregisterAndReturnError`，若服务未注册或找不到则不作更改；旧 helper 目录中的 Rust 可执行文件沿用原 Bundle ID，避免调用不匹配的 helper 身份。添加 objc2 0.6.5、objc2-foundation 0.3.2（MIT）、objc2-service-management 0.3.2（Zlib/Apache-2.0/MIT）macOS-only 依赖并记录上游；未修改上游源码。`cargo fmt`、锁定离线 `cargo check`、release 构建、helper/main plist 检查和主 app ad-hoc 签名验证通过；新包 `dist/OSXUtility-Unified-Release-2026-11-13-v2.app` 因 46 个 Cargo 包缺本地许可证文件而仅限本地预览。未实际调用注销、运行 helper 或验收 UI。
- 2026-11-13 macOS GPU/温度/风扇监控迁移：新增 macOS-only IOKit provider，枚举 `IOAccelerator` 并从 `PerformanceStatistics` 读取 Swift 原实现支持的利用率、温度、风扇键名；CF 数值先做类型和有限值检查，多加速器按各指标取最大值；IOKit 对象与 CoreFoundation 所有权均通过 RAII 释放。三项数据加入 Rust Snapshot、Material Monitoring 卡片和菜单栏指标选择/标题；缺少设备或驱动数据时保留 `None` 并显示 `--`，helper 仅在用户启用相关指标时采样传感器。新增 `objc2-io-kit`、`objc2-core-foundation` 0.3.2（Zlib/Apache-2.0/MIT），上游 `https://github.com/madsmtm/objc2`，未修改上游。`cargo fmt`、`cargo check --locked --offline -p app-unified -j 6`、release 构建、`.app` 两个 Info.plist 和 ad-hoc 签名校验通过；产物 `dist/OSXUtility-Unified-Release-2026-11-13-v4.app` 有 46 个依赖缺少本地许可文件，仅供本地预览。未运行 GUI、读取实机传感器、测试或构建非 macOS 目标。
- 2026-11-13 Rust Monitoring CPU 短期历史迁移：监控快照成功返回时记录有限 CPU 使用率和单调时刻，以 `VecDeque` 限制在最近 60 点；Material Monitoring 卡片以网格和折线显示最早到最新样本。采样复用现有五秒刷新，不新增 worker；只保留进程内状态，与 Automation 已有 24 小时内存/进程历史分开。`cargo fmt`、锁定离线 macOS `cargo check`、release 构建、`.app` plist 和 ad-hoc 签名校验通过；`dist/OSXUtility-Unified-Release-2026-11-13-v5.app` 中 46 个依赖缺少本地许可文件，限制为本地预览。未运行 GUI 或非 macOS 目标。
- 2026-11-13 Rust Monitoring CPU 详情迁移：已有 `sysinfo` 采样现在加入 CPU 品牌、逻辑核心数、每核心占用率及 1/5/15 分钟负载均值；Material 卡片用可随可用宽度排列的进度条展示各核心。负载均值在系统接口返回错误或非有限值时缺省，Windows 的 sysinfo 实现当前不支持该值，界面显示 `--`。`cargo fmt --check`、锁定离线 macOS `cargo check`、release 构建、v6 `.app` 两个 Info.plist 与主程序/嵌套 helper 签名校验通过；主程序为 x86_64 Mach-O。包 `dist/OSXUtility-Unified-Release-2026-11-13-v6.app` 的 46 个依赖缺少本地许可证文件，仅限本地预览、不可分发。未运行测试或图形界面，Windows/Linux 编译和运行未验证；Swift 用户/系统 CPU 时间、热状态、电池和内存细分仍待迁移。
- 2026-11-13 Rust Monitoring CPU breakdown 迁移：新增累计 tick 差分 provider，macOS 用 `host_statistics(HOST_CPU_LOAD_INFO)` 并以 RAII 释放 Mach host port，Linux 读取 `/proc/stat` 聚合计数，Windows 调用 `GetSystemTimes`；以进程内互斥基线计算 User/System 百分比，首个样本、系统调用失败或计数回退时显示 `--`。macOS 同时通过 Foundation `NSProcessInfo.thermalState` 显示 Nominal/Fair/Serious/Critical。新用 `libc` 0.2.191（MIT/Apache-2.0）、`mach2` 0.6.0（BSD-2-Clause/MIT/Apache-2.0），上游分别为 rust-lang/libc 与 JohnTitor/mach2；未修改上游，已记录第三方声明。`cargo fmt --check`、锁定离线 macOS `cargo check`、release 构建、v7 `.app` 两个 Info.plist 与主程序/嵌套 helper 签名校验通过；主程序为 x86_64 Mach-O。包 `dist/OSXUtility-Unified-Release-2026-11-13-v7.app` 有 46 个依赖缺少本地许可证文件，仅限本地预览、不可分发。未运行测试或 GUI；当前 MacPorts Rust 安装仅含 macOS 标准库，Windows/Linux 目标编译未验证。
- 2026-11-13 Rust Monitoring 电池与内存细分迁移：macOS 通过 IOPS 显示电量、充电状态、剩余/充满时间，并读取 AppleSmartBattery 循环次数与设计/满充容量健康度，按 15 秒缓存；Mach `host_statistics64` 提供 Active/Wired/Compressed/Free、系统内存压力及 swap in/out 差分速率。Linux 读取 `/sys/class/power_supply` 可用电池字段、`/proc/meminfo` Active/MemAvailable 和 `/proc/vmstat` swap 速率；Windows 用 `GetSystemPowerStatus` 显示电量、充电/外接电源及系统估算时间。统一 Material 卡片展示可用值，缺失字段留空；Linux Wired/Compressed 和 Windows 电池健康/循环等未由该平台 provider 提供。新增 macOS Foundation/IOKit crate feature 和 Linux libc 目标依赖，无新 crate 或许可证。`cargo fmt --check`、锁定离线 macOS `cargo check`、release 构建、v8 `.app` 两个 Info.plist、主程序/嵌套 helper ad-hoc 签名校验通过；产物 `dist/OSXUtility-Unified-Release-2026-11-13-v8.app` 有 46 个依赖缺少本地许可证文件，仅供本地预览、不可分发。未运行测试、GUI、设备数据验收或 Windows/Linux 编译；MacPorts 仅安装 `x86_64-apple-darwin` 标准库。
- 2026-11-13 Rust Monitoring 进程排序迁移：Rust Monitoring 页新增 Memory/CPU 切换，默认按内存排序；采样基于全量进程清单分别生成 Top 30 内存列表和 Top 30 CPU 列表，不在 CPU 截断列表内二次排序。进程条目沿用当前用户、PID、启动时间、名称和进程名核对逻辑，终止权限/身份验证没有放宽。`cargo fmt --check`、锁定离线 macOS `cargo check`、release 构建及 v9 `.app` plist、主程序/嵌套 helper 签名校验通过；产物有 46 个依赖缺少本地许可证文件，仅供本地预览。未运行测试、GUI、进程终止或 Windows/Linux 目标编译；MacPorts 仅有 `x86_64-apple-darwin` 标准库。
- 2026-11-13 Windows Kudu 清理收据历史联动补齐：Cleanup Receipts 页现在将清空、JSON 导出及重试失败结果写入统一 Automation 操作历史；原有清理执行与成功重试记录保持不变。导出事件记录收据 ID 和结果，不记录用户选择的文件路径；清空事件只说明清理收据索引与详情文件已删除。无新增依赖。`cargo fmt --check`、锁定离线 macOS `cargo check`、release 构建、v10 主程序/helper Info.plist 和深度严格签名校验通过；两份二进制均为 x86_64 Mach-O。包内 46 个依赖缺少本地许可证文件，仅供本机预览。未运行测试、Windows UI 或实际清理/重试/导出操作。
- 2026-11-13 Windows Kudu 防火墙审计迁入统一 Security：复用已有 app-core 规则风险判定和 Windows provider，在 Material Security 页提供启用入站允许规则筛查、规则名/分组/程序搜索、风险和程序路径过滤、系统规则显示、失效路径快捷选择、逐项候选选择及分批展示；完整扫描被截断时禁用变更。禁用或删除前要求二次确认，provider 按原始规则快照重新校验规则身份/分类；成功项从当前报告移除，失败项留在报告。页面进入时触发后台扫描；扫描和变更结果写入 Automation 历史，并纳入统一安全操作锁。未新增依赖。macOS `cargo fmt --check`、锁定离线 `cargo check`、release 构建和 v12 `.app` 两份 Info.plist、深度严格签名及主/helper x86_64 Mach-O 检查通过；包内 46 个 crate 许可证文件缺失，仅供本机预览。Windows-only provider/poller 未在本机编译，未运行防火墙扫描、变更、测试或 Windows UI。
- 2026-11-13 Windows Kudu Cloud CVE 页面迁入统一 Security：复用 `app-core` 查询契约和只读 Windows provider，Material 卡片支持严重/高危筛选、CVE/软件搜索、分页、摘要、漏洞详情、NVD 跳转；仅在用户主动查询时异步读取已保存的 Cloud 凭据，全局轮询和安全操作锁覆盖页面离开期间的请求。修复版本入口转到统一 Packages 页并要求用户确认更新扫描，不自动联网查询或安装。无新增依赖。新增 Rust 源文件通过 `rustfmt --edition 2021 --check`，`git diff --check`、锁定离线 macOS `cargo check` 和 release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v14.app` 两个 Info.plist、主程序/helper 深度严格签名校验及 x86_64 Mach-O 检查通过。包中 46 个 Cargo 依赖缺少本地许可证文件，仅限本机预览、不可分发。仅安装了 `x86_64-apple-darwin` 标准库，故 Windows-only provider/UI 未编译或运行；未查询真实 Cloud 数据、运行 GUI 或测试。
- 2026-11-13 Windows 本机应用隐私访问历史迁入统一 Security：复用只读 `WindowsKuduAppPrivacy` provider，显式异步读取摄像头、麦克风、位置权限记录，显示能力授权摘要、应用/路径筛选、最近 30 天过滤和分批列表；只有用户点击时才打开对应 Windows 隐私设置，不修改权限。任务状态接入 app-wide poll 和安全操作锁。无新增依赖。新面板 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check` 与 release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v15.app` 两个 Info.plist 和主/helper 深度严格签名校验通过。包内 46 个 Cargo 依赖缺少本地许可证文件，仅供本机预览、不可分发。Windows 注册表/设置跳转、GUI 和真实历史未在目标系统验证；未运行测试。
- 2026-11-13 Windows Kudu Privacy Shield 设置迁入统一 Security：复用 app-core 固定 8 类策略目录、`WindowsKuduPrivacyShield` 与 `WindowsKuduRecovery`；进入 Security 时排队执行只读后台扫描，显示评分、进度、未知状态、分类和搜索。保留逐项保护/仅对可逆项恢复，以及按分类/全部批量保护；变更前仍通过 recovery provider 记录恢复状态，批量操作写 Kudu 扫描历史，所有操作结果进入统一 Automation 历史。页面扫描与操作纳入全局轮询和互斥锁。无新增依赖。新模块 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check` 与 release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v16.app` 两个 Info.plist、主/helper 深度严格签名及 x86_64 Mach-O 校验通过。46 个 Cargo 依赖缺少本地许可证文件，包仅供本地预览、不可分发。本机只有 macOS 标准库目标，Windows 分支未编译或运行；未实际扫描/改动系统设置，未运行测试。
- 2026-11-13 Windows Kudu Cloud 连接与威胁监控迁入统一 Security：复用单个 Windows `WindowsKuduCloudAgent`，保留已保存凭据启动恢复、显式关联/重连/确认解除关联、连接状态和通用 Automation 操作结果；威胁面板只读展示 TCP/DNS 命中、黑名单版本、扫描时间和本机提示，Security 导航同步显示命中数。密钥输入为掩码并在操作历史中排除密钥。无新增依赖。新面板 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check` 和 release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v19.app` 主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览、不可分发。当前 MacPorts Rust 仅有 `x86_64-apple-darwin` 标准库，因此 Windows-only 面板未跨目标编译或运行；未运行 GUI 或测试。Kudu Cloud 泄露监控仍待迁入。
- 2026-11-13 Windows Kudu Cloud 泄露监控迁入统一 Security：复用现有 `WindowsKuduBreachMonitorProvider` 与共享 Cloud Agent；保留手动刷新、邮箱增删和额度校验、邮箱筛选、日期/账户数/状态排序、逐项与批量确认、订阅入口及解绑时清空会话数据。敏感事件标题/域名/数据类别继续遮蔽；邮箱和响应数据仅存于内存，不写配置、操作历史或日志。Security 页面增加纵向滚动，避免新增区块遮挡原安全控件。无新增依赖。新面板 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check`、release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v21.app` 主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅限本机预览、不可分发。当前 MacPorts Rust 只安装 `x86_64-apple-darwin` 标准库，Windows-only provider/UI 未跨目标编译或运行；未运行 GUI 或测试。

2026-11-13 Kudu Cloud 威胁与通知偏好迁移：统一 Security 的 Cloud 卡片增加 shareThreatMonitor 和 showThreatNotifications 两个独立开关，沿用 KuduSettingsProvider 的配置读取、校验和原子更新；读写均在后台执行，失败时恢复旧值并允许重试。界面说明 TCP/DNS 扫描周期和上传字段，关闭 Cloud 共享后 Agent 的现有轮询停止采集并清除排队告警；本机非模态提示可单独关闭。 新面板 `rustfmt --edition 2021 --check`、`git diff --check`、macOS `cargo check --locked --offline -p app-unified -j 6` 和 release build 通过；`dist/OSXUtility-Unified-Release-2026-11-13-v23.app` 主/helper Info.plist 与深度严格签名通过，两个二进制为 x86_64 Mach-O。46 个 Cargo 依赖缺少本地许可证文本，包仅供本地预览。当前 Rust sysroot 未安装 Windows 标准库，故 Windows-only 代码未完成类型编译或运行验证；未运行测试或 GUI。

2026-11-13 Kudu 清理历史分享卡片迁入统一 UI：Cleanup Receipts 页新增后台加载分享入口，核心投影合并旧 ScanHistoryEntry 与新 CleanupReceipt，只分享已完成清理的项目数和回收字节，类别仅来自固定白名单；新回执的原始类别、路径、文件名、错误、计划任务和设备信息不进入卡片。统一 Material 对话框保留深浅主题、横版/方版、类别明细开关、PNG 保存、复制图像/说明及 X/Reddit/Bluesky/WhatsApp/Telegram 显式外链。复用现有 image 0.25.10 和 arboard，新增直接使用 ab_glyph 0.2.32，其 Apache-2.0 许可证文本已纳入 `LICENSES/third-party/`。新模块 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check` 和 release build 通过；`dist/OSXUtility-Unified-Release-2026-11-13-v25.app` 主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过，ab_glyph 许可证已收集到包内。46 个 Cargo 依赖缺少本地许可证文本，包仅供本地预览。Windows 回执页接线因本机缺少 Windows Rust target 未类型编译或运行；未运行测试或 GUI。

- 2026-11-13 Windows Kudu 游戏模式 UI 迁入统一 Automation：复用 `KuduGameModeProvider`、`WindowsKuduGameMode` 和既有 Kudu `gameMode` 配置。Material 卡片保留 18 项服务/进程/内存/系统/网络优化、自定义终止进程与游戏进程名单、自动检测启用及退出恢复；手动启用先展示可能结束进程、停止服务和不可逆 DNS 刷新的确认。沿用原子恢复快照，活动状态可恢复，待恢复状态可重试；放弃快照另有明确风险确认。游戏模式变更与恢复结果进入统一 Automation 历史，历史详情不包含自定义游戏进程名或 provider 错误原文。
验证：新面板 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check`、release 构建及 v28 `.app` 打包通过；两个 Info.plist、深度严格代码签名和主程序/helper 的 x86_64 Mach-O 架构校验通过。包有 46 个 Cargo 依赖缺少本地许可证文件，仅供本机预览。新面板的 Rust UI/provider trait 接口在 macOS `cargo check` 中完成类型检查；本机 Rust sysroot 只有 `x86_64-apple-darwin`，Windows provider 构造和 `cfg(windows)` 接线未目标编译或运行；未运行 GUI 或测试。

- 2026-11-13 Windows Kudu 右键菜单维护 UI 迁入统一 System 页：复用现有 Rust `KuduContextMenuProvider` 和 Windows provider，保留后台扫描/取消及进度、作用域/来源/状态/关键词筛选、按二进制分组、批量选择、启用/禁用、删除二次确认、管理员重启和 Windows 11 说明偏好。扫描结果取消时只读，操作前继续通过核心契约校验条目和删除确认；统一 Automation 历史只记录动作与成功/失败数量，不包含注册表项名称和 provider 错误原文。页面操作参与清理、安全和软件维护的并发锁；固定界面、扫描/应用状态、枚举筛选、确认提示与 Automation 历史摘要支持简中/繁中/英语，注册表项不可恢复风险提示、删除二次确认、扫描取消只读状态及操作忙碌门槛保持不变。锁定离线 macOS `app-unified` 编译、60 个 UI 词条三语/占位符静态核验、目标面板 rustfmt 与 `git diff --check` 通过；未运行测试、Windows 构建、GUI 或注册表操作。
验证：新面板 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check` 和 release 构建通过；v29 `.app` 的主/helper Info.plist、深度严格签名和 x86_64 Mach-O 架构校验通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。共享 UI/provider trait 在 macOS 类型检查通过；本机 Rust sysroot 只有 `x86_64-apple-darwin`，Windows-only provider 构造和 `cfg(windows)` 接线未目标编译或运行；未运行 GUI 或测试。

- 2026-11-13 Windows 激活状态与已安装许可尝试迁入统一 Material 页：复用 `WindowsActivationProvider`、`WindowsActivation` provider 和 `WindowsActivationService`，后台读取版本/许可通道/授权状态/宽限期；尝试仍需用户明确确认，KMS/GVLK 通道增加组织合法管理确认，可取消命令。沿用进程输出密钥字段遮蔽和限量收集；操作历史只保存通用结果，不写进程输出。页面参与清理、安全和软件维护的应用级操作锁。
验证：面板及 adapter 文件 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check`、release 构建和 v31 `.app` 打包通过；主/helper Info.plist、深度严格签名与 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。共享 Material 面板和 provider trait 在 macOS 类型检查通过；Windows-only adapter、provider 构造和 `cfg(windows)` 接线未目标编译或运行；未运行 GUI 或测试。

- 2026-11-13 Windows Kudu 服务管理器迁入统一 Material System 页：复用 `KuduServiceManagerProvider` 与 Windows provider，后台扫描服务及加密恢复记录，保留启动类型/安全级别/类别/状态/搜索筛选、安全推荐项与可见可操作项选择、分批修改确认、逐项结果、恢复状态复核/恢复确认和恢复记录删除确认。扫描不完整时沿用核心校验拒绝修改；服务名称和 provider 错误详情不写入 Automation 历史，历史仅记录操作类型和成功/失败数量。页面加入安全、清理和软件维护互斥锁；固定界面、扫描/恢复状态、枚举标签、操作确认和 Automation 摘要支持简中/繁中/英语。扫描完整性门槛、推荐项与批次复核、逐项恢复状态检查、删除记录确认及操作忙碌检查不变；服务名、系统警告和 provider 错误详情仍为原始数据。锁定离线 macOS `app-unified` 编译、86 个 UI 词条三语/占位符静态核验、服务管理模块 rustfmt 和 `git diff --check` 通过；未运行测试、GUI、Windows 构建或服务/恢复记录操作。
验证：面板 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check`、release 构建和 v33 `.app` 打包通过；主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。共享面板/provider trait 在 macOS 类型检查通过；Windows provider 构造和 `cfg(windows)` 接线未在本机目标编译或运行；未运行 GUI 或测试。

- 2026-11-13 Windows Kudu 恢复中心迁入统一 Material System 页：复用 `KuduRecoveryProvider` 与 `KuduRegistryBackupProvider`，异步分页展示系统变更记录、明示不可读记录并需二次确认删除；恢复时 provider 按当前值检查冲突，保留较新系统状态；密封注册表备份提供可恢复性/管理员提示、还原前快照、定位与原子 JSON 导出。恢复记录、备份清单和操作接入 app-wide poll、Automation 历史及清理/安全/软件操作锁；游戏模式恢复沿用已迁入 Automation 的实现，避免重复。
验证：新面板 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified -j 6`、release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v34.app` 的两个 Info.plist、主/helper 深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。Windows-only provider 构造及路由因本机未安装 Windows Rust target 未完成目标编译或运行验证；未运行测试或 GUI。
- 2026-11-13 Windows Kudu 驱动管理器迁入统一 Material System 页：复用 `KuduDriverManagerProvider` 与 Windows provider；进入页面仅启动本机第三方驱动清单/回滚副本异步读取，Windows Update 查询仍为显式操作，操作完成后只刷新本机驱动库存。Material 分区保留 inventory 过滤、绑定未知态、排序、选择/导出、忽略项、更新安装与旧包清理确认、回滚副本恢复和导出逐包结果；导出支持用户取消。旧包删除继续由 provider 重新枚举和检查活动设备绑定，并在删除前导出回滚副本。操作结果写入 Automation 历史且不写驱动路径/包名，页面加入应用级互斥锁。无新增依赖。
验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified -j 6` 和 release 构建均通过。`dist/OSXUtility-Unified-Release-2026-11-13-v37.app` 的主程序/helper `Info.plist`、深度严格签名及 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。Windows-only provider 构造及路由未在 Windows target 编译或运行；未运行测试或 GUI。

- 2026-11-13 Windows Kudu Debloater 迁入统一 Material System 页：复用 `KuduDebloaterProvider`、`WindowsKuduDebloater` 和 `WindowsKuduHistory`；进入页面后台扫描当前用户固定目录 AppX 候选，支持七类筛选、搜索、最多 112 项多选、虚拟列表、停止后续移除及逐项结果。当前用户移除要求勾选授权并输入 `REMOVE BLOATWARE`；可选的 Windows 映像预配包移除还要求单独输入 `REMOVE PROVISIONED BLOATWARE`，说明会影响未来用户且 DISM 当前步骤不可安全强停。成功返回写入兼容 Kudu Debloater 扫描历史；Automation 仅记录数量与预配包请求状态。扫描/操作纳入共享 Windows 维护锁。
验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified -j 6` 和 release 构建通过。`dist/OSXUtility-Unified-Release-2026-11-13-v39.app` 两个 Info.plist、深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。Windows-only provider 构造/路由未在 Windows target 编译或运行；未运行测试或 GUI。
- 2026-11-14 Windows Kudu Debloater 固定界面、筛选类别、扫描/移除进度、结果状态、确认说明、完成通知及 Automation 摘要现支持简中/繁中/英语。候选应用元数据、包 ID 和 provider 诊断保留原值；`REMOVE BLOATWARE` 与 `REMOVE PROVISIONED BLOATWARE` 输入短语及分别授权的门槛不变。保持 112 项上限、停止后续操作语义、逐项结果、共享维护锁和 Kudu 历史格式。锁定离线 macOS `app-unified` 检查可验证共享 UI；Windows provider/运行时和实际 UI 未在此主机验证，未运行测试或系统移除操作。

- 2026-11-13 Win11 Debloat 配置编辑首片迁入统一 Windows Material 页：异步加载资源目录和最近方案，提供互斥组选项、应用搜索/默认选择/预设、别名完整选择、部署范围/还原点方案项、最近配置保存、类别选择导入/导出和只读注册表预览。导入合并到用户确认时的当前方案；预览后台生成且最多显示 500 项，字符串截断、二进制只显示字节数。配置读写限制普通 JSON 文件和 4 MiB，导出复核目标类型。Win11Debloat 资源模型和 provider contract 放入 app-core；面板在各主机编译，Windows provider 实现及导航入口仍按平台隔离。
验证：面板及 core/provider 相关文件 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline -p app-unified --jobs 6`（包含完整 shared panel）、release build 通过。v43 `.app` 主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过；46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。本机无 Windows Rust std，Windows provider 实现/路由未 target-compile 或运行；此前临时强制 host 编译在 Windows provider crate 的 `std::os::windows` API 处失败，临时配置已撤回。未运行测试或 GUI。后续继续迁入系统状态检测、注册表应用与备份/还原、应用移除和专属操作，再审计其余平台及 PowerShell/XAML 旧路径。

- 2026-11-13 Win11 Debloat 系统状态读取：新增 app-core 三态状态快照和 provider contract；Windows provider 后台逐项读取注册表功能，并单独读取 Widgets、Store 搜索建议、Sandbox、WSL 特殊状态。统一页显示 Applied/Not applied/Unknown 与 draft 差异；用户可显式将已知状态复制到未保存方案，未知状态和状态冲突组保持原选择。状态查询不写注册表，草稿变更不自动保存，且会清除旧 preview。
验证：相关 Rust 文件 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check` 与 release build 通过；`dist/OSXUtility-Unified-Release-2026-11-13-v45.app` 的主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。当前主机缺少 Windows Rust target，因此 Windows 注册表 provider、路由和特殊 API 未 target-compile 或运行。未运行测试或 GUI。

- 2026-11-13 Win11 Debloat 受保护注册表备份/应用/恢复迁入统一 Material 页：复用现有 Windows provider；支持后台创建与管理本机备份、结构和 FeatureId 白名单检查、备份删除二次确认、只读恢复差异、恢复前重算差异、受保护注册表 Apply、Windows 还原点请求和可选 Explorer 重启。Apply 要求同一预览的 CurrentUser 备份且 FeatureId 集合完全匹配；provider 应用前再捕获系统回滚快照。Apply/Restore/备份删除分别要求勾选和完整确认短语；Apply/Restore 后清除系统状态快照。敏感路径不写入 Automation 历史，维护操作纳入统一忙碌锁。
验证：面板/provider 适配文件 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release 构建通过；`dist/OSXUtility-Unified-Release-2026-11-13-v46.app` 主/helper Info.plist、深度严格签名与 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。主机无 Windows Rust target，新增 Windows 条件 UI 和 provider 操作未 target-compile 或运行；未运行测试或 GUI。
- 2026-11-13 Win11 Debloat 所选应用移除迁入统一 Material 页：异步复用 AppX AllUsers/CurrentUser 与 WinGet 当前用户 provider；移除清单从 profile/功能强制选择计算，游戏/HP 固定应用仍显示为选中且不可手动取消，支持搜索、预设和可见行全选/清空。范围提示区分 AllUsers AppX/预配包与 CurrentUser WinGet，要求勾选和 `REMOVE-WIN11-DEBLOAT-APP`，显示逐应用状态/包数/诊断，支持停止后续请求并明确活跃卸载不一定可中断。改动 profile/scope 会清除旧确认与结果；执行期间锁定列表和章节切换，清空状态预览，并把仅含数量的摘要写入 Automation 历史。仍待迁入实时已安装筛选、Store/Widgets、可选功能、强制 Edge 和 Start Menu 工作流。
验证：面板与新 removal 模块 `rustfmt --edition 2021 --check`、`git diff --check`、`cargo check --locked --offline -p app-unified --jobs 6`、`cargo build --release --locked --offline -p app-unified --jobs 6` 通过。release bundle 为 `dist/OSXUtility-Unified-Release-2026-11-13-v48.app`；两个 Info.plist 与 bundle 签名通过，46 个 Cargo 依赖缺少本地许可文件，包仅供本机预览。当前主机无 Windows Rust target，Windows 条件 UI/provider 调用未 target-compile 或运行；未执行测试、实际移除或 GUI 验收。
- 2026-11-13 Win11 Debloat 已安装应用筛选迁入统一 Material 页：首次打开 Applications 时异步查询当前用户 AppX 名称与 WinGet ID；使用现有 `installed_win11_debloat_app_indices` 匹配器按结果筛选，另提供手动刷新。WinGet 不可用时保留 AppX 筛选并说明范围；任一清单查询失败时关闭筛选、回退显示全目录并提示错误。筛选和搜索只影响当前可见行，隐藏的选择保留在移除列表并提示数量；筛选期间操作控件参与 Win11 Debloat 忙碌锁。
验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release 构建通过。包为 `dist/OSXUtility-Unified-Release-2026-11-13-v49.app`，主/helper Info.plist、深度严格签名和 x86_64 Mach-O 检查通过；46 个 Cargo 依赖缺少本地许可文件，包仅供本机预览。当前主机无 Windows Rust target，Windows 清单查询/Material 连接未 target-compile 或运行；未执行测试、真实清单读取或 GUI 验收。后续迁移 Widgets、可选功能、强制 Edge 与 Start Menu 流程。
- 2026-11-13 Win11 Debloat Store 搜索建议 ACL 迁入统一 Material Applications 页：异步校验本机恢复状态；仅当 profile 选中 `DisableStoreSearchSuggestions` 且不存在有效备份时可执行带双重确认的当前用户 ACL 应用，已有有效备份时可独立确认还原。提示 Everyone deny-full-control ACE 对 Store 可用性的影响；恢复前由 provider 核验目标、状态和应用后的 DACL，拒绝覆盖外部权限更改。Automation 只记录通用操作结果，不记录状态文件路径。修正共享软件操作锁，使当前 Win11 Debloat 子操作不会锁死本面板中的停止移除控件，同时其他页面仍检查 Win11 Debloat 忙碌状态。
- 验证：新面板与 Store 模块 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS cargo check、release 构建通过。`dist/OSXUtility-Unified-Release-2026-11-13-v50.app` 的两个 Info.plist、deep strict signature、主/helper x86_64 Mach-O 检查通过；46 个 Cargo 依赖缺少本地许可文件，包仅供本机预览、不可分发。本机无 Windows target，Store UI/provider 调用未 target-compile 或运行；未运行测试、ACL 操作或 GUI。后续迁移 Widgets、DISM optional feature、强制 Edge 与 Start Menu 工作流。
- 2026-11-13 Win11 Debloat Widgets 移除迁入统一 Material Applications 页：单独复用现有 current-user AppX provider，要求 profile 启用 `DisableWidgets`、勾选授权并输入 `REMOVE-WIN11-DEBLOAT-WIDGETS`；提供停止后续请求、逐包结果和数量摘要。配置变更会清除旧确认/结果，操作后清除系统状态快照。UI说明注册表备份不能恢复已移除的 AppX 包，并提示正在执行的 Windows 包移除可能不能立即中断。Automation 仅记录数量，不记录包诊断。
- 验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release 构建与 v51 `.app` 打包通过；主/helper Info.plist、deep strict signature 和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文件，包仅供本机预览。当前主机无 Windows target，Widgets UI/provider 集成未 target-compile 或运行；未运行测试、真实 AppX 移除或 GUI 验收。待迁移 DISM optional feature、强制 Edge 与 Start Menu。
- 本片提交并推送为 `ea828659`；远端 `main` 已同步。未暂存既有 `security_ui.rs` 用户改动。
- 2026-11-13 Win11 Debloat DISM optional feature 迁入统一 Material Applications 页：复用 Windows `app-integration` provider 操作 Windows Sandbox 和 WSL；启用前要求 profile 对应 FeatureId 已选中，启用/禁用分别要求 `ENABLE-WIN11-DEBLOAT-OPTIONAL-FEATURE` 与 `UNDO-WIN11-DEBLOAT-OPTIONAL-FEATURE`。异步执行，保留管理员校验、`/NoRestart`、WSL 启停顺序、每步退出码/重启状态；明确多步后续失败不自动回滚既有成功步骤。Automation 仅记录步骤计数，不记录 DISM 原始输出。
- 验证：新 workflow `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS cargo check、release build、v52 `.app` packaging、两个 Info.plist、deep strict signature、x86_64 主/helper Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。本机无 Windows target，且 `app-integration` 是 Windows-only Cargo 依赖，因此新 DISM UI/provider 接线未 target-compile 或运行；未运行测试、DISM 操作或 GUI 验收。接下来迁移 forced Edge 和 Start Menu 工作流。
- 本片提交并推送为 `442702a1`；远端 `main` 已同步。未暂存既有 `security_ui.rs` 用户改动。
- 2026-11-13 Win11 Debloat Edge 强制卸载迁入统一 Material Applications 页：profile 选中 `ForceRemoveEdge` 或 WinGet Edge 移除已核实失败时显示独立流程；复用 provider 的管理员校验、标准卸载程序路径验证、系统还原点、精确 `FORCE-REMOVE-MICROSOFT-EDGE` 确认与异步卸载。保留 WebView 影响、不可由注册表备份回滚和重启提示；成功后只将仍待强制卸载的 Edge 失败项改为已移除，Automation 只记录通用状态。profile 或应用移除结果变化时失效旧确认/结果。
- 验证：新模块、面板与 removal 文件 `rustfmt --check`、`git diff --check`、锁定离线 macOS cargo check、release build、v53 `.app` 打包、Info.plist、deep strict 签名与 x86_64 主/helper 检查通过。46 个 Cargo 依赖许可文本缺失，包仅供本机预览。主机没有 Windows Rust target，故 Windows 条件 UI/provider 接线未 target-compile 或运行；未执行测试、Edge 卸载或 GUI 验收。下一步迁移 Start Menu。
- 2026-11-13 Win11 Debloat Start Menu 迁入统一 Material Applications 页：支持当前用户/所有配置文件和清除固定项/自定义 `.bin` 替换/最新备份还原，清除与替换按范围要求对应 profile FeatureId；还原不依赖当前 profile 开关。使用 native `.bin` 文件选择器，provider 继续验证普通文件、非空及 4 MiB 上限，备份现有 `start2.bin`，保留 Default 配置和全用户管理员检查。异步按 profile 运行，明确不可取消及后续失败不回滚已完成 profile；每项只显示匿名序号/状态/是否创建备份，不显示 profile 名或备份路径，Automation 只记录成功/失败计数。scope/action/template/profile 改动会撤销旧确认并清理结果。
2026-11-14 Win11 Debloat Start Menu localization: the scope/action controls, safety and partial-completion guidance, `.bin` template picker/filter, exact-confirmation prompts, profile outcome labels, validation messages, completion/error summaries, and Automation history now use simplified Chinese, traditional Chinese, and English. Profile IDs, template filenames, and provider diagnostics remain data. The exact scope/action confirmation constants, profile FeatureId gate, file validation, operation lock, sequential execution, and no-rollback behavior are unchanged. Static locale-key/placeholder audit, targeted rustfmt, `git diff --check`, and locked offline macOS app check passed; Windows-only panel/poll code was not target-compiled or run, and no tests, GUI, or Start Menu operation was performed.
- 验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release build、v56 `.app` 打包、主/helper Info.plist、deep strict 签名与 x86_64 Mach-O 检查通过。46 个 Cargo 依赖许可文本缺失，包仅供本机预览。主机无 Windows Rust target，Windows 条件 UI/provider 接线未 target-compile 或运行；未执行测试、真实文件操作或 GUI。下一步继续全工程 legacy-runtime parity audit。

2026-11-13 Windows 无效快捷方式清理迁入统一 Material Cleanup：使用 `WindowsDriveRoots` 列出固定/可移动本地卷，进入标签页后后台扫描，支持刷新范围、逐项选择、取消扫描及在 Explorer 中定位。隔离要求管理员权限、精确短语 `CLEAN-INVALID-SHORTCUTS`，先重新扫描再由 core 校验候选的完整身份、目标和 SHA-256，最后复用 `WindowsCleanupExecutor` 可还原隔离；操作路径只在本机面板显示，Automation 仅保存数量摘要。
2026-11-14 Windows Kudu 无效快捷方式页三语本地化：Cleanup 导航摘要/标签、扫描说明、磁盘选择、进度、候选/计数、隔离结果、错误标签及 Automation 动作/摘要支持简中/繁中/英语；已知损坏原因和固定配置错误也映射到语言目录。确认短语 `CLEAN-INVALID-SHORTCUTS` 保持原值，卷名、目标/路径、系统错误诊断保持为数据；管理员检查、复扫、目标及完整 SHA-256 复核、可恢复隔离、取消和扫描代次失效逻辑不变。验证：46 个引用文案键三语/占位符审计、定向 rustfmt、git diff --check 和锁定离线 macOS cargo check --jobs 6 -p app-unified 通过；该 Windows-only 模块未目标编译/运行，未运行测试、扫描、隔离或 GUI 验收。

验证：针对变更文件 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline -p app-unified --jobs 6` 与 `cargo build --release --locked --offline -p app-unified --jobs 6` 通过。`dist/OSXUtility-Unified-Release-2026-11-13-v57.app` 主/helper Info.plist、deep strict 签名及 x86_64 Mach-O 检查通过；46 个 Cargo 依赖缺少本地许可证文件，包仅供本机预览。当前没有 Windows Rust 标准库 target，Windows 条件代码未编译/运行；未运行测试、隔离操作或 GUI 验收。


2026-11-13 Windows Kudu 网络清理迁入统一 Material Cleanup：复用 `WindowsKuduNetworkCleanup`，进入标签页后后台扫描 DNS/ARP 缓存、已保存 Wi-Fi 配置和 Windows 网络历史，并只读展示 DNS 服务器配置；按用户勾选确认后执行，成功后重新扫描，保留逐项结果。固定 Google/Cloudflare DNS 测试只建立 TCP 53 连接、每端最多 1.5 秒，不发送 DNS 查询、不修改或持久化设置；页面说明删除 Wi-Fi 配置会移除凭据、删除网络历史不可撤销、provider 操作不能取消。Automation 仅记录候选/成功/失败数量，不写入网络名、SSID 或 DNS 服务器。
验证：共享面板在 macOS `cargo check --locked --offline -p app-unified --jobs 6` 中完成类型检查，针对变更文件 `rustfmt --check` 与 `git diff --check` 通过；release 构建通过；v58 `.app` 两个 Info.plist、deep strict 签名及 x86_64 主/helper Mach-O 校验通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。Windows provider 与路由仍未 Windows-target 编译或运行；未运行测试、网络清理或 GUI 验收。

2026-11-13 Windows Kudu 注册表清理迁入统一 Material Cleanup：复用 Windows 注册表扫描/修复、Kudu 备份核验、恢复和历史 provider；六类候选展示风险级别，只允许 provider 在扫描时标记为预先可修复的条目参与自动修复。支持扫描/修复取消、分类选择、持久化忽略建议、显式确认、逐项进度和失败详情；取消扫描丢弃部分结果，异常或不完整修复清空旧候选并强制重新扫描。Kudu 历史按类别计数，Automation 仅记录操作摘要，不保存注册表路径和问题文本。
验证：注册表清理模块和 UI `rustfmt --edition 2021 --check`、`git diff --check`、`cargo check --locked --offline -p app-unified --jobs 6`、`cargo build --release --locked --offline -p app-unified --jobs 6` 通过。v60 `.app` 的主/helper Info.plist、deep strict 签名及 x86_64 主/helper Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文件，包仅供本机预览。Mac 主机缺少 Windows Rust target；Windows 专属 provider 接线未完成目标编译或运行，尝试在 macOS 检查 Windows-only crate 只能得到平台标准库/API 不兼容错误，不能作为 Windows 验证。未运行测试、注册表扫描/修改或 GUI 验收。

2026-11-13 Windows Kudu 磁盘分析器迁入统一 Material Cleanup：复用现有 Rust provider，自动读取固定磁盘清单并默认分析系统盘；支持固定盘切换、异步目录扫描/取消、最多三层目录树 treemap 钻取，以及按文件扩展名统计。扫描由 provider 限制为 500,000 个目录项或 120 秒，跳过不可访问目录和重解析点；分析全程只读。UI 使用统一 Material 卡片和主题配色，显示磁盘加载/扫描进度并与其他维护操作互斥。
验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release build、v61 `.app` 打包、主/helper Info.plist、deep strict 签名和 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可证文本，包仅供本机预览。Windows provider 接线未 Windows-target 编译或运行；未运行扫描、测试或 GUI 验收。

2026-11-14 Windows Kudu 磁盘分析器三语本地化：统一 Cleanup 导航摘要、磁盘选择/容量、文件夹与文件类型视图、扫描进度、汇总和空状态现支持简中/繁中/英语；导航摘要与面板说明分开，卷名、目录路径和 provider 诊断保留为动态数据。treemap 缓存会在语言或浅/深主题变化时重建。验证：定向 rustfmt、39 个文案键三语/占位符审计、git diff --check 和锁定离线 macOS cargo check --jobs 6 -p app-unified 通过；未运行测试、真实磁盘扫描、Windows 目标编译或 GUI 验收。

2026-11-14 Windows Kudu 存储历史三语本地化：统一 Cleanup 导航、文件夹/提醒设置、快照状态、分页、对比、导出、删除确认及进度/结果支持简中/繁中/英语；操作摘要在入 Automation 历史前按当前语言本地化且只写通用类别/计数，路径、时间戳和 provider 诊断保持动态数据。验证：定向 rustfmt、93 个文案键三语/占位符审计、git diff --check 和锁定离线 macOS cargo check --jobs 6 -p app-unified 通过；未运行测试、真实存储扫描/删除、Windows 目标编译或 GUI 验收。

2026-11-14 Windows Kudu 文件粉碎页三语本地化：统一 Cleanup 导航摘要、风险与限制说明、选择/取消控件、扫描/覆写进度、扫描/操作结果、路径复核勾选、错误项上限及 Automation 动作/摘要现支持简中/繁中/英语。精确确认短语保持原值，路径、文件名、逐项失败原因作为动态诊断数据，Automation 只记录类型和计数。扫描/覆写/取消/失败清理状态与 provider 身份复核未改变。验证：35 个引用文案键三语和占位符审计、定向 rustfmt、git diff --check 及锁定离线 macOS cargo check --jobs 6 -p app-unified 通过；未运行测试、文件扫描或覆写、Windows 目标编译或 GUI 验收。

2026-11-13 Windows Kudu SSD/NVMe TRIM 面板迁入统一 Material Cleanup：异步读取卷、介质、BitLocker 与 TRIM 状态，支持全部/SSD-NVMe/建议项筛选、逐卷选择、明确确认、逐卷进度/结果及日志查看。每次操作仍由 Windows provider 重新验证固定 SSD/NVMe、TRIM 支持、管理员权限和 24 小时冷却；HDD、可移动盘、介质未知或不可唯一识别的卷不会执行。统一清理互斥锁阻止并行维护；UI 明示 provider TRIM 操作无法取消。
验证：新模块 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 与 release build 通过；v62 `.app` 主/helper Info.plist、deep strict 签名及 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。Windows provider 接线未 Windows-target 编译或运行；未运行 TRIM、测试或 GUI 验收。

2026-11-14 Windows Kudu 磁盘维护三语本地化：统一 Cleanup 页及 TRIM 面板的固定说明、筛选、容量/状态、状态原因、进度、结果、确认与相对时间新增简中/繁中/英语映射；盘符、总线信息及 provider 日志/诊断继续按动态数据展示。按 app-core 的 1 GiB discard 建议阈值选择原因文案，保持原有介质筛选、管理员权限、24 小时冷却、逐卷复核、确认和操作互斥逻辑。验证：定向 rustfmt、67 个引用键三语完整性/唯一性检查、git diff --check 和锁定离线 macOS cargo check --jobs 6 -p app-unified 通过；未运行测试、TRIM、Windows 目标编译或 GUI 验收。

2026-11-13 Windows Kudu 下载目录审查迁入统一 Material Cleanup：异步扫描配置下载目录的顶层普通文件，保留 10,000 项/30 秒上限、类型/年龄/名称筛选、排序分页和位置定位；跳过未完成下载、目录、重解析点、硬链接和 Kudu 排除路径。回收需勾选确认并输入精确短语；provider 重新校验扫描会话、文件身份和排除规则，再通过同卷暂存移入 Windows 回收站。失败时清除先前授权，需重新输入确认。Automation 操作历史只写通用类别与数量，不保存下载路径和文件名。
验证：新模块 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 与 release build 通过；v63 `.app` 主/helper Info.plist、deep strict 签名及 x86_64 Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。Windows provider 接线未 Windows-target 编译或运行；未运行实际扫描/回收、测试或 GUI 验收。

2026-11-13 Windows Kudu 存储历史迁入统一 Material Cleanup：复用既有 Windows provider，跟踪最多 10 个文件夹，保留 90 天快照；支持后台可取消手动采集、应用运行期间空闲且接交流电时的每日采集、增长/剩余容量提醒、分页比较、目录定位、JSON 导出和逐项确认删除。列表、每日检查、动作、比较和采集状态均提供 loading/progress 指示。操作历史仅写通用动作、状态及数量，不保存路径。独立复核锁定比较期间的快照选择，并修正每日采集忙碌时首次进入页面可能错过列表加载的问题。
验证：新模块 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release build，以及 v67 `.app` 的两个 Info.plist、deep strict 签名和 x86_64 主/helper Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。Windows provider 路由未 Windows-target 编译或运行；未运行测试、存储操作或 GUI 验收。

2026-11-13 Windows Kudu 文件粉碎页迁入统一 Material Cleanup：复用既有 Windows provider 扫描用户选择的文件/目录，限制 100 个选择项、100,000 个普通文件和 50 层目录；显示路径与进度，执行前要求逐项复核、勾选不可逆提示并输入精确确认短语。Provider 复验当前扫描会话和文件身份后对普通文件随机数据及零值两遍覆写、删除，再尝试移除身份核验后的空目录。支持取消并提示当前文件可能部分覆写；明确 SSD、写时复制、快照/云同步等不能保证取证擦除。Automation 仅记录通用动作状态和数量，不包含路径；错误详情页面最多显示 100 项。
验证：新面板/接线 `rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6`、release build，以及 v68 `.app` 两个 Info.plist、deep strict 签名和 x86_64 主/helper Mach-O 检查通过。46 个 Cargo 依赖缺少本地许可文本，包仅供本机预览。Windows provider 路由未 Windows-target 编译或运行；未运行测试、文件粉碎操作或 GUI 验收。

2026-11-13 Windows Kudu 卸载残留迁入统一 Material Cleanup：进入标签页后后台扫描已卸载软件残留候选；用户逐项选择并在确认窗口复核路径后才调用既有 Windows provider。扫描与清理继续使用同一 provider 实例维护会话，provider 在回收前复核会话、路径和文件身份，并通过 Windows 回收站处理；UI 明确说明不会裸路径删除。新页采用统一 Material 卡片，扫描和回收期间显示 loading，并与清理/安全操作互斥。
验证：`rustfmt --edition 2021 --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过。本机未安装 Windows Rust target，故 Windows 条件 UI 路由与 provider 接线未目标编译或运行；未运行测试、实际扫描/回收或 GUI 验收。


2026-11-13 Windows C Cleaner Plus 规则空间估算迁入统一 Material Cleanup：复用现有有界只读 estimator，读取 36 条冻结内置规则及保存的启用状态，并通过 Windows provider 读取同一用户配置下的自定义规则；进入标签页自动估算已启用规则，也可估算全量规则或取消。按规则显示文件数、大小、完整/部分/缺失/跳过状态和进度；与其他清理和安全操作互斥。估算不会执行清理，重叠规则可能重复累计。
验证：新面板、清理路由和 Windows provider 文件定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过。当前主机缺少 Windows Rust target，Windows 专属 provider 与路由未完成目标编译或运行；未运行测试、规则目录扫描或 GUI 验收。


2026-11-13 Windows C Cleaner Plus 磁盘空间页迁入统一 Material Cleanup：扫描固定/可移动本机磁盘或用户选择的目录，默认最小 100 MiB、最多显示 200 项；逐项展示路径、文件/目录类型、大小、根目录占比和不可处置原因，支持定位。清理需逐项勾选、确认模式、复核完整路径并输入对应的回收站/永久删除精确短语。继续复用 provider 的扫描会话、FileIdentity、重解析点/硬链接/受保护路径验证和取消；永久删除按文件及目录句柄逐节点处理，失败或取消时保留部分结果并刷新扫描；回收站使用 Shell 路径 API并提示其窄路径竞态。页面提供扫描/处置 loading 与进度，确认期间锁定候选和扫描设置，离开再进入 Cleanup 会刷新候选。
验证：定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过。Windows 目标当前不可用，Windows 条件 provider 接线未完成目标编译或运行；未运行测试、目录扫描、回收站/删除操作或 GUI 验收。


2026-11-13 Windows C Cleaner Plus 下载整理迁入统一 Material Cleanup：复用 `WindowsCCleanerDownloadOrganizer`，进入标签页后只对已存在的本机下载目录尝试自动扫描；可手动选目录，设置最小大小/年龄和是否包含文件夹，按 9 类分类、大小/年龄排序、名称/路径筛选并分页查看最多 500 个顶层候选。支持定位候选、逐项选择和候选复核；移入回收站与永久删除分别要求 provider 定义的精确确认短语，provider 再验扫描会话及候选文件身份。扫描/删除/定位异步执行并显示进度；扫描输入和确认锁定期间的清理模式，删除结果后刷新，删除失败或 worker 异常时丢弃旧候选并重新扫描。Automation 只写模式/数量/状态，不含路径、名称或 provider 错误文本。
验证：新面板与清理路由 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过。当前 MacPorts Rust 安装没有 `x86_64-pc-windows-gnu` 标准库，Windows 条件 UI/provider 接线未目标编译或运行；未运行测试、下载目录扫描/清理或 GUI 验收。

2026-11-13 Windows C Cleaner Plus 软链接迁入统一 Material Cleanup：复用现有 `CcleanerSoftlinkProvider`，保留本机路径自动分析、固定盘一级目录推荐、手动文件/目录与目标目录选择、链接模式、空间/权限/迁移断点分析、精确短语 `MOVE-CLEANER-SOFTLINK` 确认后的迁移、取消后续迁，并允许用户选取历史记录后输入 `RESTORE-CLEANER-SOFTLINK` 精确确认撤销。迁移与撤销完成/失败后刷新历史；每个异步操作独立消息通道，worker 异常退出会撤销过期确认并在迁移/撤销后重读历史。Automation 只记录状态、模式和数量，不记录路径、文件名或 provider 错误文本。
验证：共享面板临时解除 Windows cfg 后通过 `cargo check --locked --offline -p app-unified --jobs 6` 类型检查，恢复 cfg 后常规锁定离线 macOS `cargo check`、面板/清理路由定向 `rustfmt --check` 和 `git diff --check` 通过。主机没有 Windows 标准库 target，Windows provider/路由未目标编译或运行；未运行测试、迁移/撤销操作或 GUI 验收。

2026-11-13 Windows C Cleaner Plus 缓存迁移迁入统一 Material Cleanup：复用现有 `CcleanerCacheMigrationProvider` 和同一 `CcleanerSoftlinkProvider`，支持聊天/浏览器/开发/AI/容器预设分类、最小体积、扫描候选、路径/大小/状态/目标预览、候选选择/全选、资源管理器定位和目标根目录选择。批量执行需复核勾选并输入 `MOVE-CCLEANER-CACHE`，异步支持进度、取消和逐项结果；provider 在迁移每项前重新扫描、验证目标并委托软链接服务处理。单项设置会切换到统一软链接页并预填源路径和对应镜像目标父目录；独立确认后才迁移。筛选/目标/候选选择变化清除旧候选或确认；worker 异常会清空可能过期的候选并要求重新扫描。Automation 只记录通用状态及数量，不写缓存路径、目录名或 provider 错误。
验证：缓存迁移面板和清理路由定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过；临时解除缓存面板的 Windows cfg 后，该共享 UI 模块也通过同一主机 cargo check 类型检查。临时改动已恢复。当前主机没有 Windows Rust 标准库 target，因此 Windows provider 与主路由仍未完成目标编译或运行；未运行测试、缓存扫描/迁移或 GUI 验收。

2026-11-13 Android 使用指引迁入统一 Material 主导航：复用仓库本地 Android 帮助与设置模板，提供 Markdown 帮助渲染、分步 USB 调试连接说明、人工模板复制和用户主动打开 GitHub 问题模板入口。页面不连接 Android、不收集设备数据、不自动填表或提交问题，也不执行手机设置变更。
验证：新面板定向 `rustfmt --check --edition 2021`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过。未构建 release 包、未运行 GUI、未连接 Android 设备或执行手机操作。

2026-11-13 Windows Kudu Malware Protection 面板迁入统一 Rust Security Material 页：保留扫描、隔离区、哈希允许列表、手动 YARA 规则更新、进度/取消和逐项确认；Windows 扫描器与隔离动作继续共用同一个 `WindowsMalwareActionProvider`，由进程内摘要授权登记器连接扫描发现与后续处置。恢复和文件动作仍交由既有 provider 执行路径、哈希、隔离清单检查。Automation 仅写通用动作及结果计数，不记录路径、检测名称、哈希或错误详情。
验证：新面板定向 Rust 2021 格式检查、`git diff --check` 与锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；macOS 主机构建检查也类型检查了共享 UI。当前 Rust sysroot 仅含 macOS 标准库，Windows provider/路由未 Windows-target 编译或运行。未运行测试、规则更新、扫描、隔离/恢复、release 构建或 GUI。Kudu 完整扫描覆盖声明仍为 false，旧 `app-ui` 实现暂留待全工程 parity audit。

2026-11-13 Kudu 控制台资源摘要迁入统一 Material 工作页：设备概览内新增 Overview/Kudu dashboard 并列视图。仪表板复用统一 Rust 监控快照显示 CPU、内存和系统盘容量，按 Windows `SystemDrive` 或 Unix 根挂载点匹配系统盘；Defender 状态沿用现有异步只读 provider。首屏资源/防护数据未返回时显示 loading，提供显式刷新，不执行设备或系统写入。
验证：仪表板模块定向 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline -p app-unified --jobs 6` 通过。全仓 `cargo fmt --all --check` 报告多处既有无关文件格式差异，未自动重排这些文件。未运行测试、GUI、Windows/Linux target 构建或真实采样。共享 Defender provider 未提供活动威胁数；启动项待复核数、累计清理记录尚未接入；旧 collector 的可用更新计数本身未赋值，以上仍作为迁移缺口。

2026-11-13 统一 UI 主题和语言基线：沿用 egui + `app-material` Material 风格；主题选择支持跟随系统、白天/浅色、黑夜/深色，启动时读取操作系统主题偏好，同时为 Light/Dark 注册两套 Material visuals，以便系统主题切换动态更新。语言支持简体中文、繁体中文和英语；当前三语字典已接入应用顶栏、主导航和 Kudu 控制台，其他功能页文案继续逐步本地化。侧栏导航显式使用左对齐布局。主题/语言偏好保存到 macOS Application Support、Windows APPDATA/LOCALAPPDATA 或 Linux XDG_CONFIG_HOME/用户配置目录，设置文件设 8 KiB 上限并在 Unix 使用当前用户权限。
验证：`app-material`、用户偏好模块和仪表板模块定向 rustfmt 检查、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过。未运行测试、GUI、操作系统主题变更、持久化 UI 交互或 Windows/Linux target 构建。全仓格式检查的既有差异保持未改。

2026-11-13 Android 设备页三语本地化：ADB 候选来源/可用状态、设备连接状态、读取状态摘要、加载提示和通用错误均改为简体中文/繁体中文/英语字典。未改动候选路径、serial 生命周期或设备操作流程；长篇 Android 帮助指南及复制模板随后单独完成三语资源迁移。
验证：Android 设备页与语言字典定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；保留既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility warnings。未连接 ADB/设备，未运行测试、GUI 或 Windows/Linux target 构建。

2026-11-13 Android 帮助页与剪贴板模板三语本地化：按当前语言选择简体中文、繁体中文或英语本地 Markdown 资源；连接步骤、隐私提示、反馈入口等 UI 字符串也进入三语字典。复制动作只在用户点击后写入系统剪贴板，复制内容随当前语言切换。CLI 命令代码块跨语言逐字一致；三种人工操作提示均保留非自动联网/设备操作、拒绝敏感信息、逐步确认和不宣称实机验证等约束。
验证：Android UI/语言模块定向 rustfmt、`git diff --check`、资源结构/代码块一致性检查、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过。未运行测试、GUI、剪贴板交互、ADB/设备访问或 Windows/Linux target 构建。

2026-11-14 BeagleX 桌面性能浮窗迁入 Rust Monitoring：新增 egui 透明固定视口，显示 CPU、内存使用率与聚合网络收发速率；网络速率未知时显示 `--`。偏好写入统一 UI JSON；仅当 Rust 偏好缺少浮窗字段时，从 macOS 旧 UserDefaults 导入 `BeagleX.desktopOverlayEnabled`。启用浮窗后，即使监控页暂停自动刷新，指标仍按现有 5 秒采样周期更新。macOS 通过 `objc2-app-kit` 0.3.2 配置无焦点、置顶、穿透鼠标、跨 Spaces、stationary/ignore-cycle 和主屏右上角位置；该绑定 crate 许可为 Zlib OR Apache-2.0 OR MIT，未复制或修改上游实现。Windows/Linux 采用 egui/winit 视口；Wayland 不支持该 API 的程序化位置，窗口管理器对置顶/穿透行为未实机验证。
验证：新增 Rust 模块定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 在 macOS 通过，输出仅保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。当前 sysroot 仅安装 `x86_64-apple-darwin`，Windows/Linux target 构建、旧 macOS UserDefaults 导入、浮窗 GUI/Spaces/焦点/鼠标穿透及测试均未验证。旧 Swift 浮窗继续保留，待全工程 parity audit 完成后再退役。

2026-11-14 BeagleX 智能进程建议迁入统一 Rust Monitoring：从完整 Rust 进程快照筛选最多五个当前用户进程，排除系统 PID 和应用自身，要求开始时间有效且运行至少一小时、内存不少于 400 MiB、CPU 有限并低于 2%，按内存从高到低排序。建议只显示，不自动操作；点击后复用既有终止确认和 provider，执行前重新核对 PID、开始时间、名称及当前用户所有权，沿用 Unix SIGTERM/Windows 强制终止分支。历史 24 小时内存图已在 Automation，不重复保存。建议、空态及复核/丢失未保存工作的说明已接入三语字典。
验证：定向 rustfmt（`monitoring.rs` 使用 `skip_children=true`，避免改写其平台子模块）、`git diff --check` 和锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；仅保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。当前 sysroot 仅有 macOS target；未运行测试、GUI、实时建议扫描或进程终止，Windows/Linux target 未验证。

2026-11-14 系统信息卡迁入 Rust Monitoring：新增 Mac `hw.model` 型号读取，系统版本和运行时间通过共享 `sysinfo` 采样；处理器名称与逻辑核心数复用已有 Rust snapshot。Material 卡片和运行时间单位均支持简中、繁中、英语。UI 基线仍为 egui + `app-material`，支持跟随系统/白天/黑夜主题；侧栏使用 `Layout::top_down(Align::Min)` 明确左对齐。
验证：变更文件定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；输出保留既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、主题切换、系统信息实时读取或 Windows/Linux target 编译。

2026-11-14 已安装应用页、集合选择器和 macOS 移除审核面板三语文案：标题、返回/刷新/移除入口、筛选、扫描与更新加载状态、Sparkle/Homebrew Cask 检查结果、版本/来源、集合操作、残留类别/原因、移入废纸篓前的警告和结果计数均读取简中/繁中/英语文案；应用枚举、集合保存、残留复核和确认后的废纸篓操作逻辑不变。集合/应用名称、路径、版本及 provider 诊断仍原样显示；macOS 卸载历史面板随后完成单独三语本地化。
验证：三个 applications UI 源文件定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline -p app-unified --jobs 6` 通过；既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility warnings 不变。未运行测试、GUI、真实卸载、软件更新或 Windows/Linux target 构建。

2026-11-14 macOS 最近卸载历史面板三语本地化：标题、说明、刷新/加载/空态、忘记历史、可用项目还原、废纸篓可用状态、未知版本回退及操作结果提示根据当前语言显示。已知固定 Trash/目标安全原因和历史中保存的固定残留类别名复用统一字典翻译；应用名、原始路径和动态系统/provider 错误继续原样显示。成功/部分成功通知由结构化数据格式化，自动化历史事件维持原有英文摘要格式。恢复范围、所有权检查、路径约束、冲突不覆盖与管理员授权边界未更改。
验证：卸载历史、Applications UI 和复用的 residual 文案 helper 定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility warnings。未读取/忘记/恢复真实记录，未运行测试、GUI或 Windows/Linux target 构建。

2026-11-14 Rust Automation 内存页三语本地化：阈值设置、24 小时内存/进程历史标题与摘要、图表标签、告警等级及由 Rust 生成的固定内存占用提示、空态和清理确认窗口使用当前语言。已保存告警数据格式、阈值归一化与偏好写入、告警采样、手动/自动清理授权和执行流程均未改变；仅对严格匹配旧格式的告警句子渲染翻译。跨功能自由文本操作历史与动态错误仍原样显示，Windows 计划清理/游戏模式子面板需后续分别本地化。
验证：`memory_automation_ui.rs` 与 `memory_automation.rs` 定向 rustfmt、语言字典引用键静态核对、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 通过；只保留既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility warnings。未运行测试、GUI、清理操作或 Windows/Linux target 编译。

2026-11-13 Android ADB 发现与设备列表首片迁入统一 Rust Material UI：`app-integration` 现在跨平台编译 ADB provider 与通用进程执行器，`app-unified` 提供 Android 设备页；ADB 版本候选扫描和 `adb devices -l` 异步执行，用户必须手动选 ADB 候选后才读取设备列表。枚举前会用已选路径重新校验版本，路径变化或候选失效时失败，不会回退到其他候选。Windows 仍使用原系统进程日志和管理副本校验；共用执行器的 SHA-256 校验改为 `sha2` 流式实现，macOS/Linux 不依赖 Windows 平台 crate。候选路径和错误诊断不显示；设备 serial 仅留在当前进程供用户明确选择已授权设备，列表最多投影 256 条脱敏型号/连接状态，不写设备或持久化。
续迁入只读设备检查：按所选设备与同一 ADB 绝对路径重新枚举并建立严格路径会话，调用 `AndroidDiagnosticsProvider` 读取有限设备属性、锁屏三态、插电常亮值、开发者选项和本地配方匹配。候选扫描与设备操作异步、可取消；离开页面会取消活动任务并清空候选、设备及摘要内存状态，用户更换 ADB/设备选择时旧摘要清除。摘要不含 serial。未迁入完整 status snapshot、组件/通知/备份工作流，未读取页面层级或执行设备写入。
验证：锁定离线 `cargo check --jobs 6 -p app-integration` 与 `cargo check --locked --offline -p app-unified --jobs 6` 通过；新 Android 面板、ADB provider 和进程执行器定向格式化，`git diff --check` 通过。检查输出保留了仅被 Windows Android 回滚路径使用的恢复辅助方法 dead-code 警告；当前主机只有 macOS Rust target，未验证 Windows/Linux 目标、真实 ADB/设备、GUI、测试或 release 包。Android 主界面仍未达到功能 parity，旧 `app-ui` 入口继续保留。

2026-11-14 AndroidAdCleaner 版本检查迁入统一 Material Android 页：只有用户点击后才依次查询最多两个固定 HTTPS 来源；版本基线为 0.3.1，发现更新时仅链接到固定官方版本页面，不下载或安装。Windows 保留 WinHTTP；macOS/Linux 运行时探测固定路径的 curl，禁用用户配置、不经 shell、限制 HTTPS 重定向、8 秒超时和 64 KiB 响应。页面披露远端可能看到公网 IP，不发送设备/电脑/安装标识；取消或离开页面会取消请求。状态、加载、错误、隐私说明与版本结果支持简中/繁中/英语，并沿用 egui + app-material 的系统/白天/黑夜主题及左对齐侧栏基线。操作历史只写通用成功/失败状态。
验证：定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 在 macOS 通过。未运行测试、GUI、网络请求或 curl 实际行为；Windows/Linux 目标构建未验证，现有其它页面仍需继续三语本地化。

2026-11-14 Android 当前页面开关扫描迁入统一 Material 页：用户手动启动后，按固定已选 ADB 路径重新验证同一台已授权设备，再调用既有跨平台 `AndroidDiagnosticsProvider::ui_scan`。provider 只在解锁且前台窗口归属稳定时滚动已识别的应用纵向列表，最多 60 屏，不点击控件或修改设置；手机停留在扫描位置。标签/开关状态只暂存于页面内存，切换设备或离开页面时清除；结果遵守 128 项/32 KiB 上限，操作历史只记录完成类别、屏数与开关数量。扫描/loading、隐私提示、结果及通用错误支持简中/繁中/英语。
验证：Android 面板定向 rustfmt、`git diff --check`、锁定离线 `cargo check --locked --offline -p app-unified --jobs 6` 在 macOS 通过。未连接 Android、未执行页面滚动、未运行测试或 GUI；Windows/Linux target 与跨平台实际行为仍待验证。旧 `app-ui` 组件清理、通知渠道、备份及快应用完整工作流仍需迁入统一 UI。

2026-11-14 Android 备份存储边界跨平台化：新增按功能归组的 app-android-backup crate，由共享 app-integration::AndroidBackupProvider 暴露备份创建、读取、列表、验证、导出、删除和打开目录能力，并移除 fixed-policy AndroidCleanupScanner 的 Windows 编译门槛。Windows 路径仍为 %LOCALAPPDATA%/AntiDefender/Android/backups，app-platform-windows 保留 WindowsAndroidBackupStore 兼容别名；macOS 使用 ~/Library/Application Support/AntiDefender/Android/backups，Linux 使用 $XDG_DATA_HOME/AntiDefender/Android/backups，未设置时回退 ~/.local/share/AntiDefender/Android/backups。Unix 备份目录及暂存目录限制为当前用户，备份清单及导出文件以 owner-only 权限新建；ID/清单校验、大小限制、暂存提交、不覆盖和路径链接检查保留。旧版 AndroidAdCleaner 的备份发现/读取仍限 Windows。
验证：定向 rustfmt、git diff --check 与锁定离线 cargo check --locked --offline --jobs 6 -p app-unified 在 macOS 通过。最终检查未产生新备份 crate 警告；仅保留已有 Android recovery dead-code 与 block 0.1.6 future-incompatibility 警告。另尝试在 macOS host 直接检查 app-platform-windows，但该 Windows 专用 crate 的多个模块引用 Windows 标准库/API，且 host cfg 下暴露了既有模块编译错误；此结果不能验证 Windows 目标。当前 sysroot 仅包含 macOS target，Windows/Linux 目标编译、真实文件权限、备份增删/导出及目录打开行为未验证；未运行测试、UI 或设备操作。旧 app-ui Android 面板及其备份/组件操作入口仍保留，统一 Material UI 迁移待续。

2026-11-14 Android 固定策略组件扫描迁入统一 Material 页：新增独立 AndroidCleanupPanel，只在用户点击后用已选 ADB 候选路径复核同一台授权设备，再调用 AndroidCleanupScanner 读取内置策略中已安装组件的挂起与运行状态。扫描只读，不显示清单外包，不提供勾选或设备写入；未通过挂起验证的组件明确标为仅查看。页面显示加载/取消和有界列表，切换设备、ADB 候选或离开页面会取消并清除结果；固定组件名、类别、状态支持简中/繁中/英语。
验证：Android Cleanup/Device UI 与语言字典定向 rustfmt、git diff --check、锁定离线 cargo check --locked --offline --jobs 6 -p app-unified 在 macOS 通过；仅保留既有 Android recovery dead-code 与 block 0.1.6 future-incompatibility 警告。未运行测试、GUI、ADB/Android 设备或组件操作，Windows/Linux target 未验证。


2026-11-14 Android 组件状态备份面板迁入统一 Rust Material 页：新增异步创建与读取入口，均在操作前按精确 ADB 候选路径重新核对所选授权设备。创建流程在同一设备会话锁内读取固定策略中已验证组件的启用/挂起状态并写入本地清单，跳过未知或未验证状态；列表只核验最近 200 个本机记录的设备身份，仅显示当前设备匹配项，最多展示 10 条，不披露其他设备备份。扫描、列表和创建都有 loading/取消/通用错误状态；切换设备/ADB 候选或离开页面时取消并清空，且与其他设备操作串行。面板标签支持简体中文、繁体中文和英语。
验证：定向 rustfmt、`git diff --check`、14 个备份界面三语键静态核对和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；检查保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。备份目录枚举支持取消并受现有 20,000 项上限约束。未运行测试、GUI、ADB/Android 设备操作或 Windows/Linux target 构建。


2026-11-14 Android 固定策略组件挂起预览与执行迁入统一 Rust Material 页：组件扫描结果只允许选择固定策略已验证、当前明确启用的条目；重新复核所选 ADB 路径和设备后生成绑定当前设备的变更计划，展示组件状态、MSA 联网影响、警告及跳过数量。用户必须勾选确认，provider 才会在同一设备会话锁内重新核验计划、先写入可恢复备份，再逐项挂起并复读状态；完成后重新扫描组件。页面支持异步 loading/取消，切换 ADB/设备或离开页面会清空计划并取消任务，所有新提示均支持简中/繁中/英语。旧 Android 面板中的备份恢复预览、通知渠道、快应用和旧备份导入仍待迁移。
验证：定向 rustfmt、`git diff --check`、38 个组件面板三语键静态核对和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、ADB/Android 设备操作或 Windows/Linux target 构建。


2026-11-14 Android 设备绑定组件备份恢复预览迁入统一 Rust Material 页：当前设备核验通过的备份条目提供“预览恢复”，使用所选 ADB 路径再次确认设备，并由 AndroidCleanupScanner.plan_restore 校验备份身份与当前组件状态，展示每项挂起/恢复差异、来源备份及可支持的 MSA 网络状态。执行需明确确认；沿用 apply_plan 在同一设备会话锁中复核计划、先备份手机当前状态、再逐项恢复并复读验证，完成后刷新组件状态。切换设备或离开页面会取消预览/执行并清除计划；按钮、预览、确认、loading 和错误支持简中/繁中/英语。该入口只恢复组件挂起与受支持的 MSA 联网记录，插电常亮等其他清单项会提示跳过；独立插电常亮恢复、旧版 suspended.txt/legacy 备份导入、通知渠道与快应用流程仍待迁移。
验证：定向 rustfmt、`git diff --check`、组件/备份新 UI 翻译键三语静态核对及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、ADB/Android 设备恢复或 Windows/Linux target 构建。

2026-11-14 Android 插电常亮单项备份恢复迁入统一 Rust Material 页：同设备已核验备份只有在清单明确包含 `StayOnWhilePluggedIn` 时才显示单项恢复入口。后台预览复核所选 ADB 路径、授权设备、备份归属和当前值；执行前用户需确认，provider 再次验证计划与来源记录，若值需变化则先创建当前值备份、写入目标值并复读，异常时沿用既有回滚逻辑。不发送 HOME、不恢复其他设置；切换设备/ADB 或离开页面会取消并清除计划，计划确认期间锁定其他 Android 设备任务。AndroidFinalizeProvider 改为 app-integration 跨平台导出；同时将备份条目数文案从“组件状态”修正为通用“备份记录”。新文案支持简中、繁中和英语。
验证：新增恢复面板、Android backup/device 面板和语言字典定向 rustfmt、`git diff --check`、12 个新恢复键三语静态核对及 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过。编译保留 Android recovery 路径 dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、ADB/Android 实际恢复或 Windows/Linux target 构建；旧 app-ui 仍保留开发者选项/调试关闭与返回桌面收尾流程。

2026-11-14 Windows Android 旧版 suspended.txt 恢复迁入统一 Material 页：Windows 备份面板复用跨平台 rfd 文件选择器；后台仅允许从当前用户 `%APPDATA%/AndroidAdCleaner/backups` 下已识别的普通备份目录读取普通 `suspended.txt`，复核路径/文件身份并遵守 64 KiB 与 128 包上限，原文件不变。`AndroidCleanupScanner::plan_restore_legacy` 仍只将当前固定策略中允许且已挂起的组件列为恢复项；未绑定设备的来源需用户明确确认属于当前手机，MSA 原联网状态未知时跳过并保持联网设置。执行沿用共享 `apply_plan`，复核设备/状态、先保存当前状态备份再恢复并验证。跳过原因、来源/风险提示、loading 和错误支持简中/繁中/英语。此来源目录是 Windows 旧版应用专属，其他平台不显示导入入口。
验证：本次 Android provider/UI 和语言模块定向 rustfmt、`git diff --check`、24 个新导入/跳过详情翻译键三语静态核对、`cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过。输出保留 app-integration Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示；Windows 目标标准库不可用，Windows 条件编译分支未目标编译。未运行测试、GUI、读取本机旧文件或操作 Android 设备；旧 app-ui 的备份盘点、其他类型导入仍待迁入。

2026-11-14 Hosts 页面三语本地化：标题、说明、预览/完整性/应用流程、摘要、冲突列表、确认对话框、常见错误及 macOS/Linux/Windows DNS 结果接入简体中文、繁体中文和英语字典。路径、哈希及底层系统错误保留原始诊断；Hosts 预览复核、管理员确认、备份、原子替换、写后校验和 DNS 刷新行为未改变。
验证：Hosts UI 与语言字典定向格式检查、翻译键/占位符静态核对、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI、Hosts 下载/写入或 Windows/Linux target 构建。

2026-11-14 Android 开发者选项与调试关闭迁入统一 Material 页：新增异步预览及显式确认操作，重新核对选中 ADB/设备和无线调试、开发者选项、USB 调试状态，按无线调试→开发者选项→USB 调试顺序关闭；沿用 provider 的设备身份绑定、写后复读与前序设置回滚。USB 调试最后关闭时可能断开 ADB，结果按已确认/部分/未确认展示；取消或失败时提示手机端复查。Automation 只保存完成/部分/失败摘要，不含 serial 或路径。`plan_finish/apply_finish` 当前没有 UI 调用，本次不引入返回 HOME 操作；单项插电常亮恢复仍不发送 HOME。
验证：Android UI 与语言模块定向 rustfmt、三语键/占位符静态核对、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI、ADB/Android 设备操作或 Windows/Linux target 构建；旧 `app-ui` 保留供后续 parity audit。

2026-11-14 Rust 启动项页面三语本地化：统一 egui + app-material 启动项页的 Windows、macOS、Linux 标题、说明、统计、筛选、来源/影响标签、操作按钮、确认说明、启动性能数据和通用操作结果现依共享语言偏好显示简中、繁中或英语。条目名、命令、路径及 provider 动态警告/错误保留原样，启动项扫描、平台选择、确认门槛、系统变更、授权和 Automation 写入流程不变。
验证：定向 rustfmt、105 个引用键及 10 组动态模板占位符静态核对、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI、启动项扫描/修改或 Windows/Linux target 构建。

2026-11-14 Rust Windows Game Mode 页面三语本地化：18 项服务、进程、内存、系统与网络选项的名称和说明、分类、自动启用/恢复、进程清单编辑、风险确认、恢复状态、操作摘要及固定配置/快照校验错误现根据共享语言偏好显示简中、繁中或英语。进程名、时间和动态 provider 错误/恢复详情保留原样，Automation 历史继续采用现有稳定英语事件格式；配置结构、进程检测、互斥、快照恢复和 Windows 操作逻辑未变。
验证：定向 rustfmt、95 个引用键与 6 组模板占位符静态核对、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI、Windows 操作或 Windows target 构建。

2026-11-14 Rust Windows 计划清理面板三语本地化：表单、触发器/星期标签、清理功能、删除方式、旧任务迁移复核、任务/日志摘要、通用操作通知及固定表单错误支持简中/繁中/英语；任务名称、调度器状态与动态结果、路径、文件名和日志内容保留原样，Automation 历史继续保存稳定英文事件格式。仅本地化展示层，授权短语、任务配置、CLI/provider 调用、确认门槛和调度行为均未改变。
验证：定向 rustfmt、66 个引用键与动态模板占位符三语静态核对及 `git diff --check` 通过；锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。计划清理面板受 `cfg(windows)` 保护，本机没有 Windows Rust target，因此该面板未进行 Windows 类型检查；未运行测试、GUI、任务计划程序操作或清理任务。

## 2026-11-14 Unified RAR reader

- The Rust Archives page now previews and extracts single-volume RAR files through `rars` 0.12.4, including header and member encryption when the user enters a password. Parse headers are capped at 200,002 entries and 16 MiB; output and decoder resources retain explicit size/workspace limits. Extraction revalidates entries and paths, rejects duplicate or unsafe names, symlinks/redirections and special filesystem metadata, creates files exclusively, reports progress, and passes cancellation to the reader.
- Encrypted, split, and multi-volume archives are rejected. Legacy names that cannot be represented safely as Unicode are rejected instead of guessed. The three-language archive description and failure messages were updated. `rars` is Apache-2.0 with writer/parallel/recovery/encryption features disabled; its source and license are recorded in `LICENSES/ThirdPartyNotices.md` and `LICENSES/third-party/`.
- Targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, archive extraction, GUI, or Windows/Linux target/runtime validation was run.


2026-11-14 Rust Finder 卸载接收端迁移：统一 Rust macOS `.app` 注册 `osxutility://` scheme，通过 AppKit `openURLs` 接收 Finder 请求，并转入已有 Material 卸载审阅页。请求上限为 32 个路径，只接收 `/Applications` 或用户 `~/Applications` 直接子级、经过 `symlink_metadata` 和 canonical parent 复核的 `.app` 目录；页面范围收窄到所选应用；路径逐项重新验证，失效路径不会阻断其他有效项；若清单无法重新验证部分已接收请求，页面显示跳过数量。卸载后依据最新清单收缩请求范围。每项仍需单独查看残留并确认，全部处理完显示可刷新完整清单的状态。自定义 AppKit delegate 保留并转发 winit 的启动/终止 delegate 回调。Swift Finder Sync `.appex` 本体和在 Rust bundle 中构建/嵌入扩展仍待迁移；本次没有 Finder、打包运行或实际卸载验证。定向格式检查、plist XML 解析、四条 Finder 文案键三语静态检查、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6` 通过；没有运行测试或 Windows/Linux 构建。

2026-11-14 Rust Finder Sync 扩展迁移：新增独立 Rust `MH_EXECUTE` target，通过 `objc2-finder-sync` 0.3.2 实现 Finder 右键菜单、受监控应用目录和 `osxutility://uninstall` URL 转交，并使用 Foundation `NSExtensionMain` 启动。菜单仅接受 `/Applications` 和用户 `~/Applications` 直接子级 `.app`，目标超过 32 项时显示禁用提示；菜单文案按 macOS 简体中文、繁体中文或英语 locale 选择。Rust macOS packaging script 将 `.appex` 嵌入主程序、检查扩展二进制类型和架构覆盖，并应用沙盒 entitlement；旧 SwiftUI app 的 Xcode 扩展 target 为保持 legacy entry 暂留。依赖许可证选择 MIT，许可证文本与来源记录在 `LICENSES/ThirdPartyNotices.md` 和 `LICENSES/third-party/`。
验证：定向 `rustfmt --check`、打包脚本 `bash -n`、`git diff --check`、锁定离线 `cargo check --jobs 6 -p finder-uninstall-extension` 和 Release build 通过。打包后的 `.appex` 为 x86_64 Mach-O executable，Info.plist 通过检查，包含 Finder Sync extension point/principal class 和 sandbox entitlement；扩展、主程序架构一致，父 `.app` 的嵌套签名验证通过。Release `.app` 位于 `dist/OSXUtility-Unified-Release-2026-11-14-Finder-Rust.app`；license collector 报告 46 个依赖包缺少本地许可证文件，bundle 仅供本地预览。实际 Finder 回调、系统设置启用、`NSExtensionMain` 运行时加载、URL 打开和卸载 UI 尚未验收；没有运行测试或其他平台构建。

2026-11-14 Rust 下载系统通知偏好：统一 egui 顶栏增加下载完成/失败通知开关，随现有 UI 偏好原子写入设置文件，并提供简中/繁中/英语标签和说明。旧设置文件未包含该字段时默认开启，保持此前通知行为；关闭时只跳过桌面通知队列，下载事件历史和刷新逻辑不变。统一通知中心和其他通知来源尚未迁移。
验证：锁定离线 `cargo check --jobs 6 -p app-unified`、Release build、`.app` 打包和嵌套签名验证、`git diff --check` 通过。全包 rustfmt 检查发现 `main.rs`、语言表和下载 UI 中已有大量格式差异，本次没有重排无关代码；未运行测试或通知 UI 验收。

2026-11-14 Rust Archive Finder 文件打开：Rust macOS `.app` 按统一归档解析器支持范围声明 Launch Services 文档类型，ISO 使用 Alternate rank；补充 XZ 与 TAR Brotli/Snappy 复合扩展 UTI，不注册仍未迁移的 LRZIP、ZIPX、Apple Archive 或 WIM。AppKit `application:openFile:` 和 `application:openFiles:` 接受对应归档文件，最多 16 个去重路径按请求顺序共用一个队列；Rust Material Archives 页显示队列数量，可手动打开下一项，成功解压后自动切换到下一项。打开文件只触发预览，不自动解压；原 `osxutility://` 卸载 URL 路由保留。
验证：定向 `rustfmt --check`（Finder delegate、归档解析及 Archives UI/语言表）、`bash -n scripts/package_unified_macos.sh`、`git diff --check`、锁定离线 `cargo check --jobs 6 -p app-unified`、Release build 和 macOS `.app` 打包通过。主程序和 Finder 扩展均为 x86_64；19 个归档/ISO UTI、11 个 imported UTI 声明通过 plist 内容检查；主 `.app`、Finder `.appex` 和菜单栏 helper 的嵌套签名验证通过。`main.rs` 全文件 rustfmt 检查仍会报告本次区域以外的历史格式差异，未做全文件重排。未运行测试、Finder 回调、Launch Services 实际分派、预览/解压 UI 或 Windows/Linux 目标构建。license collector 报告 46 个依赖缺少本地许可证文件，此 bundle 仅供本地预览。

2026-11-14 Windows 防火墙审计页三语言补全：统一 Security 卡片标题、扫描状态、风险/程序筛选、规则问题、规则范围字段、批量选择、禁用/删除确认和 Automation 历史摘要现由统一语言表提供简中/繁中/英语。规则数据及 provider 诊断保持原样。`cargo check --locked --offline --jobs 6 -p app-unified`、该页面和语言表的定向 `rustfmt --check`、68 个语言键/占位符静态核对及 `git diff --check` 通过（macOS 主机共享代码）；未运行测试、Windows 构建、防火墙扫描/变更或 UI 验收。

2026-11-14 Windows Kudu Cloud CVE 面板三语言补全：Security 页标题、说明、严重度筛选与徽标、查询忙碌/加载、结果计数、空状态、分页、已安装/修复版本、发现/扫描时间、NVD 链接和软件更新跳转均使用统一语言表；漏洞描述、软件名、版本值、CVE 编号及云端诊断保持原始值。锁定离线 macOS `app-unified` 检查、该页和语言表定向格式、28 个语言键/占位符核对、`git diff --check` 通过；未运行测试、Windows 构建、云端查询或 UI 验收。

2026-11-14 Windows App Privacy History 面板三語言補全：掃描/忙碌狀態、攝影機/麥克風/位置篩選、能力摘要、授權與記錄狀態、應用程式類型、存取時間標籤、分頁及空狀態均使用共享簡中/繁中/英語詞條。帳戶名稱、應用識別、時間值和 provider 動態診斷保持原樣；掃描讀取和開啟 Windows 設定的行為不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、39 個引用鍵三語與佔位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、隱私歷史掃描或 Windows target 建置。

2026-11-14 Windows Privacy Shield 面板三語言補全：掃描進度、隱私評分、8 類別摘要、保護/恢復控制、管理員與未知狀態提示，以及 57 項固定策略的名稱和說明均支援簡中/繁中/英語；搜尋可比對目前語言及原始目錄文字。系統/provider 動態診斷保持原樣，Automation 歷史事件格式不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、146 個面板/策略詞條三語與占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Windows 隱私掃描/變更或 Windows target 建置。

2026-11-14 Windows Kudu 威脅監控三語言補全：監控標題、掃描頻率和連線提示、黑名單版本、最近掃描時間、TCP/DNS 摘要、空狀態和表格欄位使用簡中/繁中/英語；雲端提供的警報文字、網域、位址、規則與時間值保持原樣。掃描間隔、Cloud 連線門檻、共享 Agent 和提示時間不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、28 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、即時 Cloud 連線、威脅掃描或 Windows target 建置。

2026-11-14 Kudu Cloud 洩露監控面板三語言補全：連線狀態、隱私/載入提示、訂閱與額度訊息、電子郵件管理、篩選/排序、事件數量、確認控制和固定驗證錯誤支援簡中/繁中/英語。敏感事件使用本地化通用標題；provider 提供的事件詳細資料、地址和服務錯誤保持原樣。僅調整展示與固定用戶端訊息；工作階段記憶體範圍、明確提交郵件、連線/訂閱門檻、排序、分批確認和遠端 provider 呼叫不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、51 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、即時 Cloud 請求、郵件變更、事件確認或 Windows target 建置。

2026-11-14 Kudu Cloud 連線卡片三語言補全：連線狀態、API 金鑰輸入、關聯/重新連線/解除關聯控制與確認、威脅共享揭露、本機通知偏好、載入/儲存狀態及洩露監控隱私說明支援簡中/繁中/英語。裝置 ID、時間、Cloud/provider 診斷和密鑰值保留為資料或原始診斷；密鑰仍只在密碼欄位顯示。關聯、重連、解除關聯、偏好持久化/回滾、威脅 Agent 門檻和 Automation 歷史格式不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、40 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、即時 Cloud 連線、密鑰提交、關聯/解除或偏好變更，也未執行 Windows target 建置。

2026-11-14 Windows 安全定義更新面板三語言補全：更新流程說明、Defender 略過、簽章來源選擇器、UNC 路徑標籤、進度/取消控制、狀態摘要、元件名稱及固定錯誤支援簡中/繁中/英語；provider 訊息、診斷細節和命令輸出保持原樣。更新順序、Windows 提權檢查、略過 Defender 的語義、取消、輸出長度限制和 Automation 事件格式不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、27 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、更新/取消操作或 Windows target 建置。

2026-11-14 Windows rootkit 啟發式稽核面板三語言補全：唯讀說明、執行提示、掃描/載入狀態、摘要數量、結果狀態、五類檢查與五種發現、空/不可用狀態、結果訊息、固定錯誤和已知發現描述範本支援簡中/繁中/英語。處理程序 ID、服務/啟動項名稱、Hosts 行、驅動名稱、路徑及 provider 診斷保留為資料。500 項顯示上限、背景掃描、Windows provider、警示/風險顏色和 Automation 事件格式不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、36 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Windows 稽核或 Windows target 建置。

2026-11-14 Windows YARA-X 面板三語言補全：掃描/路徑控制、載入/取消狀態、掃描統計、結果狀態、匹配數提示、執行階段/規則更新控制、元件標籤，以及 Rust provider 回傳的固定成功/部分/失敗訊息支援簡中/繁中/英語。規則名稱、路徑、版本、命令輸出及動態診斷保留為資料。掃描/規則更新 provider、300 項顯示上限、12,000 字元輸出上限、取消、驗證和 Automation 事件名稱/歷史保持不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、49 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Windows 掃描/更新/取消或 Windows target 建置。

2026-11-14 Windows 引擎偏好面板三語言補全：掃描/套件管理員預設值、就緒狀態刷新控制與摘要、儲存/載入狀態、暫停提示和固定錯誤支援簡中/繁中/英語；掃描器就緒細節和套件管理員診斷保持 provider 資料。已儲存的偏好值、預設選擇、非同步持久化與回滾、就緒狀態刷新流程，以及軟體包/卸載操作門檻不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、21 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Windows 設定變更、就緒刷新或 Windows target 建置。

2026-11-14 Windows 組合安全掃描面板三語言補全：引擎選擇、Defender 掃描層級/進階選項、定義更新策略/來源、自訂路徑控制、進度階段、結果/狀態摘要、更新步驟、保留項目數和固定組合掃描結果/錯誤支援簡中/繁中/英語。動態引擎訊息、路徑、發現項和 provider 診斷保持原樣。引擎順序、系統管理員要求、先更新再掃描策略、Defender 修復設定、取消、進度事件、100 項顯示上限和 Automation 歷史保持不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、79 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Windows 掃描/更新/取消或 Windows target 建置。

2026-11-14 Windows Defender 操作面板三語言補全：掃描層級/選項、簽章來源、進度/狀態摘要、12 種管理命令、確認與安全提示、結果摘要、固定掃描訊息和固定管理驗證錯誤支援簡中/繁中/英語。PowerShell/provider 診斷與命令輸出保持原樣。掃描設定、Defender 命令參數、套用/確認要求、取消、唯讀/變更狀態門檻、輸出長度限制和 Automation 操作名稱/歷史保持不變。鎖定離線 macOS `app-unified` 編譯、定向 rustfmt、90 個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Defender 掃描、簽章更新、管理命令或 Windows target 建置。

2026-11-14 Windows Defender 狀態卡片三語言補全：刷新/載入標籤、服務/防毒/即時防護狀態、簽章版本和最近快速/完整掃描時間支援簡中/繁中/英語；provider 不可用原因與版本值保持為資料。狀態刷新時機、首次延遲讀取和唯讀行為不變。鎖定離線 macOS `app-unified` 編譯、八個詞條三語/占位符靜態核對及 `git diff --check` 通過；未執行測試、GUI、Defender 狀態刷新或 Windows target 建置。

2026-11-14 ClamAV 安全頁三語言補全：官方與 TwinClams 簽名更新、定時掃描控制、目標掃描、狀態/摘要、威脅列表和隔離確認視窗支援簡中/繁中/英語；路徑、威脅名稱、ClamAV 輸出和 provider 錯誤保持為資料。掃描/排程、BSD 授權來源連結、50 項威脅顯示上限、隔離前重掃及文件指紋/路徑複核、操作互斥門檻不變。鎖定離線 macOS `app-unified` 編譯、50 個引用鍵三語/占位符靜態核對和 `git diff --check` 通過；未執行測試、GUI、ClamAV/簽名更新或隔離操作，也未建置 Windows target。

2026-11-14 BeagleX 審計面板三語言補全：綜合審計、排程、處理程序可見性、未簽章網路處理程序、敏感權限、啟動項簽章、Machunt 和已知惡意軟體路徑標記面板支援簡中/繁中/英語；固定區段名稱/狀態已對應語言表，發現詳情、路徑、TCC/provider 資料和診斷保持原樣。唯讀檢查、排程持久化、操作門檻、安全限制、結果排序和顯示數量不變。鎖定離線 macOS `app-unified` 編譯、80 個引用鍵三語/占位符核對、重複鍵掃描及 `git diff --check` 通過；未執行測試、GUI、macOS 審計或 Windows target 建置。

2026-11-14 Windows 軟體套件管理頁三語言補全：掃描/刷新狀態、管理員可用性/過期數量、精確 ID 安裝、更新清單以及掃描/更新/安裝/解除安裝確認視窗支援簡中/繁中/英語。套件 ID、來源、管理員名稱和 provider 診斷保持為資料。管理員選擇、ID/來源驗證、已安裝檢查、操作確認、系統管理員/互斥門檻和套件管理行為不變。鎖定離線 macOS `app-unified` 編譯、37 個引用鍵三語/占位符核對、重複鍵掃描及 `git diff --check` 通過；未執行測試、GUI、WinGet/套件管理器操作或 Windows target 建置。

2026-11-14 App Store 與 Linux 套件頁三語言補全：搜尋/安裝/更新控制、已安裝清單、載入/空狀態、授權確認視窗和操作摘要支援簡中/繁中/英語。應用名稱、套件名稱、版本、ID、來源和 provider 結果保持為資料。App Store 驗證/安裝規則、Linux 管理員偵測、`pkexec` 授權、Pacman 全系統升級、套件驗證和操作確認不變。鎖定離線 macOS `app-unified` 編譯、50 個引用鍵三語/占位符核對、重複鍵掃描及 `git diff --check` 通過；未執行測試、GUI、App Store 操作、Linux 套件操作或 Windows target 建置。

2026-11-14 MacPorts 套件頁三語言補全：來源設定/預覽、刷新/搜尋、已安裝與過期清單、安裝佇列、自我更新、批次升級及操作確認視窗支援簡中/繁中/英語。端口名稱、版本、來源 URL、摘要和 provider 診斷保持為資料；MacPorts 來源備份/預覽與套用驗證、管理員授權、佇列上限、個別確認、快取清理和批次升級規劃不變。複核時補齊 App Store `Get` 操作標籤缺少的三語詞條。鎖定離線 macOS `app-unified` 編譯、引用鍵三語/占位符核對、重複鍵掃描和 `git diff --check` 通過；未執行測試、GUI、MacPorts 命令、來源變更、套件操作或 Windows target 建置。

2026-11-14 Homebrew 套件頁三語言補全：執行環境準備/可用狀態、metadata 更新、已安裝與過期清單、套件選取、目錄搜尋、Formula/Cask 標籤、操作進度及單項/批次/metadata 確認視窗支援簡中/繁中/英語。套件名稱、版本、Homebrew 輸出和 provider 診斷保持為資料；名稱驗證、安裝清單重驗、操作互斥門檻、更新規劃、`--zap`/`--greedy` 行為和確認流程不變。鎖定離線 macOS `app-unified` 編譯、179 個 UI 引用鍵及 43 個 Homebrew 詞條三語/占位符核對、重複鍵掃描、Homebrew 區域格式複核與 `git diff --check` 通過。整份 `packages_ui.rs` 的 rustfmt 檢查仍指出其他套件頁已有格式差異；未重排無關區域。未執行測試、GUI、Homebrew 命令、套件操作或 Windows target 建置。

2026-11-14 Windows 軟體卸載頁三語言補全：清單/搜尋/排序、操作進度、選取數量、卸載確認、殘留種類/風險、隔離/還原控制、相對啟動時間和非同步完成摘要支援簡中/繁中/英語。應用中繼資料、路徑、provider 診斷和風險原因保持為資料。清單篩選與上限、共享元件保護、精確高風險確認短語、標準卸載程式、殘留重驗、可還原隔離清單及還原行為不變。鎖定離線 macOS `app-unified` 編譯、引用鍵三語/占位符核對、重複鍵掃描、三個卸載模組 rustfmt 檢查和 `git diff --check` 通過；未執行測試、GUI、卸載/隔離/還原操作或 Windows target 建置。

2026-11-14 Windows Kudu 恢复中心三语本地化：统一 Rust 恢复中心的固定标题、说明、状态、备份摘要、分页、删除/还原确认、导出提示和校验错误现支持简中/繁中/英语；路径、记录值、注册表项及底层系统诊断保留为数据。恢复冲突检测、无法读取记录的保留与二次确认删除、管理员权限门槛、备份完整性检查及还原前快照、应用级互斥、原子 JSON 导出流程未变。锁定离线 macOS `app-unified` 检查、108 个词条三语/占位符审计、定向 rustfmt 和 `git diff --check` 通过。Windows 条件编译的文件替换实现未做 Windows target 编译；未运行测试、GUI、还原/删除/注册表操作。

2026-11-14 Windows 激活状态页三语本地化：许可状态/通道标签、宽限期、后台读取与激活状态、组织托管风险提示、确认说明、退出代码和 Automation 摘要支持简中/繁中/英语。Windows 版本、未知许可通道详细值、诊断和经脱敏的命令输出保留为数据。只读状态读取、仅尝试已安装许可、组织管理通道的额外确认、命令取消及密钥不读取/不展示保护均保持不变；本次未运行激活命令。锁定离线 macOS `app-unified` 编译、53 个词条三语/占位符静态核对、面板定向 rustfmt 与 `git diff --check` 通过。Windows 激活运行时和 UI 仍待 Windows 实机验收。

2026-11-14 Windows Kudu 驱動管理頁三語本地化：驅動清單/綁定/版本狀態、掃描階段、Windows Update、容量摘要、回滾確認、舊包移除確認、受限導出與逐包結果及 Automation 歷史支持簡中/繁中/英語。INF、供應商、裝置/版本/路徑、逐項 provider 診斷保持為資料；PnP 清單來源警示、500 項上限、已知清單/綁定狀態要求、舊包移除前先導出回滾副本、操作/互斥門檻與導出取消流程不變。鎖定離線 macOS `app-unified` 檢查、178 個詞條三語/占位符審計、面板定向 rustfmt 與 `git diff --check` 通過。未執行測試、GUI、Windows Update/驅動變更/導出/還原操作或 Windows target 建置。


2026-11-14 Win11 Debloat profile-shell localization: the shared page summary/sections and profile actions, asynchronous load/state/preview copy, read-only system-state labels and typed states, feature search prompt, choice-group empty selection, and registry preview descriptions now use the shared three-language catalog. Registry paths, profile catalog content, and provider diagnostics remain data; import/export dialog, Applications/Deployment section details, and Windows-only protected controls are not covered in this slice. State inspection remains explicit/read-only, detected-state copy only edits the draft, and save/preview behavior is unchanged. 51 new locale keys have all three language values and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `app-unified` check passed; no tests, Windows target build, UI, or system operation was run.

2026-11-14 Win11 Debloat Applications/Deployment localization: fixed application selection counts, default/visible selection controls, search/filter visibility warnings, user scope, Explorer restart impact, restore-point selection, and profile-only scope notices now use the shared simplified/traditional Chinese and English catalog. Resource-provided app/preset labels and descriptions and the Windows installed-app filter remain untouched. Selection updates, hidden-selection retention, profile invalidation, and deployment option behavior are unchanged. Seven new locale keys have three values and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `app-unified` check passed; no tests, Windows build, UI, or Windows operation was run.


2026-11-14 Win11 Debloat configuration transfer localization: import/export dialog titles, instructions, typed category names, file-picker filter labels, confirmation/empty-selection copy, and import/save/export completion messages now use the shared three-language catalog. The serialized filename/path and app-core-generated category detail strings remain as data. JSON size/type/catalog validation, category selection/merge semantics, profile invalidation, explicit save, and cancellation behavior are unchanged. Sixteen transfer locale keys have three translations and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `app-unified` check passed; no tests, file import/export, Windows target build, GUI, or system operation was run.


2026-11-14 Win11 Debloat installed-app inventory localization: the current-user AppX/WinGet filter controls, refresh/loading states, scope explanation, empty result and unavailable-WinGet warning now use the shared three-language catalog. Provider query errors remain visible after a localized prefix. The current-user-only query scope, fallback to the full catalog after an error, retained selection, and query/provider behavior are unchanged. Ten new locale keys have three values and matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `app-unified` check passed; the inventory module is Windows-only and was not target-compiled or run here. No tests, GUI, inventory query, or system operation was performed.

2026-11-14 Win11 Debloat protected registry localization: backup listing/inspection, apply and restore warnings, phrase-confirmation controls, restore-difference summaries, fixed validation errors, completion notices, and Automation summaries now use the shared simplified/traditional Chinese and English catalog. Exact provider confirmation tokens, matching-current-user backup and feature-set checks, pre-write rollback capture, restore-diff revalidation, destructive delete confirmation, operation locks, and worker/provider calls are unchanged. Backup paths, registry paths, feature IDs, provider diagnostics, and operation data remain verbatim. The 103 new keys have three locale values and matching placeholders; targeted rustfmt, `git diff --check`, and a locked offline macOS `app-unified` check passed. This Windows-only child module was not target-compiled or run; no tests, GUI, backup file operation, registry write/restore, or Windows validation was performed.

2026-11-14 Win11 Debloat Store ACL localization: fixed Store ACL warnings, local restore-state validation controls, apply/restore confirmations, completion messages, worker-failure messages, and Automation summaries now use the shared three-language catalog. The current-user-only Store DACL target, `DisableStoreSearchSuggestions` profile gate, separate exact apply/restore phrase constants, pre-apply DACL save, validated state path, stale/external ACL-change refusal, busy locks, asynchronous provider calls, and automatic state refresh after an attempt are unchanged. Provider errors and validated local paths remain visible as data. Targeted rustfmt, `git diff --check`, a key/placeholder audit, and the locked offline macOS app check passed; Windows-only code was not target-compiled or run, and no tests, UI, or ACL operation was performed.

2026-11-14 Win11 Debloat Widgets localization: fixed current-user package-removal guidance, profile gate, stop/cancellation labels, exact phrase-confirmation copy, typed result statuses, counts, completion notice, and Automation summary now use the shared three-language catalog. The `DisableWidgets` profile check, `REMOVE-WIN11-DEBLOAT-WIDGETS` token, package allowlist/provider call, cancel-later semantics, AppX already-started operation caveat, confirmation reset, and system-state invalidation remain unchanged. Package IDs and provider result messages remain data; Automation contains counts only. Targeted rustfmt, `git diff --check`, locale/placeholder audit, and locked offline macOS app check passed; Windows-only code was not target-compiled or run and no tests, GUI, or package operation was performed.

2026-11-14 Win11 Debloat optional-feature localization: Windows Sandbox/WSL controls, DISM safety/confirmation copy, per-step result labels, restart guidance, completion notices, and Automation summaries now use simplified Chinese, traditional Chinese, and English. The Windows Sandbox/WSL feature IDs, exact apply/undo phrase constants, selected-profile gate, administrator check in the provider, sequential WSL steps, no-auto-restart behavior, and partial-failure/no-rollback semantics are unchanged. Provider step names and exit codes remain data. Thirty-four optional-feature keys have all three locale values and matching placeholders. Targeted formatting and locked offline macOS `app-unified` check passed; `cfg(windows)` UI and poll code were not target-compiled or run, and no tests, GUI, or DISM operation was performed.

2026-11-14 Win11 Debloat selected-app removal localization: scope and safety copy, confirmation prompts, running/stop states, typed per-app outcomes and package counts, completion feedback, and count-only Automation history now use simplified Chinese, traditional Chinese, and English. App IDs and provider diagnostics remain data. The exact removal token, AppX AllUsers/CurrentUser scope, current-user WinGet behavior, cancellation semantics, operation lock, and provider calls are unchanged. Locale-key/placeholder audit, targeted rustfmt, `git diff --check`, and locked offline macOS app check passed. The Windows-only UI and poll branches were not target-compiled or run; no tests, GUI, or package removal were performed.

2026-11-14 Win11 Debloat forced Edge localization: fixed system-impact and prerequisite guidance, confirmation controls, progress copy, synthetic worker-failure copy, the confirmed pending-result label, and Automation history now use simplified Chinese, traditional Chinese, and English. The provider's detailed result/error text remains visible as data. The exact phrase, success-result detection, restore-point/admin provider gates, and pending-result mutation logic are unchanged. A 15-key three-locale/placeholder audit, targeted rustfmt, `git diff --check`, and locked offline macOS app check passed. Windows-only UI/poll code was not target-compiled or run; no tests, GUI, or Edge operation was performed.

2026-11-14 Windows 11 upgrade compatibility migration: the existing Rust app-core contract and Windows registry provider are now exposed through a Windows-only unified Material System page. It supports a manual read-only preflight, exact-phrase-confirmed apply and restore, saved restore run ID, provider details, and generic Automation outcomes. The exact confirmation tokens, registry snapshot/journal checks, provider rollback and external-change refusal, and manual-only Windows Update handoff are retained. Thirty-seven UI locale keys plus the navigation label have simplified Chinese, traditional Chinese, and English values; placeholder audit, targeted formatting, and `git diff --check` passed. The locked offline macOS app check passed. Windows-only page/wiring was not target-compiled because this host has only the macOS Rust target; no tests, registry mutation, Windows Update launch, or GUI run was performed.

2026-11-14 Windows battery health and cycle metrics: the unified Monitoring snapshot now supplements `GetSystemPowerStatus` using the Windows battery device API. It enumerates at most 32 current battery interfaces, validates battery tags, selects a system battery, and reads documented capacity/cycle fields without changing device state. Health is shown only for absolute, nonzero design/full-charge capacity; unsupported cycle count remains absent. Lifecycle values are cached for 30 seconds. Targeted formatting, a temporary offline compile against cached `windows 0.48.0` APIs, `git diff --check`, and locked offline macOS app check passed. Windows target build/device verification is unavailable here; wired/compressed memory breakdown remains to migrate.

2026-11-14 Windows Monitoring 内存分类：通过 Microsoft `GetPerformanceInfo` / `PERFORMANCE_INFORMATION` 读取 `KernelNonpaged` 页数并乘以 `PageSize`，在统一 egui + Material 监控卡片中以 Windows 专属“非分页池”标签显示；不复用 macOS Wired 字段。Windows compressed 分类继续留空，未找到可支持的公开数据源。UI 文案覆盖简中、繁中和英语。官方依据：Microsoft Learn 的 GetPerformanceInfo 与 PERFORMANCE_INFORMATION 文档。临时离线 harness 对照 `windows 0.48.0` API 绑定编译通过，锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过，仅有既存 Android dead-code 与 `block 0.1.6` future-incompatibility 警告；Windows 目标编译和实机读数尚未执行，未运行测试或 GUI。

2026-11-14 C 盘深度清理接入统一 Cleanup：将 `app-ui` 的 Rust 分阶段清理面板移植到统一 egui + app-material 页面，复用 app-core 计划/授权和 Windows provider；进入时以 DryRun 启动预览，Unattended、Dev 关闭，候选默认未选，阶段提示、逐项业务确认、候选复核、可还原隔离、取消和磁盘前后状态均保留。运行期间右侧结果区显示 loading，运行汇总写入 privacy-minimized Automation 历史；固定 UI、阶段、确认和摘要提供简中/繁中/英语。Targeted `rustfmt`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；Windows 专属 provider/路由因本机缺少 Windows Rust target 未编译或运行。未执行清理、测试或 GUI 验证。

2026-11-14 Kudu 全局设置迁入统一 System：提供备份目录/注册表备份方式、计划清理回收站保护、近期文件阈值、浏览器关闭、逐文件日志保留及全局排除项。复用 Windows SettingsStore 与 app-core 配置解析/目录/排除校验；异步逐项更新保留未知及加密配置，坏配置只读，路径验证和固定文案支持简中/繁中/英语。编辑与清理、安全、软件操作互锁；Cloud 分享与本机 ThreatMonitor 通知继续只在 Security 控制。Targeted `rustfmt`、57 个 UI 语言引用及三语目录审计、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过，保留既存 Android dead-code 与 `block 0.1.6` future-incompatibility 警告。Windows 专属路由/provider 未做 Windows target 编译；未运行测试、配置写入、GUI 或 Windows 操作。

2026-11-14 统一归档页增加加密 RAR 读取：启用 `rars` 的 encryption reader feature，writer/parallel/recovery 仍关闭；通过短暂遮罩密码支持 RAR 加密头与加密条目预览、解压，状态覆盖密码缺失及错误密码/损坏数据。密码使用 `Zeroizing<String>`，不进入设置或操作历史，归档路径变化及成功解压后清零；加密条目无密码时禁止开始解压。简中/繁中/英语界面提示补齐，原单卷、分卷、链接和安全路径限制保持。依赖源缺失导致首次离线检查无法解析，联网取回锁定 crate 后，定向格式化、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、加密样例、GUI 或 Windows/Linux 目标构建。

2026-11-14 统一归档页接入 ZIPX 常见未加密条目算法：扩展现有 `zip` 2.4.2 reader 的 BZIP2、Deflate64、LZMA、Zstandard features，识别 `.zipx` 并复用 ZIP 的安全路径、重名拒绝、100 GiB 输出限制、取消和新目录输出；加密 ZIP 与未实现的 ZIPX 算法会明确拒绝。macOS Rust bundle 同步声明 ZIPX UTI，Finder 接收端沿用已支持扩展名队列。zip-rs 来源、版本和 MIT 许可不变、未改上游源码；启用 codec 的依赖版本和许可已记入 notices。具体算法能力参考 [zip 2.4.2 features](https://docs.rs/crate/zip/2.4.2/features) 和 [WinZip ZIPX 说明](https://kb.winzip.com/en/130326)。`rustfmt --check`、打包脚本 `bash -n`/plist 校验、三语文案审计、`git diff --check` 与锁定离线 macOS `cargo check` 通过；未运行测试、ZIPX 样例、Finder/GUI 或 Windows/Linux 目标构建。

### 2026-11-14 Windows Kudu Registry Cleaner localization

- Localized the fixed Cleanup navigation and page copy, category summaries, risk/type labels, scan/repair progress, confirmation, results, known worker/cancellation messages, and Automation summaries for simplified Chinese, traditional Chinese, and English.
- Preserved scan/fix sequencing, candidate eligibility, cancellation behavior, Kudu backup verification, exact confirmation gating, operation locking, history categories, and recovery semantics. Registry paths, candidate issue text, and provider/system diagnostics remain data.
- Independent review found only presentation and language propagation changes. All 72 referenced registry-cleaner locale keys have three translations with matching placeholders; targeted `rustfmt --check`, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, Windows target compile, registry scan/change, or GUI validation was performed.


### 2026-11-14 Kudu cleanup receipts localization

- Localized the Cleanup receipt navigation, list states/origins, item and detail summaries, outcomes, clear/retry confirmations, progress, export controls, worker-stop copy, and Automation action/result summaries in simplified Chinese, traditional Chinese, and English. Receipt data, paths, IDs, reason text, timestamps, and provider errors remain verbatim.
- Preserved receipt loading and pagination, clear confirmation, retry eligibility and session revalidation, retry receipt recording, file export, history share, and global operation gating. The 74 referenced locale keys have three values with matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. The page is Windows-only and was not target-compiled or run; no tests, GUI, receipt mutation, retry, or export operation was performed.


### 2026-11-14 Cleanup navigation and overview localization

- Localized all unified Cleanup subtab names and top overview summaries in simplified Chinese, traditional Chinese, and English across shared, macOS, and Windows branches. Platform trash names remain runtime-provided data; existing page-specific controls and operations are separate localization slices.
- Independent review found only navigation and explanatory copy changes; selection, scanning, confirmation, cleanup, and routing logic are unchanged. The 27 referenced cleanup navigation/overview keys have exactly three values with matching placeholders. Targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. No tests, GUI, file scan, cleanup operation, or Windows target build was run.


### 2026-11-14 Cleanup core scan flows localization

- Localized the shared folder path controls and large-file, duplicate-file, and empty-folder scan controls, progress states, result summaries, review actions, and confirmation copy in simplified Chinese, traditional Chinese, and English. Runtime paths, file names, OS trash names, and provider error/result details remain data.
- Preserved scan thresholds, background workers, result caps, file identity/content revalidation, confirmation gating, operation locks, and Trash routing. New and referenced locale keys have three values with matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No tests, file scans, Trash operations, GUI, or Windows/Linux target validation were run.


### 2026-11-14 macOS orphan cleanup localization

- Localized the macOS orphan review guidance, scan states, candidate totals and warnings, fixed category names, and confirmation details in simplified Chinese, traditional Chinese, and English. App names, bundle identifiers, paths, sizes, and provider results remain unchanged.
- Preserved candidate eligibility, Team ID and signature ownership checks, revalidation, confirmation gating, operation locking, and Trash routing. All referenced locale keys have three values with matching placeholders; targeted rustfmt, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified` passed. No scan, Trash operation, test, GUI, Windows target, or Linux target validation was run.


2026-11-14 Finder Sync 管理入口迁入 Rust：Applications 页新增 `⋯` 溢出菜单项，调用 `FIFinderSyncController.showExtensionManagementInterface()` 打开 macOS Finder 扩展管理界面；仅 macOS 构建包含该项，固定标签支持简中/繁中/英语。该入口补齐已打包 Rust Finder Sync 扩展的用户启用路径，不改变扩展菜单、URL 校验或卸载审阅行为。
验证：锁定离线 `cargo check --jobs 6 -p app-unified`、定向 `rustfmt --check`、三语键静态检查及 `git diff --check` 通过；保留既有 Android dead-code 和 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、Finder 设置或扩展启用验收，Windows/Linux 未编译本次 macOS-only 入口。

2026-11-14 ZIP/ZIPX AES 读取迁入 Rust：为 ZIP/JAR/ZIPX 启用 `zip` 2.4.2 `aes-crypto`，支持 WinZip AES 并明确拒绝旧式 ZipCrypto；复用零化密码状态。加密条目写入系统临时目录下的私有独占子目录（Unix 目录 `0700`、文件 `0600`），读到 EOF 且末尾认证成功后才创建并发布目标文件，防止失败校验留下未认证明文。零长度 AES 密文因该版本 reader 不验证末尾 HMAC 而拒绝解压。Material Archives 以简中/繁中/英语显示密码风险提示，说明上游解密 API 未经正确性审查且密码可能泄露；新增 AES 依赖及许可证来源已记录。macOS 锁定离线 `cargo check`、定向格式、locale 静态核对和 `git diff --check` 通过；未运行测试、加密样例或 GUI。Windows/Linux 目标检查未能执行：本机 sysroot 只有 macOS standard library，缺少 Linux `core`，且 `rustup` 不可用。未进行 Windows/Linux 编译或运行验收。


2026-11-14 macOS 归档默认打开应用迁入 Rust：Archives Material 页面新增仅 macOS 可见的默认打开应用操作。逐项请求 Rust bundle 已声明的 22 个当前支持归档 UTI；通过 NSWorkspace 查验并跳过已由本应用处理的类型，通过 NSWorkspace 异步确认 API 注册其余类型；行为对齐旧流程，未知 UTI 记为失败后继续，系统拒绝某项时停止后续确认。ISO 保留 alternate role，不参与设置。进度、完成和部分失败文案支持简中/繁中/英语；不记录文件路径、只显示格式标签及计数。新增 objc2-app-kit、objc2-uniform-type-identifiers、block2 依赖的版本、许可证和用途记录；Cargo registry 包没有随附许可证文本，收集器改从已核对的 objc2 MIT 文件补齐，临时目录收集结果确认这三个 crate 均有许可证且原有 46 个缺失项基线未增加。定向 Rust 格式检查、三语键审计、差异检查及锁定离线 macOS Cargo 检查通过；未运行测试或实际系统设置、Finder/GUI 验收。LRZIP reader 暂缓：调查的 libarchive2 0.2.1 通过 Rust binding 包装 C libarchive，CMake/bindgen 构建需要额外的系统压缩库和平台工具链，当前不能保证统一发行路径。

2026-11-14 macOS 缓存审查页三语补齐：固定操作、扫描/移动进度、确认风险、统计摘要、安全等级、缓存类别、规则名称和规则提醒支持简中/繁中/英语；文件路径、文件名、扩展名、上游模块名、Mole 预览原始输出和系统诊断仍按数据原样显示。缓存移入废纸篓的 Automation 动作/摘要同步使用当前语言且只含数量，不记录路径。94 个词典键和占位符、27 个规则名、10 条风险提示的定向审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；只完成代码复核，未运行扫描、Mole 安装/调用、废纸篓操作、测试或 UI。

2026-11-14 清理历史分享面板三语补齐：对话框固定文案、主题/版式选项、隐私说明、PNG/剪贴板操作和结果、外链打开状态、外部分享标题与复制说明支持简中/繁中/英语；外链服务品牌名和系统诊断按原值显示。分享卡图片保留现有英文品牌文案和类别标签。27 个词典键和占位符三语审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；未打开外链、保存 PNG、访问剪贴板、运行测试或 GUI。

2026-11-14 Windows Kudu 网络清理页三语补齐：标题、说明、安全确认、DNS 连通性说明/结果、空态、类别、常见扫描警告、逐项详情和清理汇总支持简中/繁中/英语；SSID、网络名、接口名、服务器地址和未映射的 provider 诊断保留原值。Automation 操作名与结果摘要按当前语言记录，并继续只写数量。55 个页面词典引用三语和占位符审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；未运行 Windows 目标编译、网络操作、测试或 GUI。

2026-11-14 Windows C Cleaner Plus 下载整理页三语补齐：扫描说明/进度、类别与排序筛选、候选建议、扫描结果、定位、清理模式、逐项复核、安全提示、回收站/永久删除结果及 Automation 操作摘要支持简中/繁中/英语；路径、文件名、修改时间和原始 provider 诊断按数据保留。筛选建议根据 provider 返回的既有说明映射翻译；阈值、候选排序、默认选择、扫描会话复核及删除行为未改。确认短语仍要求输入 provider 定义的英文精确字符串。107 个词典引用三语与占位符审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；未运行 Windows 目标编译、删除操作、测试或 GUI。

2026-11-14 Windows C Cleaner Plus 磁盘空间页三语补齐：扫描说明/进度、候选表格、类别/模式、复核与确认、操作风险、结果报告及常见 provider 固定状态/安全诊断支持简中/繁中/英语；路径、名称及系统原生错误细节仍作为数据保留。确认短语继续使用 provider 要求的精确值；扫描边界、候选/身份复核、选择门槛、删除和取消流程未变。140 个引用词条三语与占位符审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；Windows 页面/路由受目标 cfg 限制，未由本次 macOS 编译覆盖。未运行测试、GUI、磁盘扫描、删除操作或 Windows 目标编译。

2026-11-14 Windows C Cleaner Plus 软链接页三语补齐：推荐目录、手动路径表单、链接模式、迁移前分析与风险确认、迁移/撤销历史、阶段/进度和 Automation 固定动作摘要支持简中/繁中/英语；文件名、路径和系统错误详情保留为数据。目录联接/符号链接选择、自动分析本机路径限制、源/目标校验、权限判断、原确认短语、逐项迁移/续传、取消及撤销流程不变。176 个词条三语与占位符审计、单次模板渲染复核、定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；本机未安装 Windows Rust target，Windows 专属页面未被 Cargo 检查覆盖。未运行测试、GUI、扫描、迁移或撤销操作。

2026-11-15 Windows C Cleaner Plus 缓存迁移页三语补齐：说明、分类与 20 个缓存预设、原因提示、扫描/迁移进度、状态、风险确认、结果及 Automation 摘要支持简中/繁中/英语；路径和原生诊断细节按运行时数据保留。扫描与迁移摘要从候选项和类型化结果生成，语言切换后可重新渲染；精确确认短语、批量迁移/取消、断点结果及单项软链接跳转流程不变。144 个词典引用三语和占位符审计、定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；该面板受 `#[cfg(windows)]` 限制，本机缺 Windows Rust 标准库目标且没有 rustup，未由 macOS 编译覆盖。未运行测试、扫描、迁移操作或 GUI。

2026-11-15 Windows C Cleaner Plus 规则体积估算页三语补齐：只读说明、安全预算、启用/全部规则估算、停止提示、进度/总计、规则/文件数/状态列、空状态和部分扫描诊断支持简中/繁中/英语。规则名称、路径及系统错误负载保留为数据；进入页面自动估算已启用规则、最多 1,000 条限制、取消和“不执行清理”的契约不变。60 个词典引用三语和占位符审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；Windows 页面受 cfg 限制，本次 macOS 检查未覆盖其类型编译。未运行测试、扫描或 GUI。

2026-11-15 Windows Kudu 下载目录审查页三语补齐：固定页面说明、安全范围、扫描/取消状态、文件类型/时间/排序筛选、候选统计、选择/定位、回收确认、结果和恢复提示，以及 Automation 动作与摘要支持简中/繁中/英语。Windows provider 的固定错误和错误前缀也映射到三语文案；文件名、下载目录、恢复路径和操作系统错误细节保留为运行时数据，确认短语 `TRASH-SELECTED-DOWNLOADS` 原样不变。扫描入口、10,000 项/30 秒上限、目录/重解析点/硬链接跳过、会话身份复核、分页、取消、回收和恢复逻辑未改。107 个词典键三语值和占位符审计、provider 固定错误映射检查、定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；Windows provider 目标编译和 GUI/运行操作未验证。未运行测试、扫描或回收操作。


2026-11-15 Windows Kudu 卸载残留审查页三语补齐：将当前语言接入扫描、候选清单、路径/时间、确认窗口和回收站结果；本地化固定 provider 错误与 Restart Manager 占用提示，包括超过显示上限的进程数量。候选路径、进程名和系统错误详情按运行时数据保留。扫描会话验证、候选选择、二次确认、busy 锁、文件身份复验与回收站处置流程未改；该页未新增 Automation 历史行为。127 个词典引用的三语值和占位符审计、定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。Windows 专属路由/provider 未由 macOS 检查覆盖；未运行测试、扫描、回收站操作或 GUI。

2026-11-15 Windows Scheduled Cleanup 任务页三语补齐：任务状态、一次性/每日/每周/月度/系统触发摘要、多触发器、星期、开始边界与重复间隔，以及常见校验/provider 错误和 Automation 动作/目标/结果改为简中、繁中和英语。任务名、路径、操作系统错误与动态 provider 负载保留为数据。任务创建/迁移/运行/删除确认令牌、命令复核、provider 调用、日志读取和选择流程未变；多触发器摘要逐项解析并按语言连接。149 个词条引用都有三语值且占位符一致，定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过，保留既有 Android dead-code 与 `block 0.1.6` future-incompatibility 警告。该 Windows UI/provider 未由 macOS 目标类型检查覆盖；未运行测试、GUI、计划任务操作或 Windows 目标编译。

2026-11-15 Windows Kudu 磁盘修复页迁入 unified Cleanup：新增 Material 子页接入既有 DISM、SFC、CHKDSK provider，保留只读预检、逐项确认、后台执行、进度、结果与日志；新增简中/繁中/英语固定文案和跨 Cleanup 操作互斥。原 `app-ui` 功能行为和命令参数未改。新增模块定向 rustfmt、43 个磁盘修复词条三语及占位符审计、`git diff --check` 与锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；本机无 Windows Rust target，Windows cfg UI/provider 未由此 Cargo 检查覆盖。未运行测试、磁盘修复命令或 GUI。

2026-11-15 ZIP AES 风险决定：用户接受当前 `zip` 2.4.2 AES 解密 API 风险并要求保留 AES 支持。沿用既有风险提示、EOF 认证后再发布文件以及零长度 AES 密文拒绝行为；该用户决定不构成对上游密码学实现的安全审计结论。

2026-11-15 Windows 算力共享页面迁入 unified Rust UI：新增 Windows 专属 Material 页面并接入现有 ComputeSharingProvider。进入页面只读预检；安装仍要求用户勾选确认、输入精确短语 INSTALL-HTCONDOR、选择有效节点角色/主节点地址并通过页面预检，provider 启动安装时也会重新检查架构和管理员权限。角色或主节点地址改变会清除此前确认。下载来源、大小限制、官方 SHA-256 校验、MSI 参数、服务/防火墙配置、日志和重启结果仍由既有 provider 执行；MSI 阶段不支持取消，UI 如实提示且未增加自动安装。验证：64 个页面词典引用均有三语文案和匹配占位符；定向 rustfmt、差异检查和锁定离线 macOS cargo check 通过，保留既有 Android dead-code 与 block 0.1.6 future-incompatibility 警告。Windows Rust 标准库目标缺失，因此 Windows 专属页面/provider 未由该主机编译覆盖；未运行测试、GUI、下载或 MSI 操作。

2026-11-15 Windows User Data Migration 迁入 app-unified：新增 Windows 专属 egui + Material 页面，复用现有 WindowsUserDataMigration 与 WindowsDriveRoots。保留 D:\ 默认目标、等待其他系统操作结束后仅对已识别本地根目录自动预览、手动只读预览、同目标预览校验、精确 MOVE-USER-DATA 确认、跨页 busy 锁和不可取消的后台执行；目标改变时清除确认与旧预览。七个已知用户目录、复制/清单校验/注册表回写/源数据清理策略仍由既有 provider 执行；固定状态和错误外壳支持简中、繁中、英语，路径与原生诊断留作数据，Automation 摘要不记录盘符路径。三语词典引用与占位符静态审计、定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；现有 Android dead-code 与 `block 0.1.6` future-incompatibility 警告仍在。主机缺少 Windows Rust target，因此 Windows 专属页面未由 Cargo 类型检查覆盖；未运行测试、GUI 或真实目录迁移。

2026-11-15 Windows Software Move 迁入 app-unified：新增 Windows 专属 egui + Material 页面，接入现有 SystemMetrics、InstalledApplications、SoftwareDirectoryScanner 与 PortableMigrationExecutor。进入页面在共享操作空闲后对已识别本地目标执行只读扫描；扫描目标改变会清除旧候选和迁移确认。软件目录候选保留路径、大小、建议和扫描诊断；便携应用候选保留允许列表结果及源/目标位置。实际迁移仍仅适用于允许列表限定的 D: 候选，要求精确 MIGRATE-TO-D，并在执行前重新采集系统和候选状态；provider 继续负责 SHA-256 校验、隔离原目录与清单写入。还原要求清单路径和精确 RESTORE-MIGRATION，provider 复核允许列表、清单路径/哈希并保留目标盘副本。扫描、迁移和还原均在后台运行且纳入跨页 busy 锁；Automation 仅记录数量，不记录路径。固定 UI、候选状态和识别到的主要结果文案支持简中/繁中/英语，详细 provider 诊断保持原样显示。验证：目标目录迁移模块与用户目录模块定向 rustfmt、三语键/占位符静态审计、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；Windows 主应用路由与平台 provider 未由 macOS 目标检查覆盖。未运行测试、GUI、迁移或还原操作。

2026-11-15 Windows Kudu 软件更新器迁入统一 Packages：新增“安装与卸载/软件更新”页签；软件更新器复用现有 `WindowsKuduSoftwareUpdater` provider，并从 Kudu 设置读取/保存包管理器选择及忽略列表，默认包管理器继续遵循 Security 引擎偏好。迁入级别/搜索筛选、名称/级别/来源排序、忽略与恢复、已是最新列表、全选/单项及批量更新；更新前显示确认，后台扫描/更新显示 loading 和逐项进度，部分失败保留未成功项目以便重试。默认引擎被禁用时清除旧清单并说明原因，避免基于过期扫描触发更新。跨页面互斥覆盖软件更新和 Kudu 历史写入；完成后写入不含软件名/ID的 Automation 摘要及 Kudu SoftwareUpdate 历史记录。固定 UI、状态及提示支持简中/繁中/英语。
验证：新增面板 `rustfmt --check`、51 个 UI 翻译键的三语值/占位符静态审计、`git diff --check` 和锁定离线 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；检查保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。macOS 主机检查未编译 Windows cfg 路由/provider 绑定，Windows 目标与实际包管理器更新、GUI、Kudu 历史写入及测试未验证。

2026-11-15 Windows 文件关联恢复迁入统一系统页：新增独立 Material 页面，复用 `restore_default_explorer_associations`，UI 使用 provider 导出的 `RESTORE-EXPLORER-ASSOCIATIONS` 令牌，保留当前用户关联重置警告、注册表快照/失败回滚和 Explorer 刷新行为；没有在 UI 重写注册表逻辑。后台执行纳入全局 Windows 软件/系统操作锁及 Cleanup 锁，Automation 只记录固定成功/失败摘要。固定 UI、状态和已知成功/刷新通知结果支持简中/繁中/英语，provider 原始错误作为诊断显示。验证：15 个页面词典键三语值与占位符一致，面板定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。主机检查未编译 Windows cfg 页面路由/provider 绑定；未运行测试、GUI、注册表恢复或 Explorer 刷新。

2026-11-15 Kudu About/来源页迁入统一 Windows System：新增三语 Material 只读页面，保留 Kudu 3.8.0 元数据、固定上游提交 `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`、仓库/AboutPage/package.json/MIT 链接和本地 `LICENSES/third-party/Kudu-MIT.txt` 许可证副本路径。验证：15 个页面词典键三语值与占位符一致，定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；Windows cfg 导航路由未由本机 Cargo 检查类型覆盖。未运行测试或 GUI。


2026-11-15 Windows Kudu 计划任务迁入统一 Automation：新增 Windows 专属 Material 计划面板，复用本地 Kudu 计划存储、运行时和现有工作流 runner。支持读取重试、创建/编辑/复制/启停/删除、每周/每日/每月预设、9 类旧版任务、清理子类别范围、AC/空闲/游戏模式/时间窗口/磁盘空间条件、错过运行策略、自动应用与驱动安装警示、确认立即运行及状态刷新；计划在主程序运行时执行。执行与清理、安全、软件及系统操作互斥；保存和手动运行请求在后台处理，旧 runner 源码由统一入口复用。112 个计划面板词典引用的三语值及占位符审计、定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android dead-code 与 `block 0.1.6` future-incompatibility 警告。本机缺 Windows Rust 标准库目标，Windows cfg 面板/路由/provider 接线未由 Cargo 检查覆盖；未运行测试、GUI、计划存储写入或维护任务。


2026-11-15 统一版 Activity 入口迁移：旧 app-ui 的“任务中心”入口在 app-unified 缺失。新增简中/繁中/英语导航和 Material Activity 页面，显示最多 40 条现有持久化操作摘要、目标、详情与时间，并显示已有 Automation 状态读取错误；Automation 页原操作记录保留。目标版操作历史以已完成后写入的 ActionEvent 为数据来源，当前没有将所有 app-unified 工作线程接入旧版通用 TaskEvent/实时进度中心，因此本切片恢复了可达的操作记录入口，未宣称完整迁移旧版运行中任务与耗时状态。验证：四个导航/页面词条三语及占位符审计、定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试或 GUI。

2026-11-15 WindowsClear 页面迁入统一 Cleanup：新增 Windows 专属 Rust Material 子标签与面板，复用 app-core 扫描/迁移/还原流程及 app-platform-windows provider。保留来源与并发设置、10% 一级目录候选扫描、锁定进程预览和受保护进程排除、精确确认后的进程树处置、迁移暂停与当前目录结束后停止、明确告知同路径覆盖及失败时目标可能部分更新的目标合并提示、迁移及单项/批次还原/历史删除确认。更改待结束进程选择会清除旧处置确认、短语和结果。所有耗时操作在后台运行并纳入跨 Cleanup/Security/Windows 软件操作锁；切换页面时仍轮询以释放锁。目标或候选选择变化会失效旧迁移确认，历史刷新在首轮读取期间排队。59 个面板词条及 2 个 Cleanup 标签/概览词条的三语值和占位符一致。`rustfmt`、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；另通过临时解除模块平台门控、替换 provider 初始化的 macOS UI 状态逻辑类型检查。此临时检查未覆盖 Windows provider、Windows `cfg` 子标签路由和 Windows API；本机缺 `rustup`/Windows 标准库目标。未运行测试、GUI、真实迁移或还原；旧 app-ui 和 Windows 发行入口暂留至全量对齐。

2026-11-15 Activity 任务事件流首批接入：统一 `app-core::event::TaskEvent` 的会话级接收器、任务句柄、reporter、快照及 Activity 展示已加入 `app-unified`。应用列表扫描和 WindowsClear 扫描、占用进程检查、进程树处置、迁移、单项/批次还原上报开始/进度/终态；页面计算运行时长，最多保留 100 条完成快照并显示最近 40 条，原持久化 ActionEvent 列表保持独立。31 个任务固定文案三语齐全且占位符一致。任务快照当前仅在进程会话内保留，其他后台操作仍待接入。验证：定向 `rustfmt`、31 键语言审计、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；临时解除 WindowsClear 模块 gate 并替换 Windows provider 构造后，宿主类型检查通过。此检查不覆盖 Windows provider/API；未运行测试、GUI或系统操作。

2026-11-15 Archives Activity 任务事件接入：归档预览、压缩输入预检、归档解压及 ZIP/TAR.GZ 创建均报告开始和终态；解压/压缩从原有共享进度快照上报百分比与阶段。ZIP AES 实现及用户接受的 zip API 风险决定保持不变，继续保留原安全 staging、认证后发布与零长度 AES 拒绝逻辑。27 个 Activity 任务词条完成三语及占位符静态审计；语言叶文件定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。单体 `main.rs` rustfmt 会重排未改动代码，未执行全文件格式化。未运行测试、GUI或归档样例。

2026-11-15 Hosts Activity 任务事件接入：Hosts 来源预览、系统更新和完整性检查纳入共享 `TaskEvent` 中心，记录开始、阶段、耗时、成功/预览/失败状态及结果摘要。完整性变更发现仍表示检查成功，更新继续使用既有备份、权限和复核流程；没有执行真实 Hosts 更新。新增 8 个词条后共 35 个 Activity 任务键通过三语/占位符静态审计；定向语言 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、GUI或 Hosts 网络请求。

2026-11-15 Activity 取消控制：共享任务句柄现在只在注册真实取消令牌时声明任务可取消；Activity 按钮可请求取消归档解压/压缩和 WindowsClear 迁移/占用扫描，取消请求会保持可见直至终态。Reporter 在完成或 Drop 时清理令牌注册。Archives 改用 `app-core::CancellationToken`，保持相同 `cancel/is_cancelled` 调用语义。37 个 Activity 任务词条三语/占位符审计、任务相关叶文件定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未从 GUI 发起取消或运行测试。


2026-11-15 Rust Archives 多卷 RAR：基于已锁定 `rars` 0.12.4 增加 `.part1.rar` 与 `.rar/.r00` 连续分卷读取、逻辑条目合并和流式解压；要求从首卷预览且所有分卷位于同一目录。每组最多 64 卷、合计输入不超过 1 TiB，头部数量/字节预算按卷数均分，合计保持不超过 200,002 个头和 16 MiB；展开仍受 100 GiB 限制。缺卷、序号错误、额外卷、非普通文件及不兼容卷拒绝。保留安全路径、重复名/链接/特殊文件拒绝、临时密码、取消、进度、预览复核和独占输出。ZIP AES 与用户接受的当前 zip API 风险决定不变。验证：archives.rs、archives_ui.rs、language.rs 定向 `rustfmt --check`、17 个 RAR 错误键的三语静态审计、`git diff --check` 和锁定离线 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、归档样例、GUI或 Windows/Linux 目标验证。

2026-11-15 Downloads Activity 任务事件接入：下载引擎启动、手动任务刷新、添加链接/种子及暂停/继续/移除操作现在上报共享 Activity 开始、阶段、时长和成功/失败终态；每秒自动刷新不生成活动记录。Activity 仅保留通用本地化摘要，不带入 URL、路径、任务名或引擎错误。aria2 RPC 不提供这些调用的百分比进度或取消句柄，因此使用不定进度阶段并不声明可取消。新增 8 个任务词条完成三语静态审计，定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、aria2 操作、GUI或 Windows/Linux 目标验证。LRZIP 继续暂缓：没有确认到纯 Rust reader；官方 libarchive 提供 LRZIP filter 声明，但上游说明 LRZIP/GRZIP filter 始终执行外部程序且没有内置解码器（[libarchive issue #3632](https://github.com/libarchive/libarchive/issues/3632)），不接入统一 reader。

2026-11-15 Windows App Space 三语界面：统一应用缓存页固定控件、进度/结果、收据状态及七类原生维护操作的影响说明新增简中/繁中/英语文案；动态应用/目标名称、路径、提供程序诊断与输出、精确确认短语保持原值。76 个页面引用键均有三语值，三种语言的占位符一致；定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。该模块及 Windows 路由受 `cfg(windows)` 排除，macOS 编译不证明其 Windows 类型检查；未运行 Windows 目标构建、测试或 GUI。

2026-11-15 Windows App Space Activity 接入：应用缓存扫描、候选项移入回收站及七类原生维护操作上报共享 Activity 开始、阶段/扫描进度和终态。扫描和维护操作复用现有取消令牌，移动候选项操作按 provider API 不声明可取消；摘要仅含数量和体积，不传路径、提供程序诊断或命令输出。面板 worker 从共享帧轮询，即使用户切换到其他页面也会更新终态并释放操作锁。84 个页面文案引用键的三语值及占位符一致，定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。Windows 面板及接线路由受 `cfg(windows)` 排除，宿主编译不证明 Windows 类型检查；未运行测试、系统操作或 GUI。

2026-11-15 Windows Process Management Activity 接入扩展：统一进程管理页的进程/打开资源搜索、确认后的进程树结束、高资源扫描及候选目录/持久化引用预览、确认后的进程/引用/目录处置都上报共享 Activity 阶段、时长、终态和本地化摘要。搜索复用原取消令牌；高资源扫描把 Activity 取消桥接到现有 scanner `cancel()`，并让目录预览使用同一令牌。进程结束和处置因 provider 无取消句柄而不声明可取消；原有二次确认、身份复核和受保护进程检查不变。摘要只含进程/资源/引用/目录/失败数量，不写搜索词、名称、路径或诊断。总计 16 个任务词条通过三语及占位符静态审计；定向格式检查、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过，且主机编译包含了两个跨平台面板模块。Windows 专属路由/provider 和运行时行为未验证；未运行测试或真实进程操作。
- Kudu Malware Protection 固定界面文案已接入简中、繁中和英语目录，覆盖扫描、隔离区、允许列表、确认流程、严重级别及结果摘要；原始路径、命中详情和扫描器/提供器诊断保留为动态数据。103 个引用键占位符审计、定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check -p app-unified` 通过。Windows 专属页面路由未在本机 Windows 目标编译或运行。

2026-11-16 C Cleaner Plus 规则商店迁入：统一 Windows Cleanup 新增 egui Material 规则商店页，后台加载/刷新远程规则索引，显示包来源/摘要/详情，支持取消下载并导入、缓存回退、查看/打开/删除/清理通过校验的缓存包。导入保留旧版精确规则身份、重复跳过统计及规则包勾选/排序状态，原子写入自定义规则；导入后刷新规则估算面板。列表未完成加载时右侧详情卡显示 loading，固定文案支持简中/繁中/英语。macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 rustfmt、39 个规则商店/导航翻译键检查及 `git diff --check` 通过。Windows Rust target 标准库未安装，故 Windows 专属 UI/provider 未能目标编译；未运行测试、GUI、网络下载或缓存写操作。

## 2026-11-17 Cleaner Plus 诊断操作历史分组

Activity 诊断导出新增 Cleaner Plus 规则清理、计划清理、下载整理、软链接和缓存迁移的分组操作历史；匹配当前三种 UI 语言及历史记录采用的语言，规则清理也识别旧版以 Windows 为目标的记录。每类最多读取现有 Automation 最近 200 条事件，继续使用诊断路径脱敏；没有新增路径读取或持久化。Python 原始会话日志和页面逐行文本仍未迁入，不能据此删除 Python 主程序或测试。

定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。Cargo 仅验证 macOS host 可编译代码；Windows 专属运行行为和 GUI 未验证。未运行测试。

2026-11-17 Windows 软件卸载强制复核迁移：统一 egui Material 卸载页接入 `run_ccleaner_force_uninstall_review`，补回旧界面的单项强制卸载、静默偏好和 1–240 分钟超时。Critical 组件仍被禁用，非 None 风险需要准确输入 `UNINSTALL-RISKY-SOFTWARE`。后台操作可取消；扫描候选只默认选择安全项，Blocked 项不可选，用户仍需审核并使用现有可还原隔离流程；强制卸载不自动处置扫描结果。provider 的可选扫描错误存于独立 UI 状态，清单重扫不会覆盖。

强制与标准卸载共用静默/超时设置。操作历史只记录软件目标与计数摘要，不记录残留路径或 provider 错误。新增固定文案支持简中、繁中、英语。`rustfmt --check`、三语键和值占位符静态审计、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；host cargo check 不覆盖 Windows target/cfg 的运行验证。未运行测试、GUI 或真实卸载/隔离。

2026-11-17 Cleaner Plus 应用登录自启迁移：统一 Windows Startup 页新增“注册当前应用”入口，复用旧任务身份 `C盘强力清理工具 开机自启`，创建前显示影响说明并要求用户确认；计划任务以当前可执行文件作为目标、ONLOGON 触发和最高运行级别运行。创建前完整扫描 Task Scheduler 并精确查询任务名；扫描被截断或含警告时拒绝注册，已发现同名计划任务时拒绝覆盖。创建时不传 `/F`，stdin 关闭以避免同名异常时等待交互；创建后按任务路径和目标命令复核。自动化历史以本地化操作和通用“当前应用”作为目标，不把可执行文件路径作为目标字段写入。

定向模块 rustfmt、9 个三语键和值占位符审计、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。`main.rs` 全文件 rustfmt 检查仍报告大量未修改区域的既有格式差异，未做无关重排。额外尝试 `cargo check -p app-platform-windows` 的 macOS host 编译失败：未修改的 Windows 专属文件直接引用 `std::os::windows`，并且 `kudu_recovery.rs` 有重复 `unprotect_legacy_body` 定义；该 host 检查不能代替 Windows target 验证。实际 provider 受 `cfg(windows)` 保护，本机 `rustup` 命令不可用，未执行 Windows 目标构建、测试、GUI 或实际注册。

2026-11-17 Cleaner Plus 恢复默认规则迁移：规则管理页增加确认操作，重新读取冻结的 36 条内置规则及其初始状态，清空自定义规则、隐藏标记和混合排序，并恢复默认内置规则保护。复用既有自动保存与保存失败重试行为，配置目录使用当前选择项；其他应用设置不受影响。新增三语按钮、确认、结果文案。保存先发布偏好和内置状态，最后发布自定义规则，避免前两步失败时提前清空用户规则；三份配置仍不是一个原子事务，异常中断可能留下部分更新状态，界面会保留脏状态并允许重试。

2026-11-17 Cleaner Plus 大文件扫描自适应并发迁移：统一 Cleanup 大文件扫描根据 `sysinfo` 检测用户选择目录所属挂载卷的介质类型，并用版本化 JSON 缓存结果；SSD/HDD 缓存 24 小时，未知类型 5 分钟，提供异步手动刷新。SSD/HDD/未知分别采用 12/2/4 个线程进行逐层并行扫描；保留隐藏文件、符号链接及 macOS `.app` 跳过策略，扫描上限仍为 200,000 项、30 秒和最大文件结果 500 条。缓存限制 64 条/64 KiB、同目录临时文件原子替换，Unix 权限设为 0600；目录无效时先拒绝刷新再清除缓存。固定文案支持简中/繁中/英语。定向 rustfmt、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；Windows/Linux target、实机磁盘类型、GUI 和测试未验证。

2026-11-17 Cleaner Plus 旧托盘偏好导入状态复核：检查 `legacy_cleaner_preferences`、`UserPreferences::load` 和 Windows 旧配置目录 resolver 后确认，主题、语言、更新通道、`tray_enabled` 与 `tray_start_hidden` 已在 Rust 偏好字段缺失时导入；旧 locator 指定的自定义目录包含在候选目录中。更正需求文档里“托盘设置兼容流程尚未迁入”的过期描述。该复核未更改代码，也不代表 Windows target 编译或托盘实机验收。

2026-11-17 Fast MFT helper 边界加固：旧 Cleaner Plus 的可选 NTFS helper 现限制 `$MFT` 为 256 MiB、读取缓冲区为 1 MiB、run-list 为 4,096 项、结果为 2,000 条、JSON 输出为 16 MiB；校验 NTFS 几何与 checked offsets，并限制父路径深度/UTF-16 长度，拒绝重解析点祖先及非法路径组件。超限或无效卷元数据会让 helper 非零退出，旧 Python 调用方随后回退原 `os.scandir()` 扫描。定向 `rustfmt` 和 `git diff --check` 通过；未运行测试或 Windows 实机扫描。主机没有 rustup/Windows 标准库 target，因此 Windows `cfg` 实现未编译验证。该 helper 尚未接入统一 Rust 全磁盘扫描 UI 或 Rust 发行包。

Fast MFT 构建复核：helper manifest 增加独立 `[workspace]` 后，`CARGO_TARGET_DIR=/tmp/osxutility-fast-mft-target cargo check --manifest-path scripts/cCleanerPlus/upstream/tools/fast_large_files/Cargo.toml --locked --offline --jobs 6` 通过。该 macOS check 仅编译非 Windows 入口 stub；本机仅安装 `x86_64-apple-darwin` 标准库，MFT 的 `cfg(windows)` 实现仍未编译。

2026-11-17 Cleaner Plus 缓存迁移 Activity 日志：统一缓存迁移面板的扫描和批量迁移现在通过共享 Activity 记录开始、阶段/数量进度、耗时及终态；取消复用既有 provider 取消令牌。Activity 摘要只含候选/异常或成功/失败/跳过/未完成数量，不含源/目标路径、缓存预设名、当前路径或 provider 错误。迁移工作线程断开时状态记为 Unknown，页面保留重新扫描和重新确认要求。非 Windows host 也编译无平台 API 的缓存迁移面板用于类型检查，实际路由与 Windows provider 仍受 Windows 条件限制。

定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，保留既有 Android dead-code、Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。Windows target、GUI、真实扫描/迁移和测试未验证。

2026-11-17 Cleaner Plus 磁盘空间 Activity 日志：空间扫描、确认后的删除/回收站处置与位置打开接入共享 Activity；扫描/删除的 Activity 与页面复用同一取消令牌。摘要只包含扫描项、候选、跳过、问题和处置计数，不记录路径或原始错误；根目录不可访问时记为失败，部分扫描记为部分完成，删除线程异常断开时记为 Unknown 并要求重扫。成功处置后的自动复扫单独创建 Activity。定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；Windows provider/路由、真实清理与 GUI 未验证，未运行测试。

2026-11-17 Cleaner Plus 计划清理 Activity：任务列表刷新、应用卸载清单读取、任务创建/更新、旧任务迁移、删除和立即触发现在产生共享 Activity 生命周期事件。操作摘要仅含任务或应用数量与通用结果，不包含自定义任务名、应用名或 provider 错误；卸载清单部分扫描会标为部分完成，变更操作报错或工作线程断开时标记结果未知，因为创建/删除可能已经产生部分系统或配置更改，并要求刷新复核。计划任务各次运行的独立日志仍通过既有只读预览展示。定向 rustfmt 和锁定离线 macOS cargo check 通过，但该 host 构建排除 Windows 面板/provider；未运行 Windows 构建、测试、GUI 或计划任务操作。

2026-11-17 旧语言源码复核：git ls-files 统计 Swift 0、C# 0、Python 3（Cleaner Plus 主程序 1、上游测试 2）。主程序仍包含多个页面、设置和日志实现；本轮只迁入计划清理异步操作 Activity，不据此删除 Python 文件。

2026-11-17 Cleaner Plus 旧配置提示与手动迁移：Windows Cleaner Plus 启动时异步检查 `%LOCALAPPDATA%` 根目录的三份旧配置；存在可迁移文件且尚未确认时自动打开迁移面板，不为启动探测新增 Activity 项。关闭面板不确认；迁移成功或选择“不再提示”会持久化 Rust 偏好，阻止后续启动重复提示。首次读取 Rust 偏好时，也会从旧 `cdisk_cleaner_bootstrap.json` 导入 `skip_legacy_migration` / `legacy_migration_acknowledged`。面板支持检查、复制、目标覆盖提示及可选旧源清理；文件读取受大小上限和普通文件/重解析路径校验保护，逐文件原子替换，所有复制成功后才删除源文件，并在删除前核对源内容。Activity 摘要只记录文件数，路径与原始错误只显示在面板；重启后按兼容优先级读取旧文件，已有 Rust 原生配置可能优先。Python 主程序其它页面/日志仍待迁移，旧源码继续保留。

定向 `rustfmt --check`、三语键/占位符静态审计、`git diff --check` 和锁定离线 macOS Cargo host 检查通过后记录。Host 检查不覆盖 Windows 条件编译模块；本轮未运行测试、Windows 构建、GUI 或真实复制/删除。

2026-11-17 Cleaner Plus Activity 日志历史访问：Activity 视图和诊断导出改为读取任务中心保留的最多 100 个近期快照（每任务最多 200 行/50 KB），此前只显示或导出 40 个。会话日志仍在内存中且仅覆盖已接入 Activity 的操作；这不是旧 Python 页面文本框日志的完整迁移结论。定向 rustfmt、差异检查和锁定离线 macOS cargo check 通过，未运行测试或 GUI。

2026-11-17 Cleaner Plus Settings 对照复核：自动保存/内置规则保护由规则管理偏好承接，开机自启位于 Startup，托盘/启动后隐藏/主题/语言位于统一偏好，磁盘类型缓存刷新位于 Cleanup 大文件页，配置迁移/恢复默认/目录变更已有 Rust 入口，诊断导出位于 Activity。横向侧边栏被固定左侧导航需求取代。旧 Cleaner Plus 的 stable/beta 更新源属于 Python 产品；统一 Rust app 目前没有 Windows 更新 feed/安装契约，macOS Sparkle 自更新不能替代它，因此不连接旧产品包源。Python 源码保留；逐行页面日志与非 Activity 会话消息仍待审计。

2026-11-17 Activity 页面日志类别筛选：Activity 任务卡片按当前保留快照的类别筛选，默认显示全部；诊断导出也按类别分组包含最多 100 个快照。筛选结果保持最近顺序及 100 条上限，选中类别退出保留集后自动清除筛选。只影响已接入 Activity 的操作。新增两条三语文案；rustfmt、`git diff --check` 和锁定离线 macOS cargo check 通过，未运行测试或 GUI。

2026-11-17 Cleaner Plus 空文件夹日志迁移：Rust 清理页的空文件夹扫描与移入系统废纸篓/回收站操作接入共享 Activity。扫描仅报告发现数和跳过目录数；存在跳过项时标为部分完成。处置仅输出本地化通用结果，工作线程断开时标为结果未知并提示重新扫描；成功处置触发的复扫作为独立任务。Activity 不包含空文件夹路径和原始错误，详情仍留在清理页面。三种语言新增扫描/处置文案。语言表 `rustfmt --check`、本次 `main.rs` 区段格式复核、`git diff --check` 和锁定离线 macOS cargo check 通过；全文件 `main.rs` 检查仍有未修改区段的既有格式差异。未运行测试、GUI 或空文件夹操作。Python 旧页面的其它日志行为仍需逐项核对；旧主程序暂不删除。

2026-11-17 Windows 无效快捷方式 Activity：扫描使用与页面相同的取消令牌，Activity 显示扫描开始和结果计数；隔离操作只汇报移动/失败数，并保持不可取消。扫描有部分错误时标为 Partial；配置错误标为 Failure；隔离确认/权限/顶层执行器错误标为 Failure，panic 或工作线程断开记为 Unknown，要求重新扫描复核。当前执行器将逐文件处置错误放在结构化结果中，顶层错误发生在源文件移动之前。Activity 标题/结果支持简中、繁中和英语，不包含路径或原始诊断。定向 rustfmt、语言占位符核对、`git diff --check` 和锁定离线 macOS cargo check 通过；Windows-only 面板不在该 host 编译范围内，当前工具链没有 Windows 标准库 target。未运行测试、Windows 构建、扫描、隔离或 GUI。

2026-11-17 Windows 文件关联恢复 Activity：用户确认后记录任务开始和恢复阶段；成功写入关联为 Success，写入完成但 Explorer 刷新通知失败为 Partial，提供方报错为 Failure，后台线程断开为 Unknown。摘要只使用固定三语文案，不包含注册表路径或提供方诊断；页面错误详情及既有 Automation 记录仍保留。定向格式、三语文案键/占位符与差异检查通过后，锁定离线 macOS app-unified 检查通过；Windows 条件编译路由/provider 未由本机检查覆盖。未运行测试、Windows 构建、GUI 或真实关联恢复。

2026-11-17 Windows 右键菜单 Activity：自动/手动扫描及禁用、启用、删除任务接入共享 Activity；扫描与应用均复用页面 CancellationToken，因此页面取消和任务中心取消作用于同一工作。扫描进度只记录固定阶段与计数，终态汇总按 Rust provider 来源分类记录总数、系统/第三方/未知计数与耗时；应用只记录成功/失败计数和是否取消。provider 错误、扩展名称和注册表路径仍留在页面或原 Automation 历史，不进入 Activity。扫描取消为 Cancelled，已发生部分应用后取消为 Partial，typed 失败/完全成功分别为 Failure/Success，工作线程断开为 Unknown。定向 `rustfmt --check`、右键菜单引用词条三语/占位符静态审计、`git diff --check` 与锁定离线 macOS Cargo 检查通过；Windows cfg 主程序接线/provider、Windows 构建和运行均未验证，未运行测试。

2026-11-17 Cleaner Plus 重复文件系统盘保护：重复文件候选若位于当前 Windows 系统盘，UI 不允许选中移入废纸篓；处置函数执行前再次核对。系统盘来自运行时 `SystemDrive`/`SystemRoot`，两者冲突、系统盘未知或卷 GUID 路径无法确认时按保护拒绝；非 Windows 平台保持原行为。拒绝结果本地化显示，Activity 终态为 Skipped，不将 sentinel 或系统环境数据写入 Activity。定向 Rust 格式审查、三语键/占位符审计、`git diff --check` 和锁定离线 macOS Cargo 检查通过；Windows 目标、UI 与真实文件操作未验证，未运行测试。

2026-11-17 Cleaner Plus 软链接 Activity：软链接推荐扫描、迁移方案分析、内容迁移、历史刷新和撤销现在在共享 Activity 记录开始阶段、阶段/项目计数及终态，取消复用面板任务令牌。固定三语摘要不写源/目标路径、推荐项名称或 provider 错误；历史和页面原有 Automation 记录保持不变。迁移/撤销未完成时提示检查保留内容和断点，工作线程断开时显示结果未知并启动历史刷新；自动进入页面的分析和历史读取也会留下独立 Activity 任务。定向 rustfmt、三语词条/占位符审计、`git diff --check` 与锁定离线 macOS Cargo check 通过；为类型检查临时在主机编译中纳入平台无关的面板文件。Windows 主程序接线/provider、GUI、真实操作和测试未验证。

2026-11-17 Cleaner Plus 下载整理 Activity：扫描、定位、回收站与永久删除现在记录到共享 Activity；仅写入本地化阶段、计数和通用终态，不写下载路径、名称或 provider 原始错误。页面取消与 Activity 共用令牌，删除后刷新为独立扫描任务；worker 断开标为 Unknown 并要求重新扫描。定向 rustfmt、15 个 Activity 词条的三语/占位符审计、`git diff --check` 和锁定离线 macOS Cargo 检查通过；共享面板代码曾临时纳入 host 类型检查且随后恢复 Windows cfg。Windows provider/路由、Windows 构建、GUI、文件操作及测试未验证。

2026-11-17 Cleaner Plus 规则清理还原点结果：规则执行报告增加创建成功状态；结果页显示成功提示，Activity 在清理进度前记录还原点成功或失败。失败仍在页面显示诊断并继续已确认的候选清理；Activity 仅包含固定文案，不写错误文本。该项补齐旧 `clean_log` 的还原点结果记录，不等于旧页面所有逐行日志已迁移。三语固定文案已加入；定向 rustfmt、语言键/占位符静态审计、`git diff --check` 与锁定离线 macOS Cargo 检查通过。该 host check 未编译 Windows provider 或执行 Windows 行为，未运行测试或 GUI。

2026-11-17 Cleaner Plus 全盘大文件扫描计数进度：大文件扫描 provider 现在把真实遍历计数回报给共享 Activity：NTFS MFT 快速路径每检查至少 4096 条记录报告一次，目录遍历回退路径每检查 256 个条目报告一次，并在路径结束时报告最终计数。Activity 使用简中、繁中和英语显示已检查条目数，保持未知百分比；不写入路径或 provider 错误，扫描取消继续复用同一令牌。定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS app-unified 检查及 `cargo check --locked --offline --jobs 6 -p app-fast-ntfs` 通过，保留既有 Android/Homebrew dead-code 及 `block 0.1.6` future-incompatibility 警告。显式主机检查 `app-platform-windows` 无法在 macOS 编译：现有 Windows 专属 API/cfg 路径及重复回退定义阻断该目标；主机只安装 macOS Rust 标准库。Windows 条件编译扫描实现、Windows 构建、运行、GUI 和测试未验证。

2026-11-17 Cleaner Plus 重复文件扫描 Activity 进度：Rust 扫描现在按目录条目遍历、候选文件快速指纹和完整哈希核验三个阶段向 Activity 发送计数；目录遍历每 256 项、哈希每 128 个文件汇报一次并在阶段结束发最终值，限制进度事件量。三语文案不包含路径或哈希内容，扫描原有 200,000 项和 30 秒上限、结果和 500 组显示限制未变。任务仍不可取消，旧 Python 停止行为尚未迁移。定向 `rustfmt --check`、六个 Activity 词条三语值/占位符静态审计、`git diff --check` 及锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI 或实际文件扫描/操作。

2026-11-17 Cleaner Plus 重复文件扫描取消：扫描任务现使用 Activity 共享令牌，可在目录遍历及文件分块哈希期间停止；停止后清除部分结果并记为 Cancelled，避免把取消误记为失败。扫描完成与取消同时到达时也按取消丢弃结果。三种语言新增固定状态文案。定向 rustfmt、`git diff --check` 和锁定离线 macOS app-unified Cargo 检查通过；未运行测试、GUI、真实扫描或文件处置。此主机未验证 Windows 构建与运行。

2026-11-18 Windows 卸载注册表残留迁移：统一 Cleanup 新增 Windows 专属扫描和用户选择删除页，覆盖 HKLM 64 位/WOW6432Node 与 HKCU 下 InstallLocation 非空且目录缺失的卸载项。扫描支持取消并丢弃部分结果；删除前重扫并比较完整候选，重扫有错误时不执行删除，变化或消失的项目跳过。删除限于三个受支持根下的直接子键，需要输入精确确认短语；UI 明示永久删除且不创建备份。Activity 只记录计数，不含注册表路径。定向新文件 rustfmt、`git diff --check`、三语词条/占位符静态核对和锁定离线 macOS app-unified 检查通过；Windows cfg provider/路由、Windows 构建、GUI及注册表操作未验证，未运行测试。

2026-11-18 Cleanup 结果路径菜单迁移：大文件、重复文件及其保留副本、空文件夹、macOS 残留候选增加复制路径、打开文件和文件管理器定位操作。按平台以参数启动 Explorer、Finder `open` 或 Linux `xdg-open`，不经过 shell；“定位”在目标消失时回退到现存父目录。复制成功和操作失败提示显示在页面，不记入 Activity/Automation。五个文案键三语/占位符核对、路径操作新文件 rustfmt、`git diff --check` 和锁定离线 macOS unified-app Cargo 检查通过；Windows/Linux 命令运行和 GUI 未验证，未运行测试。

2026-11-18 pi-rust 集成缺口复核：核实当前 Rust UI 已桥接 `SetStatus`、`UiComponent` 扩展面板与 `SetEditorText`。可选 SQLite session journal 仍未接入：上游 writer 是显式 append capability，不会自动双写 JSONL mutations；扩展 loader diagnostics 仍使用 CLI 内部的 `NullDiagnostics`，未找到公开注入点。不要只附加 SQLite writer，也不要另加载第二套扩展。已更新需求和迁移计划；本次为只读代码/API 复核，未运行构建或测试。离线 Cargo metadata 因缺少 `android-activity v0.5.2` 未能完成，使用本地缓存的 pinned pi-rust 源码继续检查。

2026-11-18 Cleaner Plus 页面操作日志迁移复核：旧版清理规则、大文件、卸载、计划任务和 More Clean 页面日志由 Rust Activity 任务历史承接；页面仍显示候选与详细错误，Activity 与诊断导出保留限量的阶段、计数和终态。诊断导出最多包含 100 个任务快照及 1,200 条会话事件，每任务限 200 行/50 KB，会话限 200 KB，并按既有策略脱敏用户目录。无需恢复旧页面自由文本框。非操作 Python 会话诊断、更新/语言包行为与剩余产品工作流仍待审核，因此 Python 主程序及两份回归测试继续保留。本次只读源码/文档复核，未运行测试或构建。

2026-11-18 Cleaner Plus 设置与计划任务审计：Python Settings 的自动保存、内置规则保护、开机自启、托盘/启动后隐藏、主题、语言、缓存刷新、旧配置迁移、恢复规则默认值、配置目录、日志导出和更新通道均已在 Rust UI 对应位置覆盖；侧边栏方向设置由固定左侧导航需求取代。Rust 计划任务已覆盖每日、每周、每小时、分钟间隔、用户登录触发及计划卸载参数。当时确认动态语言包在线覆盖尚未迁入，现已由下方独立切片完成；旧 Python 更新器针对 Python 产品，Rust 当前仅有 macOS Sparkle 自更新，Windows/Linux 统一应用尚缺 feed 和安装替换契约。保留 Python 源码，继续审计非操作会话诊断和剩余页面行为。该审计仅做源码对照，未改功能代码或运行测试/构建。

2026-11-18 语言选项收敛：Settings 语言选择器移除意大利语、西班牙语、法语、德语、葡萄牙语、日语和韩语，只保留跟随系统、简体中文、繁体中文与英语。系统自动检测到上述七种旧语种时使用英语；未识别 locale 继续沿用原有平台默认回退。既有偏好仍可反序列化，旧设置规范为英语并尽力持久化，保存失败不阻断启动。`rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试、GUI、Windows/Linux 构建或运行。

2026-11-18 Cleaner Plus 英语语言包迁入 Rust：统一 UI 以简体中文词条为键应用上游英语覆盖项，简中/繁中仍使用内置文案。英语界面首次打开时后台读取版本较高的本地包并刷新，再通过固定 HTTPS GitHub Raw host/path 拉取 manifest 和英语 JSON；缓存原子替换，限制响应大小、版本、语言代码、条目数及字符串长度，禁止重定向。内置语言包版本 9（2026-08-02），数据来源 `https://github.com/Kiowx/c_cleaner_plus`；Apache-2.0 上游 LICENSE 与现有许可证副本保留。1,207 个上游词条中 199 个与 Rust 字符串字面值精确重合，仅说明可覆盖部分现有文案，不代表全量词条行为对等。定向 rustfmt、`git diff --check` 与锁定离线 macOS app-unified cargo check 通过；未运行测试、联网验证、GUI、Windows/Linux 编译或运行。旧 Python 更新器不迁接到 Rust 更新通道；Python 主程序和两项回归测试继续保留。

2026-11-18 Cleaner Plus updater/autostart 源码复核：旧 Python 更新器只读取 Cleaner Plus 的 Gitee JSON feed、比较版本/稳定或测试通道并打开 Cleaner Plus 的 GitHub 发布页，不下载或安装；当前 feed 为 Cleaner Plus 0.8.4。上游仓库明确是 Windows Python/PySide6 产品，因此不将该 feed 接到 OSXUtility Rust 可执行文件。统一应用的 Windows/Linux feed、签名与原子替换约定仍未定义。旧 `auto_start` 使用 `schtasks /Create|Delete /F`；Rust Startup 已改为显式确认，完整扫描后拒绝未验证同名任务、绑定当前可执行文件并复核结果，现有启动项列表替代旧异步布尔查询。此复核不代表 Cleaner Plus 全量 Python 源码审计已完成，也不触发删除。

2026-11-18 Cleaner Plus 非操作会话诊断：Activity 使用的单一有序事件通道现在同时接收限长的应用级诊断事件；对启动偏好/操作队列读取、托盘/主题/商店偏好保存、Windows Cleaner Plus 自动保存规则、Agent 资源发现/提示词/请求超时/扩展主题偏好保存、应用更新、英语语言包来源及上游刷新状态产生会话记录。重复错误按上下文采样，事件导出复用现有用户目录脱敏与 1,200 行/200 KB 缓冲。此切片不覆盖 Python 主程序仍存在的大量后台异常日志调用、所有工具箱日志或历史页自由文本快照，因此 Python 主程序和两份回归测试不能删除。锁定离线 macOS Cargo check 与 `git diff --check` 通过；未运行测试、GUI、Windows/Linux 编译或实际导出。

2026-11-18 Cleaner Plus 规则自动保存诊断补齐：统一规则管理器的每次规则持久化失败都会向 Activity 有序事件通道写入限频错误；页面仍显示 provider 原始错误并保留待保存状态。会话诊断只记录固定上下文和通用失败说明，不复制规则路径或底层错误内容。配置目录切换和自动保存偏好变更复用此事件，避免同一写入失败重复记录。锁定离线 macOS Cargo check 与 `git diff --check` 通过；Windows-only 面板未由 macOS 目标编译验证，未运行测试、GUI或实际配置写入。

2026-11-18 Cleaner Plus Windows 工作集整理迁入 Rust：Cleanup 与 Applications 类 Activity 结束后异步调用 Win32 `EmptyWorkingSet(GetCurrentProcess())`，防止多项整理任务同时运行；API 失败进入限次会话诊断。该行为承接 Python `trim_process_memory(force=True)` 中的 Windows 工作集部分；Rust 没有 Python GC，未模拟 `gc.collect()`。macOS/Linux 为无操作。macOS 离线 Cargo check/定向 rustfmt 通过，Windows 条件分支、真实工作集变化、测试和 GUI 均未验证。

2026-11-18 Cleaner Plus 规则 Shift 范围启用：规则管理页现在按可见顺序对锚点到目标之间的项目统一启用/停用，过滤隐藏的规则不受影响；锚点以稳定规则身份保存，排序移动后保持，导入、重载和恢复默认时重置。与上游交互回归用例对照实现。定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试或 GUI，Windows/Linux 和桌面输入未验证。

2026-11-18 Cleaner Plus 规则表列宽迁入 Rust：将固定 `egui::Grid` 换为六列 `egui_extras::TableBuilder`，所有列支持鼠标拖动调整，并降低默认总宽度以尽量保留窄窗口中的操作列；路径和备注仍可悬停查看完整值。依赖 crates.io `egui_extras` 0.33.3，仓库 `https://github.com/emilk/egui`，许可证 `MIT OR Apache-2.0`，cargo-about 发行许可证收集继续从 Cargo 元数据生成。检查通过：定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`。没有运行测试或 GUI；表格不提供水平滚动，极窄窗口、实际鼠标拖列以及 Windows/Linux 布局未验证。其余旧语言文件审计与清理继续保留为未完成工作。

2026-11-18 Cleaner Plus 规则表拖动排序迁入 Rust：规则名称、路径、类型与备注单元格支持拖动源，所有单元格接受放置；根据指针在目标行的上/下半部，将来源规则插到目标前/后。名称、路径和备注保留全文悬停查看。按稳定规则身份解析来源，目标位置采用完整混合顺序，保留被当前搜索过滤隐藏项的相对次序。拖动载荷有效时屏蔽复选框、箭头、编辑与删除，避免拖动释放误触。排序重建内置/自定义规则数组与顺序映射，并复用既有保存流程；上下按钮和 Shift 范围锚点逻辑继续有效。实现对照上游 `CleanRulesTableView._move_row_by_pos`/`CleanRulesTableModel.moveRows`。`rustfmt --check`、`git diff --check`、锁定离线 macOS app-unified Cargo check 通过；未运行测试或 GUI，Windows/Linux 编译及真实桌面拖放未验证。

2026-11-18 Ubuntu macOS ISO 打包流程迁入独立 Rust workspace CLI `app-macos-iso-packager`；`scripts/package_ubuntu.sh` 保留为兼容调用入口。CLI 保留 Ubuntu 26.04 检查、`.app` 结构验证、输出目录在源 bundle 外、拒绝覆盖、`cp -a` 归档复制、Applications 符号链接、hybrid ISO 参数和失败后暂存清理。这是预构建 macOS 应用的 ISO 封装，不是 Linux 原生包。Rust crate 锁定离线 Cargo 检查通过，脚本语法与差异空白检查通过；未在 Ubuntu/xorriso 环境运行。

2026-11-18 macOS 统一应用打包编排迁入 `app-macos-packager` Rust CLI；Shell 入口仅调用 Cargo。保留二进制可执行检查、Finder 扩展 Mach-O/架构匹配、版本与 Sparkle 公钥校验、主/助手/扩展 bundle 结构、图标和许可证收集、plist 校验、嵌套 ad-hoc codesign 与最终发布。主 Info.plist 数据模板与旧 heredoc 内容逐字对照一致。锁定离线 macOS Cargo 检查、定向 rustfmt、`bash -n`、plist/entitlement `plutil -lint` 与 CLI 帮助运行通过。之后使用本机已有 release 主程序和 Finder 扩展完成临时 `.app` 端到端打包，三个 plist 校验、嵌套签名和最终 `codesign --verify --strict` 均成功；许可证收集提示有 52 个 crate 缺少本地许可证文件，产物仅供本地预览，验证后已移除。没有启动 GUI 或进行设备验收。打包保留的第三方 MIT Machunt Bash 扫描器仍是未迁移组件，暂不清理。

2026-11-18 Machunt 系统安全态势首段迁入 Rust：应用内扫描由 Rust 直接调用固定路径的 `csrutil`、`fdesetup`、`socketfilterfw`、`spctl`、`systemsetup` 和 `launchctl`，分别检查 SIP、FileVault、防火墙、Gatekeeper、SSH 远程登录及远程管理服务。单命令 4 秒超时、输出上限 256 KiB；权限不足、命令失败、超时或状态格式未知时提供通用诊断提示，不泄露原始命令输出或本地路径。确认关闭的 SIP/Gatekeeper 作为 critical，每项扣 30 分；其余已确认风险按旧 medium 项每项扣 4 分；结果并入既有 Machunt 报告、排序和 300 条显示上限。

本地 MIT 上游脚本增加 `--native-system-posture`。应用仅在同时传入 `--app-integration` 时跳过原第 1 节，普通独立运行保持旧行为。上游来源/版本仍是 `https://github.com/mobinert/machunt` v2.0.0，许可证保留；剩余第 2–23 节与可选第 24 节仍依赖 Bash，故目前没有删除任何非 Rust 来源。

验证：定向 `rustfmt`、脚本 `bash -n`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。编译含既有 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行 Machunt 或原生命令、测试、GUI、Windows/Linux 构建；没有系统状态及扫描行为实测。

2026-11-18 Machunt LaunchAgent/LaunchDaemon 第 2 节迁入 Rust：应用内复用受限 plist 扫描，覆盖上游用户和系统目录范围，并保留隐藏文件过滤、plist 符号链接只读解析、`Program` 优先级、Apple/Developer ID/adhoc/unsigned/invalid 分类、公证拒绝检查与临时/共享/隐藏路径启发式。High/medium 风险分别按 12/4 分计分；签名与路径风险可独立产生发现。plist 阶段限制 500 项、16 MiB、30 秒（已开始的单 plist 转换最多再运行 3 秒）和单文件 1 MiB；每次 codesign/spctl 最多 4 秒、每个输出流 256 KiB，签名阶段总计最多 90 秒。MIT Bash 资源增加仅供 app-integration 配合使用的 `--native-launch-persistence`，独立运行不变；Machunt 其余第 3–23 节和可选第 24 节仍未迁移，尚不清理脚本/许可证。

验证：定向 rustfmt、`bash -n`、`git diff --check` 和锁定离线 macOS app-unified Cargo check 通过。未运行测试、Machunt、签名扫描、GUI、Windows/Linux 构建；本机编译未验证真实 plist、签名状态或目录权限。

2026-11-18 Machunt 注册后台项目检查迁入 Rust：app-integration 下跳过原 shell 第 3 节，由 Rust 直接调用 `/usr/bin/sfltool dumpbtm`，提取大小写敏感且行首可有空白的 `Name:` 字段；非空名称生成 info 发现并按原 low 项每条扣 1 分，详情与原 app 报告一致。原 Apple Events 登录项查询在 app-integration 下原已关闭，保持关闭。命令 8 秒超时、每个输出流 2 MiB、显示最多 300 条，超额计入隐藏数并仍计分；工具缺失无发现，超时/输出上限生成通用诊断。MIT 脚本增加只与 `--app-integration` 配合时生效的 `--native-background-items`，独立模式不变；第 4–23 节与可选第 24 节仍未迁移。

定向 rustfmt、`bash -n`、`git diff --check`、锁定离线 macOS app-unified Cargo check 通过。未运行测试、`sfltool`/Machunt、GUI 或 Windows/Linux 构建。

2026-11-18 Machunt Cron/LoginHook/emond 告警检查迁入 Rust：存在的 `/etc/crontab`、`/usr/lib/cron/tabs/*` 和 `/var/at/tabs/*` 每项 medium/-4；根用户 LoginHook 与 root 环境下全局 LoginHook 分别 critical/-30；emond rules 目录含不带 `SampleRules` 子串的条目时 medium/-4。原 app JSON 仅将这些模块算进 other finding 数，Rust 现显示 Persistence 类别和受限详情。cron/at 目录最多 1,000 项/20 秒，defaults 单次4秒、每流256 KiB，emond最多1,000项。

用户 crontab 内容、cron 文件正文和 `/etc/periodic` 路径列表仅进入上游文本报告，app 从未展示；仍不进入 Material JSON 报告。`--native-persistence-misc` 与 app-integration 同时使用时跳过 shell section 4，普通独立运行保持原行为；section 5–23 与可选24尚未迁移。定向 rustfmt、shell syntax、diff check、macOS app Cargo check 通过。未运行测试或真实系统读取。

2026-11-18 Machunt Configuration Profiles 第 5 节迁入 Rust：分别执行 `profiles list -all` 与 `profiles show`，对 stdout 以 ASCII case-insensitive 匹配 `attribute`、`profileIdentifier`、`_computerlevel`。命中后输出一条 warning、-12 分；不持久化原始 profile 内容。每条命令最多8秒、每个输出流2 MiB；查询失败、超时或输出超限提示结果不完整。`--native-configuration-profiles` 仅配合 app-integration 跳过旧 shell 区段，独立脚本不变；section 6–23和可选24未迁移。定向格式、shell syntax、diff check 和 macOS app Cargo check 通过；未运行 profiles 命令/测试或实际 profile 查询。

2026-11-18 Machunt Kernel/System Extensions 第 6 节迁入 Rust：`kextstat` 排除 Apple 行并丢弃首行表头；`systemextensionsctl list` 保留 `enabled`/`activated` 且不含 Apple/teamID 的行；每行 warning、扣 4 分。命令单次限时8秒、每个输出流2 MiB，异常状态设置结果不完整。`--native-kernel-extensions` 仅配合 app-integration 跳过旧 shell 区段；section 7–23和可选24未迁移。定向格式、shell syntax、diff check 和 macOS app Cargo check 通过；未运行测试、Machunt 或真实扩展查询。

2026-11-18 Machunt Running Processes 第 7 节迁入 Rust：读取绝对路径进程，排除系统目录，对其余项目以 codesign 输出识别 Apple、Developer ID、adhoc、unsigned、invalid；后三者每项 high/-12，临时/共享/Trash 路径另独立 high/-12。ps 8秒/4MiB，单 codesign 3秒/每流128KiB，总签名扫描45秒且最多1,000个目标；失败或限额显示通用 incomplete 状态。`--native-running-processes` 仅与 app-integration 一起跳过 shell section 7；section 8–23和可选24仍未迁移。定向格式、shell syntax、diff check 和 macOS app Cargo check 通过；未运行测试、Machunt 或真实进程签名查询。

2026-11-18 Machunt section 8 只生成 lsof 信息文本，不产生 JSON finding，应用从不显示该临时报告，现仅在独立脚本模式执行。section 9 的 `/etc/hosts` 自定义映射规则迁入 Rust，逐行 warning/-4，沿用 managed GitHub 区块、注释、默认 localhost/broadcasthost 过滤和 Hosts 路径；DNS/proxy 信息仅进入旧文本报告，不进入应用 JSON，集成模式省略。hosts read 上限1MiB、发现受300项上限约束。`--native-hosts-mappings` 与 app-integration 同时跳过旧 shell section 9；section 10–23和可选24仍未迁移。定向格式、shell syntax、diff check 和 macOS app Cargo check 通过；未做真实 hosts 或网络状态查询。

2026-11-18 Machunt sections 10–13：第10/12节浏览器扩展与近期文件清单，以及第16节下载项，仅有信息文本，app-integration 原本不显示，现只在独立脚本执行。第11节 SUID/SGID Rust 遍历沿用六个搜索根、普通文件及 0o6000 位过滤、设备边界和 `/System/` 排除；每项 high/-12 与 other count，不扩充原 UI。遍历 100,000 项/30秒封顶。第13节 shell rc 检测用 Rust regex 复现上游表达式，过滤 `path_helper` 行，每命中文件 medium/-4；每文件 1MiB 上限。两个 native flags 仅配合 app-integration 跳过脚本；section 14–15/18–23仍在 Bash，可选24待审计。定向格式、shell syntax、diff check、离线 macOS app Cargo check 通过；未运行测试或真实文件扫描。

2026-11-18 Machunt 第14节 IOC 固定路径命中与 Apple 命名 plist 非 Apple 签名检查已迁入 Rust，分别沿用 critical/-30 和 high/-12，保持 JSON 的 other-count 处理，不新增 UI 明细。plist 枚举最多1,000项、候选500项/45秒；PlistBuddy 4秒/128KiB，codesign 复用4秒/256KiB。第15节只读检查 sqlite3 可用性及 TCC 数据库能否打开；缺 sqlite3 或每个不可读 DB medium/-4，读取成功的数据原本只是 info，不采集/展示详细授权记录。`--native-known-iocs`、`--native-tcc-access` 仅配合 app-integration 跳过 shell；section 18–23仍在 Bash，section17 app 模式已有禁用，可选24待审计。定向格式、shell syntax、diff check、锁定离线 macOS app Cargo check通过；未运行测试或真实 IOC/TCC 查询。

2026-11-18 Machunt 第18节 Rust 处理隐藏 UID≥500 且有真实登录 shell 的账户（critical/-30），以及 root 下 `sudoers.d` 的 `NOPASSWD`/`ALL=(ALL` 规则（critical/-30）；非 root 仍得到一条 sudoers 可见性 warning（medium/-4）。第19节对 root 与当前 HOME authorized_keys 分别按有效公钥行计数，每个非空非注释文件 medium/-4，不输出密钥正文。User 和 system 信息行仍不进 app JSON，Native 仅维护 other count/score。DSCL 2秒/256KiB，每段用户1,000/45秒；sudoers每文件1MiB/最多1,000项，SSH key每文件1MiB。两个 native flags 与 app-integration 配套跳过旧 shell 区段；section20–23继续待迁移。定向格式、shell syntax、diff check 和锁定离线 Cargo check通过，未运行真实目录/DSCL扫描。

2026-11-18 Machunt 第20节重复 ARP MAC 告警迁入 Rust：用最多 8 秒、每流 1 MiB 的 arp -an 输出复用上游小写 MAC 正则；任意 MAC 重复时只计一条 medium/-4 other finding，不采集 gateway、Wi-Fi SSID 或 ARP 原文（这些原本仅为文本信息）。--native-network-neighborhood 与 app-integration 配套跳过 shell section 20，独立脚本行为不变。定向 rustfmt、bash -n、diff check、锁定离线 Cargo check 通过；未运行测试或 live ARP 查询。
2026-11-18 Machunt 第21节只迁移进入 app JSON 的安全更新开关：Rust 分别读取 ConfigDataInstall 与 CriticalUpdateInstall，任一值严格为 0 时计一条 high/-12 other finding；XProtect 版本 info 行不采集。defaults 每项限时 3 秒、每流 64 KiB，失败用通用备注标记扫描不完整。--native-security-updates 与 app-integration 配套跳过脚本段，独立脚本不变。定向 rustfmt、bash -n、diff check、锁定离线 Cargo check 验证通过；未跑测试或本机偏好读取。
2026-11-18 Machunt 第22节 app-integration 实际只记录 $HOME/.MacOSX/environment.plist 存在时的 high/-12 告警；PlistBuddy 输出为 info 文本，DYLD 遍历依赖只在第2节赋值的 LAUNCH_DIRS，而 app 模式跳过第2节，所以没有 app-visible DYLD finding。Rust 仅做普通文件存在性检查，不读取 plist 内容。native flag 只配合 app-integration 跳过旧节，独立脚本保持原样。定向 rustfmt、bash -n、diff check、锁定离线 Cargo check 验证通过；未做测试或真实路径读取。
2026-11-18 Machunt 第23节信任设置检查迁入 Rust：普通用户执行 user trust dump，root 再执行 admin dump；任意输出行匹配大小写不敏感的 Cert N: 仅计一条 high/-12 other finding。证书输出不持久化。security 命令每范围限时10秒、每流2MiB，失败添加通用 incomplete note。section23 配套 native flag 仅跳过 app 脚本段。应用集成1–23均已迁入 Rust 或按原 JSON 行为省略；可选24仅 standalone --deep 启用。定向 rustfmt、bash -n、diff check、锁定离线 Cargo check通过；未运行测试或信任库查询。
2026-11-18 Machunt 应用集成已去掉 /bin/bash 和 JSON 临时摘要依赖：Rust 以 100/A 初始化报告、用有效 UID 生成既有权限备注，再合并 1–23 节 native collector。macOS packager 不再把 machunt.sh 复制进 .app，许可证通知仍保留。仓库 Bash 源暂时保留 standalone --deep/report 工作流，待完整审计后再决定删除。定向 rustfmt、locked offline macOS app/packager cargo checks 与 diff check待本次实现验证；未运行测试、Machunt probes、GUI 或重新打包。

2026-11-18 BeagleX macOS 启动项审计补入 Kudu plist 启发式：临时/隐藏目录程序、curl/wget + HTTP(S) 地址、脚本工具执行编码/混淆内容，以及非标准位置程序的 RunAtLoad + KeepAlive 组合。Rust 只复核现有活动 LaunchAgents/LaunchDaemons，发现进入三语 Security 与复合审计，不执行命令或修改启动项。定向 rustfmt、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；没有运行测试、GUI、真实 plist 扫描或 Windows/Linux 构建。该切片不改变 Kudu 全扫描 partial 状态。

2026-11-18 HTCondor standalone 安装编排迁入 `runtimes/app-htcondor-installer` Rust CLI；原 Bash 主体缩为 Cargo 转发入口，支持 Windows x64 MSI、macOS x86_64 官方 tarball/launchd 和白名单 Linux 发行版。Windows MSI 与 macOS tarball 继续校验上游 SHA-256，默认临时下载目录现限制为仅当前用户访问。Linux 有意调用 HTCondor 官方 `get.htcondor.org` 安装脚本，配置其签名仓库和发行版依赖；这仍是第三方运行时，不是本项目脚本代码。上游仓库为 [htcondor/htcondor](https://github.com/htcondor/htcondor)，源码 Apache-2.0；本工程不捆绑或修改上游文件，`stable` 对应 25.0，`current` 为浮动官方通道。若以后随工程分发上游文件，须包含 LICENSE/NOTICE。原 PowerShell HTCondor 入口的主节点/执行节点、MSI 参数、计划预览和可选操作日志路径由 Rust CLI/provider 覆盖。完成调用点及发布清单审计后，2026-11-18 删除了 `scripts/compute/InstallHTCondor.ps1` 和只作 Cargo 转发的 `scripts/install-htcondor.sh`，并清理静态发布清单中的旧脚本条目；Rust CLI 是唯一项目自有执行入口。

定向 Rust 格式检查、锁定离线 `cargo check`、CLI 帮助和 macOS dry-run、POSIX shell 语法及 `git diff --check` 通过；`app-unified` macOS host check 通过但有既有 dead-code 警告。仅 x86_64 macOS 主机路径得到编译/安全运行验证；未执行下载、安装、MSI、launchd、Linux vendor installer、测试或 Windows/Linux 目标编译。

- 2026-11-18 Windows Cargo 构建动作分发迁入 Rust：新增 `runtimes/build-orchestrator`，承接 `scripts/BuildRust.ps1` 的七种 Cargo 操作、进程并发检查、动作互斥和退出码；PowerShell 入口保留本地 Rust/MinGW 引导并编译/调用 Rust runner，既有脚本调用方仍兼容。`app-unified`/`app-ui` build.rs 的 windres 错误提示改为说明 PATH 前置条件。锁定离线 macOS `cargo check -p build-orchestrator` 通过；未运行测试、PowerShell、Windows GNU 构建、Lint、Release 或 windres。旧脚本和其它非 Rust 源仍待整体审计后清理。
- 2026-11-18 构建/发行 PowerShell 编排迁入 Rust runner：新增 `BuildMain` 和 `FinalizeRelease`，以 Rust 参数验证映射到现有 `antidefender-release build-main|release|validate`。`BuildDefenderExe.ps1`、`FinalizeAntiDefenderRelease.ps1` 缩为 PowerShell 7 参数适配入口，`BuildRust.ps1` 将这些选项转给 Rust。`BuildRelease.Tests.ps1` 的静态断言已更新以匹配新入口；未运行测试。锁定离线 helper Cargo check、Clippy（warnings denied）、定向 rustfmt 通过；当前主机没有 pwsh/rustup，未验证 PowerShell AST、Windows GNU 构建或实际发行流程。

- 2026-11-18 POSIX 持久化审计改为实现共享 `KuduMalwareScanProvider` 并返回统一 advisory/progress/result；共享结果可选 warnings 与非文件审查项计数字段在空值时省略序列化。后续已在该扫描适配器中接入 ClamAV 文件结果；全量 Kudu 覆盖和文件动作仍未完成。
- 2026-11-18 新增 Unix-only `app-platform-posix::PosixMalwareActionProvider`，实现共享摘要登记接口与有界进程内授权账本。后续 POSIX ClamAV 扫描将可安全指纹化的文件发现传入该 registrar；安全打开和摘要复核继续约束授权。隔离、恢复和允许名单 provider 尚未实现，未向用户开放文件操作。
- 2026-11-18 POSIX Kudu 扫描现在在 Downloads、Desktop、Documents 中运行可取消的只读 ClamAV 扫描，并与 cron/systemd/launchctl 持久化审计合并为共享结果；不可用、过期、超时、截断和无法安全登记的发现均标记为部分结果。摘要、发现与警告展示支持简中/繁中/英语。`rustfmt` 定向文件、`git diff --check`、锁定离线 macOS `cargo check --jobs 6 -p app-platform-posix -p app-unified --bin osxutility-unified` 通过；未运行测试、ClamAV 实际扫描、GUI、Linux/Windows 构建或文件操作。

- 2026-11-18 POSIX Kudu 安全页接入共享 Material scan/action panel：新增私有隔离目录、原子预写 manifest、进程间非阻塞 flock、macOS/Linux no-replace rename、hash 校验恢复及内容 SHA-256 allowlist；POSIX ClamAV scanner 与 UI 共用同一 provider，allowlist 命中会抑制结果并撤销旧授权，读取失败时展示非 actionable 告警。Linux 数据根限制于当前用户主目录，父目录必须由当前用户拥有且不可由组/其他用户写入。移除被共享面板替代的 POSIX 只读 UI wrapper。锁定离线 macOS `cargo check`、定向 rustfmt、diff check 通过；两次编译修复摘要所有权和 edition 语法，随后修复旧面板残留字段。未运行测试、真实扫描、文件操作、GUI 或 Linux/Windows 构建。全量 Kudu 覆盖仍未迁完，不清理非 Rust 源。

- 2026-11-18 Cleaner Plus 定位按钮诊断补齐：缓存迁移、下载整理、磁盘占用三个面板仅在各自明确的 Explorer 启动失败结果上增加限频、固定且不含路径的会话诊断。过期候选、路径错误和不支持平台仍只显示页面错误；原 Activity 终态与页面结果不变。锁定离线 macOS unified-app Cargo check、三处定向 rustfmt 和 `git diff --check` 通过。未运行测试、GUI、Windows/Linux 目标编译或实际打开操作。

- 2026-11-18 POSIX 独立 YARA-X 扫描：新增 Rust scanner，支持当前用户目录和自定义文件/目录；校验活动 ReversingLabs yarc 的版本、提交、MIT LICENSE 和 SHA-256，跳过符号链接并设置有限大小/数量/时间。macOS packager 只复制活动版本资源，UI 扫描范围更新简中/繁中/英语。POSIX 在线规则更新与 Linux 安装资源部署仍未迁移。锁定离线 macOS Cargo check 成功；首轮检查错误地使用项目默认未安装 Windows target，改指定 `x86_64-apple-darwin` 后通过。未运行测试、真实 YARA 扫描、GUI、实际 app 打包或 Linux/Windows target 验证。
- 2026-11-18 POSIX Kudu 云端 YARA-X 扫描与手动更新迁入 Rust：规则源单独使用 `cloud.usekudu.com/api/yara-rules`，与 ReversingLabs 独立扫描库隔离。HTTPS 禁止重定向、60 秒总超时、50 MiB bundle 上限；共享 schema/SHA-256 校验后按 Darwin/Linux 标记编译，编译通过才切换私有缓存并保留上一有效版本。扫描复用 POSIX Kudu 文件根，限文件/目录/单文件/总字节/扫描时间/命中数量；过滤上游 noisy/filenameOnly 规则，严重度和 advisory 语义接上游；安全摘要进入现有 allowlist 与动作账本。统一 Material 安全页在 POSIX 开放手动更新并本地化进度/错误。目标 macOS locked offline `cargo check`、定向 rustfmt、`git diff --check` 通过；无测试、真实网络更新/扫描、GUI、文件动作、Linux/Windows target 或 app 打包验证。`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 仍为 false，未清理旧语言源码。
- 2026-11-18 POSIX Kudu 双扩展启发式与 YARA 缓存解耦：云端规则未下载/不可用时仍在有界文件遍历中检查伪装名称；命中基于同一拒绝符号链接读取快照生成 SHA-256，走既有授权账本，标记为高危启发式；同路径已有 YARA 签名命中时避免重复结果。签名缓存不可用单独标记 warning/partial。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 与 `git diff --check` 通过；未运行测试、实际扫描、文件动作、GUI 或 Linux/Windows 构建。全量 Kudu 覆盖未完成，不清理旧语言源码。
- 2026-11-18 macOS Kudu 原生代码签名阶段迁入 Rust：针对发现的 `.app`/`.dylib`/`.so`/`.bundle` 文件运行固定 `/usr/bin/codesign --verify --deep --strict`，区分有效/未签名与明确篡改；单目标 10 秒、诊断 64 KiB、发现和读入设限，支持取消，命中目标验证前后摘要不变才登记处置授权。Linux 仍使用平台检测的 ClamAV；macOS 代码签名独立运行，并保留本机另装 ClamAV 时的额外扫描。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 和 `git diff --check` 通过；未运行测试、实际签名检查、篡改样本、文件动作、GUI 或 Linux/Windows 构建。Kudu 全量覆盖仍 false。
- 2026-11-18 POSIX Kudu 扫描根按 Darwin/Linux 上游清单扩展，并逐根遵守 maxDepth/maxFiles。macOS 显式使用 `/private/tmp` 以覆盖 `/tmp` 符号链接别名。根保持原生 PathBuf；完整路径无法用 UTF-8 表示时会跳过并标记 partial，避免损坏威胁路径及文件动作授权。整体使用既有 20,000 文件、100,000 目录等上限，规范化和去重根/文件并保持不跟随符号链接；动作授权根与发现范围同步。为了不扩大递归杀毒范围，ClamAV 仍仅递归扫描三个常用用户目录，YARA-X/双扩展/macOS codesign 使用平台扫描根。定向 rustfmt、`git diff --check`、锁定离线 macOS unified app Cargo check 通过；未运行测试、真实扫描、文件动作、GUI 或 Linux/Windows 构建。全量 Kudu 覆盖仍 false。
- 2026-11-18 POSIX Kudu 系统完整性阶段迁入 Rust：拒绝符号链接并安全读取 `/etc/hosts`，复用上游受保护域名与安全映射清单，限制 1 MiB/8 KiB/20,000 行/256 advisories；异常、格式错误及限额通过 partial warning 明示，发现作为非文件 SystemIntegrity advisory，不接入文件处置账本。UI 的标题、位置和 warning 支持简中/繁中/英语。锁定离线 macOS `cargo check`、定向 Rust 2021 rustfmt 与 `git diff --check` 通过；未运行测试、Hosts 运行检查、GUI、Linux/Windows 构建或打包。Kudu 全量覆盖仍 false。

2026-11-18 并行完成四个 Rust 迁移切片：POSIX 独立 ReversingLabs YARA-X 手动更新接入原安全页并以限为 3 个有效版本的目录和原子活动指针安装；POSIX Kudu 增加复用 Windows 共享规则的有界脚本内容检测、三语指标详情和摘要授权；Cleaner Plus 设置页目录读取异常写入去重的会话 Activity；Defender 联合扫描策略解析接受大小写变体。ReversingLabs 来源、动态 develop 提交 SHA 与 MIT 许可证记录在需求文档及规则版本 manifest 中，下载源码保留原 LICENSE，无本地规则修改。规划文件已迁入 documents/planning/<task-id>/ 并纳入 Git。

定向 Rust 2021 rustfmt、git diff --check 通过。统一 Cargo.lock 刷新后，离线 macOS target 的 app-unified locked check 通过（app-core 作为依赖同时编译）。未运行测试、真实 YARA 更新/扫描、Windows/Linux 目标构建、实际 UI 或包组装；Windows app-cli check 仍受仓库既有 Windows-only 重复定义编译错误阻断。Kudu 全覆盖标记保持 false，Python 保存失败诊断和 Linux YARA 资源部署仍有缺口，未清理旧源码。

2026-11-18 第二轮并行 Rust 迁移完成四个切片：

- Cleaner Plus 切换/重置目录时，定位文件原子写入或删除失败将生成去重且不含路径、底层错误的会话 Activity 事件；页面仍展示原始操作错误，成功后重置去重状态。
- Linux 独立 YARA-X 扫描器增加 APPDIR、XDG 数据目录和可执行文件安装前缀的资源发现；空 `XDG_DATA_DIRS` 使用标准共享目录回退。资源继续通过原 manifest、许可证、引擎和摘要校验；本工程尚无 Linux packager 复制流程。
- Defender maintenance app-cli 模式解析接受 ASCII 大小写变体，并静态核对 PowerShell ValidateSet 中的 19 个模式仍有 Rust 分支。
- Linux POSIX Kudu 新增一次临时 file-list ClamAV 扫描，覆盖上游支持扩展名中、位于原三个递归根目录外的有界发现候选。20,000 路径、8 MiB 清单、50 MiB 单文件、4 GiB 累计文件量，结果纳入摘要授权账本与 500 项总上限；跳过或不完整情况标记 partial。官方接口说明见 [ClamAV scanning documentation](https://docs.clamav.net/manual/Usage/Scanning.html)。

定向 Rust 2021 `rustfmt --check` 与 `git diff --check` 通过。锁定离线 `cargo check --jobs 6 -p app-unified --bin osxutility-unified --target x86_64-apple-darwin` 通过，含既有 dead-code 和依赖 future-incompatibility 警告。曾尝试合并检查 `app-unified` 与 `app-cli`；app-cli 拉入 Windows-only 平台 API 后无法在 macOS target 检查，并遇到已记录的 Kudu recovery 重复定义，因此该组合不代表受支持验证。未运行测试、Linux/Windows target、ClamAV/YARA 运行、Linux 安装包、GUI 或设备验证。Kudu 全覆盖仍 false，未清理非 Rust 旧源码。
2026-11-18 四项 Rust 迁移批次：Defender app-cli 统一 ASCII 大小写参数解析、拒绝重复参数和带值开关；两份 PowerShell 兼容入口设置 UTF-8 控制台输出并读取 `ANTI_DEFENDER_PROJECT_ROOT`，同步 `Sha256Sums.txt` 中的两个脚本摘要。静态比对确认两项摘要与实际文件一致；包装器仍被测试、README 和归档调用引用，暂不删除。

POSIX Kudu provider 读取和更新上游既有 config.json，限制 1 MiB、拒绝符号链接并复核打开文件的设备/inode。写入在同目录以 `0600` 创建临时文件、同步后原子替换，并在替换前复核原文件身份和配置内容；设置更新保留根层其它字段及未修改的嵌套设置。其 exclusions 复用共享 schema，在 POSIX YARA/脚本发现和 macOS codesign 阶段应用。非空 exclusions 时跳过无法表达过滤规则的 ClamAV 递归调用并标记 partial；Linux 的有界发现文件清单仍接收已过滤候选。统一 Rust Material Kudu 设置面板现已在 POSIX 提供查看、添加和删除 exclusions 的入口，共享清理设置也可编辑，Windows 专属注册表备份模式控件仍只在 Windows 显示。锁定离线 `x86_64-apple-darwin` Cargo check、定向 rustfmt 与 `git diff --check` 通过；未运行测试、Linux 目标构建、真实写入、扫描、处置动作或 GUI。

新增 Rust `app-linux-packager`，输出固定 `/opt/osxutility` 布局的 tar.gz，检查输入 ELF 为 x86_64/AArch64、拒绝覆盖现存输出、写入确定性 tar 元数据，并附带图标、desktop entry、项目第三方声明及 LICENSES 树。可选 YARA-X bundle 需匹配编译引擎版本并校验 manifest 来源/提交/许可字段、MIT LICENSE 文本、compiled rules SHA-256 和当前引擎反序列化/规则数。locked/offline `cargo check -p app-linux-packager --target x86_64-apple-darwin` 通过；没有 Linux ELF，因此未组装实际归档，也未构建/运行 Linux app，release orchestration 尚未接入。

Cleaner Plus 残留卸载列表的注册表路径文本新增复制上下文菜单及复用现有简中、繁中、英语文案的成功提示；无文件路径打开/定位操作。

Linux 打包器在原子发布前将 Unix 归档设置为可分发的 `0644` 权限，避免临时文件 `0600` 权限随重命名保留。

锁定离线 `cargo check --jobs 6 -p app-linux-packager --target x86_64-apple-darwin` 与 `cargo check --jobs 6 -p app-unified --bin osxutility-unified --target x86_64-apple-darwin` 通过，存在既有 dead-code 与依赖 future-incompatibility 警告。所有本批次 Rust 文件的 Rust 2021 `rustfmt --check`、`git diff --check`、哈希清单按摘要排序检查及两份 PowerShell 脚本摘要校验通过（`Sha256Sums.txt` 仍提示 CRLF 归一化）。未运行测试、Windows/Linux 目标构建、真实扫描、Linux 归档组装、UI 或设备验证；Kudu 全覆盖标记仍为 false，非 Rust 清理继续等待全部组件完成迁移与引用审查。

2026-11-19 第四轮：Cleaner Plus 全盘大文件结果补齐路径右键复制、打开和定位；Windows Store AppX 预检在 Store 已注册时提示设备禁用策略但不会尝试重新注册；Linux `package-unified-linux --build <output.tar.gz> --target <triple>` 以 Cargo `--locked --release` 构建统一 Rust app 后复用 ELF 验证与既有归档流程，旧预构建 ELF 用法不变。POSIX Kudu 上游阶段对照无新增已确认缺口。定向 Rust 2021 `rustfmt --check`、`git diff --check` 通过；locked/offline `cargo check --jobs 6 --target x86_64-apple-darwin -p app-linux-packager -p app-unified` 通过，包含既有 dead-code 及 dependency future-incompatibility 警告。未运行测试、Linux/Windows 目标构建、实际 Linux 归档、扫描、Windows 运行或 UI 验证；全量迁移和旧语言清理仍未完成。



2026-11-19 第五轮 Rust 迁移完成：删除两个纯 Rust-packager 转发 shell wrapper 并更新 README；补齐 ClamAV active-version 运行核验和 Win11 回滚 journal 的注册表快照检查；Cleaner Plus 全盘扫描依磁盘介质选择 12/2/4 worker，并将所有 MFT 失败根目录送入最多 24 worker 的共享目录队列。保留每盘 4096 待处理目录限制。Kudu 与 PowerShell  reachability 审计未发现其他可安全迁移的活动差异。静态格式检查、`git diff --check` 和锁定离线 macOS host Cargo check 通过；没有运行测试、Windows/Linux target 构建、真实扫描/注册表行为、GUI 或平台包验证。Windows-only 修改未在本机 target 编译。整体迁移和旧语言清理继续未完成。

2026-11-19 第六轮 Rust 迁移：Cleaner Plus 规则 scan/cleanup worker 当前任务代次断连时新增最多三次、无路径的 Activity 诊断；Windows Kudu 扁平云 YARA bundle 编译关闭 ambient include，独立受限规则树编译不变。PowerShell 可达性审查未发现新增活跃缺口。修正了规则表列缩放、POSIX Kudu exclusions 和 pi-rust `prepare_extensions` API 可见性的旧台账记录；pi-rust extension diagnostics 注入仍因 pinned API 没有安全 seam 而待迁移。Rust 2021 `rustfmt --check`、`git diff --check` 通过。未运行测试、构建、Windows/Linux target 编译、扫描、GUI 或平台运行验证；没有删除旧语言或供应商源码，Kudu 全覆盖及整体迁移仍未完成。

## 2026-11-19 第七轮 Rust 迁移
- Cleaner Plus Windows 登录入口保留 --startup 标识，但不再以它强制隐藏窗口；初始状态依据已保存的托盘和启动隐藏偏好，与旧 Python 条件一致。
- Kudu Security 共用 Material 页新增折叠覆盖卡片，从实际 scanner provider 读取根目录、每根最大深度/文件数及扩展名，使用简中、繁中和英语。Windows 使用自身 roots/扩展常量；POSIX 使用其配置 roots 和 YARA discovery 扩展集合。卡片展示不代表完整扫描阶段迁移，Kudu 全覆盖仍为 false。
- 三项独立审计中，Cleaner Plus 确认并修复一处启动偏好差异，Kudu 确认并修复覆盖说明 UI 缺失，PowerShell/build-release 未发现新增活跃差异。BuildRust.ps1 仍用于 Windows clean-checkout bootstrap；未删除 legacy、vendor 或 upstream 源码。
- pinned pi-rust 的 durable SQLite writer 是显式旁路，不会替代普通 JSONL/SessionStorage 写入；应用未启用 durable-sqlite。完整 storage/recovery/retention 契约仍待设计。
- 五个 Rust UI/provider 文件的定向 Rust 2021 rustfmt 与 git diff --check 通过。main.rs 全文件格式检查仍报告既有模块顺序/格式差异。未运行 Cargo build、测试、扫描、GUI、Windows/Linux target build 或平台运行验证。

## 2026-11-19 Cleaner Plus 托盘行为补齐

Rust 托盘图标左键单击切换窗口显示与隐藏，点击可恢复最小化窗口；上下文菜单仍单独恢复窗口。Windows 双击后的尾随释放事件会被忽略，macOS/Linux 在 500 ms 内的重复释放只触发一次切换。完成静态审查后记录定向格式检查与 diff 检查结果；未做 Windows/macOS/Linux 桌面运行验证。

## 2026-11-19 Kudu CVE 计划任务兼容

Windows 计划 runner 对已保存的 `cve-scan` 任务调用现存只读凭据 provider，按上游调用契约查询第一页并把结果数量写入 Kudu 扫描历史。没有新增安装应用清单提交或漏洞修复行为；新建任务列表仍不展示 CVE。同步网络请求前后检查取消状态，provider 失败沿用 partial/error 记录。已完成源码复核与定向格式/whitespace 检查；未运行构建、测试、Windows target 编译或真实 Cloud 查询。POSIX 端现支持 CleanerSystem scan-only 计划；其它 Windows-only 任务仍会被跳过并报告 partial。

## 2026-11-19 POSIX Kudu scan-only 定时系统清理

macOS/Linux 统一 Automation 页接入 POSIX schedule store、使用本地时钟的进程内 runtime、系统清理扫描器及扫描历史。复用现有 Kudu schedule schema 和仓库里的 Darwin 27 项、Linux 23 项目录及 1 项单文件规则；规则仍来自 pinned Kudu MIT source tree（SourceManifest v3.8.0 / `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`），本次不修改/复制上游规则或实现。扫描器拒绝跟随 symlink、检查 canonical 子树边界、跳过 `needsAdmin`、把 managed cleanup 标为 unsupported，并限制目标数、目录项、深度、候选数和 120 秒运行时间。POSIX UI 只允许 `CleanerSystem`；旧计划的其它任务会跳过并报告 partial，`auto_apply` 会忽略；新计划明确关闭无对应环境探测的条件。runner 仅扫描并在 `history.json` 写入类别计数，不调用删除接口；history 限制 200 条、4 MiB。DST gap 跳过，fold 运行一次并选择较早 UTC 时刻；scheduler 仅在应用运行期间活跃，退出前取消 runner 再停止 runtime。

复核中修正一处扫描器 `Result` 类型错误、面板对 Windows 本地时间 API 的平台依赖、schedule runtime trait-object coercion 与一处 UI borrow。第二轮复核后，completion API 会报告状态是否真正提交；已完成扫描即使计划被修改仍保留数量历史并标记 partial，取消中的扫描不记历史；繁忙分支只在延期提交成功后报告延期。worker 在发出完成消息前释放 run guard，主线程只 join 已结束 worker，退出最多等待 8 秒；runner 的 POSIX 提示和授权原因均使用三语字典。扫描依赖路径级元数据检查，没有使用 descriptor-relative 遍历，因此并发文件系统变化仍可能与检查竞态；当前计划 runner 只读取候选并记录数量、不删除文件，任何 POSIX apply 功能都需要先重新设计该边界。验证：定向 Rust 2021 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过，仍有既有 `app-integration`/Homebrew dead-code 与依赖 future-incompatibility 警告。未运行测试、Linux target 构建、DST 实际运行、系统扫描、GUI 或 app packaging；不能据此证明运行时或跨平台调度行为，整体 Kudu 覆盖标志继续为 false，也未删除 Swift/Python/C# 等旧源码。

2026-11-19 Cleaner Plus 磁盘空间 worker 断连诊断：Rust Windows Cleanup 页遇到扫描、删除或定位 worker 通道断连时，写入最多三次固定文本 Activity 会话错误；不记录异常详情、文件名或路径。现有页面错误和删除不确定性处理不变。Rust 2021 `rustfmt --check` 与 scoped `git diff --check` 通过；未运行测试、构建、Windows target 编译或运行。Python 源码保留。

## 2026-11-19 Batch 19 迁移记录

- Windows Kudu invalid shortcut provider 收紧断链分类，避免访问拒绝或离线共享被 `Path::exists()` 误报为无效目标。改动只影响候选识别；既有身份复扫与用户确认不变。
- Machunt authorized_keys 可读性检查与上游 Bash effective-UID 语义对齐，使用 `faccessat` 的 `AT_EACCESS`；继续限制普通文件、非阻塞打开和最大读取量。
- Android `check` 增加 Xiaomi-family 的 no-op input permission probe；status JSON 和其他品牌不执行探测。
- pi-rust `/` autocomplete 缺失派发层，单独建议可能误把命令作为普通 prompt；本轮未迁移。Kudu POSIX SQLite VACUUM 也未实现，仍需数据库/sidecar identity VFS 与 partial/cancellation contract。
- 验证：Rust 2021 定向 rustfmt、`git diff --check` 与 macOS host `app-unified` locked/offline cargo check 通过。Windows-only `app-cli` 未在 macOS host/typechecked；Windows target 标准库未安装。无测试、UI、设备或真实文件清理验证。

## 2026-11-19 四路 Rust 迁移复核结果

- pi-rust double-Esc 偏好和 Material composer 逻辑现已实现；独立审查通过，保留 egui 无逐事件时间戳造成的低概率时序差异说明。
- Kudu 行为对照源为 [AdventDevInc/kudu](https://github.com/AdventDevInc/kudu) v3.8.0、commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`、MIT；本轮未复制或修改上游源。当前只迁入 Windows Recent 与 Office Recent 目录的直接 `.lnk` 子集。候选默认未选中，批量全选跳过这两类，Material 页面提供三语分页审核和现有回收站处置。Windows 注册表 MRU、Jump Lists、macOS/Linux traces 和 shell history 仍未迁移。清理收据 `path_logging=false` 时，现有 provider 会在持久化前去掉明细路径。
- POSIX 上游审计确认 exclusions 编辑入口已经存在，本轮没有其它适合独立迁入的安全扫描差异；Cleaner Plus 断连诊断已单独提交为 `e5ed5d76`。
- 定向 Rust 2021 `rustfmt --check`、`git diff --check`、Windows 规则 JSON 解析和 planning validator 通过。锁定离线 `cargo check --jobs 6 -p app-unified --bin osxutility-unified --target x86_64-apple-darwin` 通过，存在既有 dead-code 与 `block` future-incompatibility 警告。当前主机只有 macOS Rust target；Kudu Windows provider 分支没有 target 编译覆盖。未运行测试、release build、Windows/Linux build、GUI 或平台运行验证。
- 当前 tracked source 数量：Swift 0、C# 0、Python 3、PowerShell source (`.ps1`/`.psm1`/`.psd1`) 220、JS/TS 553（含 1 个 `.mjs`）、Rust 720 `.rs`、shell 4、cmd/batch 1。Rust 总量含 vendored/upstream；Python 和 JS/TS 仍含上游源码。没有删除 legacy 源码，Kudu 完整覆盖和项目整体迁移继续未完成。
- Cleaner Plus、pi-rust 与 Kudu 三个问题提交 `e5ed5d76`, `1ef8cebe`, `b619f0c8` 已推送；推送后 `origin/main` 与本地代码提交 `b619f0c83c140300942e92ab4afa4c396e2f585b` 一致。

## 2026-11-19 Batch 20 迁移记录

- Machunt section 16 新增 macOS 最近下载 quarantine xattr 只读报告，按 14 天/深度 2/entry-time-xattr-finding 上限扫描 Downloads 与 Desktop，并使用 no-follow/nonblocking 文件句柄及身份复核。源参考为本工程内带 MIT 声明的 `mobinert/machunt` v2.0.0；提交 `f5cac4e5`。
- pi-rust 原生扩展运行活动面板现包括直接命令回调的受限状态与耗时，不保留参数和结果，命令/工具历史各最多 64 条；提交 `597ee458`。loader diagnostics 仍需上游有界注入/读取接口，避免绕开资源预检和 lease 生命周期。
- Android `status-json` 提升到 schema v6，将小米系 `inputBlocked` 检查加入序列化快照；confirmed 为 bool，unknown 为 null + `unconfirmedFields`，非适用品牌维持上游 false 语义。Windows-only CLI/provider 未 target-compile；Android status JSON v6 功能提交 `e049149c`。
- Windows Kudu registry MRU 需要独立分组快照、重验证、全量备份和部分失败处理契约，当前 Rust generic registry action 不足以安全实现；本批没有迁移 MRU。
- tracked source count 为 Rust 725、JS/TS 553、PowerShell 229、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；不作为完成率。无旧源码删除。
- 验证：定向 Rustfmt 与 `git diff --check` 通过；`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过，保留既有 dead-code/future-incompatibility warnings。未运行测试、Windows/Linux target、设备、GUI 或实际 Machunt 扫描。

## 2026-11-19 Batch 22

Pi Material Agent 增加一组可映射到已有 Rust 路由的 slash 行为：新会话、关闭窗口、模型选择、展开资源区、打开会话选择器、注册扩展命令、提示模板和技能。补全包含 `/new`、`/quit` 两个可见别名；隐藏别名只接受手动输入。`/help` 以及未迁移的其它 pinned 内建命令展示三语提示，不进入模型 prompt，也不会被同名扩展/资源覆盖。其余 upstream 内建命令和完整帮助继续未迁移。

Cleaner Plus 设置审计确认仅有 `sidebar_style` 图文排列差异需更广泛导航与图标设计，本批不以占位 glyph 凑功能。Android `devices` 空列表提示补上数据线、USB 授权、无线调试和准备指南。tracked 源文件数量仍不是迁移率；本批未清理旧语言源码。Rust 2021 定向 rustfmt 与 `git diff --check` 通过；锁定离线 macOS `app-unified` host Cargo check 通过并记录于 Batch 22 规划日志。没有运行测试、GUI、扩展回调、设备或 Windows/Linux target/运行验证。

## 2026-11-19 Batch 23

- Pi Material Agent 新增 `/thinking`（隐藏上游别名 `/think` 仅手动可用）：无参数打开当前模型过滤后的级别选择器，参数接受七种上游级别并通过已有 setter 设置；错误/不可用提示三语本地化。新增 `/compact` 复用现有 compact action 和会话/轮次 gate，输入参数按上游忽略。
- Cleaner Plus 规则页新增临时原始顺序/名称/路径排序，不修改保存的 interleaved order；只有原始模式允许拖动和上下移动，路径复制/打开/显示动作仍保留。Batch 23 当时大小估值尚未关联到规则行；后续实现已把共享估值接入，并支持按大小和方向排序（Batch 30 复核）。
- Android `finalize finish` 仅在检测到开发者选项仍开启时显示安全收尾提醒、手机设置路径、改动保持说明和 Rust `dev-off --confirm` 命令；未改动确认、设备行为、退出码或 JSON。
- 当前 tracked source inventory：Rust 726，JS/TS 553，PowerShell-family 229（含 `.ps1xml`），Python 3，shell 4，cmd/batch 1，Swift 0，C# 0。文件数不是迁移率，本批没有删除 legacy/upstream 源码。
- 验证：5 个修改 Rust 文件的 Rust 2021 `rustfmt --check` 和 `git diff --check` 通过；`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过，保留 app-integration/Homebrew dead-code 警告与 `block 0.1.6` future-incompatibility 提示。联合检查 app-cli 的 macOS host 尝试在 app-platform-windows 失败，因 Windows 专属 API/条件代码；没有 Windows/Linux target 编译证据。未运行测试、GUI、设备或实际跨平台运行验证。

## 2026-11-19 Batch 27

- 统一 Material Monitoring 页新增 Windows-only Kudu 硬件卡片：CPU/GPU 温度后台采样按 5 秒成功间隔、失败后 15 秒退避；磁盘健康首次异步读取并可手动刷新。首屏加载和刷新等待有 loading/spinner 状态，错误、空数据及字段标签提供简中/繁中/英语。
- 复用现有只读 Windows provider；没有安装/启动硬件驱动，也没有触发磁盘变更。温度 provider 依赖用户已安装的 LibreHardwareMonitor 或 OpenHardwareMonitor WMI provider。旧 Kudu 监控中的完整图表、进程树处置和持续 CPU 告警仍未迁入。
- 锁定离线 macOS `app-unified` host Cargo check、三个变更 feature 文件定向 Rust 2021 rustfmt、17 键三语静态审计、`git diff --check` 和 planning validator 通过；保留已有 Android integration/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。host check 未编译 `cfg(windows)` 新面板；Windows 标准库目标未安装且无 `rustup`。未运行测试、Windows UI、WMI 或运行时验证。

## 2026-11-19 Batch 28

- Windows Kudu Material 面板增加严格沿用共享 `has_sustained_high_cpu` 条件的提醒：五个最近有效 quick-stats 样本都高于 90%，每秒异步采样，可关闭；采样错误显示三语提示并等待两秒重试。
- Pi Material Agent 增加 `/export [md|markdown|html|jsonl]`，默认 Markdown，通过固定 pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` 的 export API 和当前保存文件对话框导出。来源 MIT。
- macOS Machunt 扫描 Safari/Chrome/Brave/Edge 扩展，并以有界、只读的 report notes 显示名称和位置；不计入风险分数。扫描最多 5 秒、4000 个目录项、200 条扩展记录，manifest 最多 128 KiB；使用 no-follow/nonblocking 打开及文件身份复核。参考本地 Machunt v2.0.0 MIT 源码，但未找到可记录的精确 commit。
- Android CLI `android` 空参数和首参数 help 在初始化取消处理器前显示原帮助，避免仅查看帮助时访问 ADB/设备。
- macOS host 锁定离线 `app-unified` Cargo check 通过；定向 rustfmt、25 个相关/新增三语键检查及 Machunt 占位符检查、`git diff --check` 和 planning validator 通过。完整 `security_ui.rs` rustfmt 只报未改区域既有格式差异。没有运行测试、Windows target build/UI、Android 目标 CLI 或真实 Machunt 扫描；Windows cfg 分支未由 macOS host check 覆盖。保留现有非 Rust 和上游源码，整体迁移未完成。

## 2026-11-19 Batch 29

- Android 设备检查 Material 卡现在展示屏幕尺寸与折叠屏比例估算，并展示小米系输入注入探测状态；后者沿用有界 `KEYCODE_UNKNOWN` 探测，其他品牌显示不适用。CLI 复用同一摘要以避免重复探测。8 个 UI 文案提供简中、繁中和英语。
- Pi Material Agent 新增 `/tree`、`/fork`、`/clone` 及自动补全，复用既有 Rust 会话动作和 gate。固定 pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`，MIT。
- Windows Kudu MRU 审计结论：固定 Kudu v3.8.0 commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（MIT）的 HKCU MRU 行为需要分组身份快照、实时复核、排序列表和非提权恢复备份；现有 Rust cleaner/provider/UI 无此契约。本批未实现。
- macOS quarantine SQLite 审计结论：上游清理会删除 `LSQuarantineEvent` 并截断 WAL checkpoint；现有 POSIX provider 只有锚定文件级截断/删除操作，缺 SQLite descriptor-anchored VFS、主库及 sidecar 身份管理和部分 checkpoint 结果。本批未实现。
- tracked source inventory 按固定扩展名重新清点：Rust 728、JS/TS 552、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；计数不代表迁移完成率。未清理旧语言/上游文件。
- 定向 Rust 2021 `rustfmt --check`、8 键三语静态检查、`git diff --check` 和锁定离线 macOS `app-unified` Cargo check 通过，保留既有 dead-code 与 `block 0.1.6` future-incompatibility 警告。复核时为 `kudu_recovery.rs` DPAPI helper 补上 Windows 条件编译，避免非 Windows 下重复定义。额外 `app-ui` macOS host check 仍在 Windows-only provider 的 `std::os::windows` API 等平台符号处失败，不能代替 Windows target 编译；Windows target 标准库不可用。未运行测试、Android 设备、Windows/macOS target、GUI 或平台清理操作。

## 2026-11-19 Batch 30

- Android CLI `android check` 显示现有摘要中的屏幕尺寸和折叠比例估算，明确不是铰链检测；status-json schema 无变化。
- Pi Material 新增 `/version`、隐藏手动别名 `/v`，显示 pinned pi-rust host 版本；三语信息提示及 `/version` 补全已接入。
- Windows Kudu 进程搜索增加安全验证后的父 PID：只有当前快照含父进程且父子启动时间均已知、父时间更早才显示。其余进程动作未改，三语说明强调缺少/未知/复用 PID 情况不建立关联。
- Cleaner Plus 全部旧顶层页面路由复核未发现高置信度缺口；按大小排序已经基于规则估值实现，修正了早期日志中仍列开放项的状态。旧源码继续保留。
- tracked 源库存仍为 Rust 728、JS/TS 552、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0；该统计不表示完成率。
- 定向 Rust 2021 rustfmt、文案三语/占位符检查、`git diff --check` 和锁定离线 macOS `app-unified` host Cargo check 通过；没有运行测试、设备、GUI、Windows target 或真实进程终止操作。Android CLI 目标包未在此 host 编译。全工程迁移与 legacy 清理仍未完成。

## 2026-11-19 Batch 31

- Kudu 性能历史页增加 1/5/15 分钟选择，保留最多 901 个一秒采样，并以最多 120 个图点展示 CPU、内存、磁盘读写及网络收发。图表首屏只在等待采样或尚无错误时显示加载状态；采样失败沿用现有错误卡片。高 CPU 告警仍取最近五个样本，不改变阈值语义。
- Pi Material Agent 新增 `/changelog` 与 `/changelog all`，复用固定 pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`（MIT）的 bundled changelog API，使用现有 Material Markdown 渲染，无网络访问；自动补全和简中、繁中、英语提示已接入。
- Windows Defender CLI 新增五组 legacy PowerShell `ValidateSet` 值校验，覆盖入口的 19 个旧模式，大小写不敏感；非法值和缺值沿用 CLI 参数错误码 2。Rust-only 模式跳过此 legacy 验证。
- macOS quarantine SQLite 与 Windows 注册表 MRU 本批保持为安全契约待迁项；本批没有清理 Python、PowerShell、JS/TS 或上游文件。
- 验证：macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，含既有 dead-code 与 `block 0.1.6` future-incompatibility 警告；统一 UI 变更文件 Rust 2021 `rustfmt --check` 通过；11 个新增三语键唯一且无占位符不匹配；`git diff --check` 通过。`app-cli/main.rs` 整文件 rustfmt 检查报告两个未改动区域的历史格式差异，新增代码未出现格式差异。该 macOS host 检查不编译 `cfg(windows)` 性能面板，CLI 与 Windows UI 均未在 Windows target 编译；无测试、设备、GUI 或运行时验证。
- 2026-11-19 Batch 33：Pi Material `/help`、`/?` 输出三语命令目录，按当前 Material 已映射功能列出内置命令和活动会话动态命令；动态名称经白名单、80 字符和每类 32 项限制，不渲染插件描述。host Cargo check、定向 rustfmt、本地化、diff 和 planning 校验通过；未运行测试或 GUI。tracked Rust 源文件提交后为 730，整体迁移继续进行。
- 2026-11-19 Batch 34：Pi Material `/reload` 复用既有 Rust 资源重载和状态卡；保留 idle-only 门槛、避免重入，并在 `/help`/autocomplete 中列出。macOS host Cargo check、定向格式/本地化、diff 和 planning 检查通过；未运行测试或 GUI。

## 2026-11-19 Batch 39 Material Provider 命令

- Pi Material 聊天增加 `/provider`：无参数打开当前模型选择器；Provider ID 仅匹配活动会话的已加载模型；add/new 和 remove 导航到现有设置及移除确认流程。成功切换后保存默认 Provider/模型，失败时给出三语提示。显示名别名与移除目标预选仍未实现。
- 锁定离线 macOS host `app-unified` Cargo check、定向 Rustfmt、三语键审计、差异检查与 planning 校验通过。未运行测试、GUI、Windows/Linux target 构建或跨平台运行。

## 2026-11-19 Batch 40 Pi Material 设置与图片显示

- Material Agent `/settings` 导航至既有 Agent Settings，`/images` 为当前聊天面板提供三语缩略图显示/隐藏选择。隐藏预览保留消息图片计数和模型请求附件，不调用缩略图解码入口；选择后显示三语结果。
- 当前 Git tracked 源家族清点为 Rust 737、JS/TS 552、PowerShell 系列 220、Python 3、shell 4、cmd 1、Swift/C# 0；文件数不代表功能迁移率，旧源码继续保留。
- 锁定离线 macOS host Cargo check、定向 Rustfmt、9 键三语静态审计、差异检查与 planning 校验通过。未运行测试、GUI 或 Windows/Linux target 编译/运行；全工程迁移仍未完成。

## 2026-11-19 Batch 41 Pi Material `/tools`

- Pi Material `/tools` 现提供当前会话内的五个上游内置工具切换：`read`、`bash`、`edit`、`write`、`docs`。使用异步 Material 选择器，支持批量勾选、应用和取消；加入 `/help`、自动补全及三语状态提示。
- app-agent worker 查询 harness registry 和 lane active set；空 active set 按 pi-rust 的默认全启用语义扩展。提交仅允许变更这五个 selector 项，后端拒绝删除/改动其他 app 或扩展工具。更新复用 `AgentLane::set_active_tools`，不重新构造已审批的工具包装。
- 本机完成 focused formatting、三语键审计、whitespace 和 plan 格式检查；锁定离线 macOS `app-unified` host Cargo check 结果及警告列在 Batch 41 planning 记录。未运行测试、GUI 或实际交互；Windows/Linux target 与运行时仍未验证。整体 Rust 迁移和旧语言清理未完成。

## 2026-11-19 Batch 42-43 Pi Material

- Batch 42 `/hotkeys` 以 Material Markdown 显示实际快捷键；运行中纯 `/tools`、`/images`、`/help`、`/hotkeys` 可通过队列控件打开本地 UI，带附件仍走既有队列逻辑。Batch 42 提交 `f121626e` 已推送。
- Batch 43 `/scoped-models` 读取、编辑并保存 pi-rust `scoped_models` 设置；Ctrl+P 在 composer 聚焦且会话可切换模型时循环当前 authenticated catalog 的范围。活动模型不在范围时保留为循环锚点，切换不改默认模型。保存使用 `provider/model` 以区分跨 provider 同 ID，并保留当前目录未匹配的旧设置项。
- Batch 43 的定向 Rust 2021 格式、13 个本地化键唯一性/三语检查、差异检查及 planning 格式检查通过。锁定离线 macOS `app-unified` host Cargo check 通过，含既有 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。没有运行测试、GUI、Windows/Linux target 或运行时验证；全工程 Rust 迁移及 legacy 清理仍未完成。

## 2026-11-19 Batch 44 与迁移快照

- Pi Material `/history [older|newer|latest]` 已把 pinned pi-rust 的转录浏览行为映射为当前分支消息列表的视口移动，不改变会话树/消息数据，支持纯命令在运行时本地处理；附件继续走原队列路径。
- Git tracked 文件清点：Rust 739、JS/TS 553、PowerShell-family 229（含 `.ps1xml`）、Python 3、shell 4、cmd/batch 1、Swift 0、C# 0。语言文件数不是迁移率：其中包含上游源、构建与发行工具、测试和兼容入口。JS/TS 主要属于 Kudu 上游；Python 主要属于 Cleaner Plus 上游；PowerShell-family 包含 Win11Debloat 上游和仍在使用的兼容/引导脚本。
- Batch 44 定向格式/本地化检查、差异与 planning 校验、锁定离线 macOS host Cargo check 通过。未运行测试、GUI、Windows/Linux target 构建或运行。Kudu 全量扫描覆盖、macOS quarantine SQLite 安全操作、其他 pi-rust CLI/TUI parity、legacy 可达性审计及清理继续开放；Windows 8 组注册表 MRU 与 Recent/Office `.lnk` 清理已有 Rust 实现，Jump Lists 由上游明确排除以保留固定项目。全工程 Rust 迁移尚未完成。

## 2026-11-19 Batch 45 macOS quarantine preview

- Added a macOS-only aggregate preview for `LSQuarantineEvent` in the pinned Kudu `QuarantineEventsV2` database. The Rust panel displays only the positive row count, does not show event data, and stores the result in a non-selectable `read_only_summaries` field separate from deletable candidates.
- SQLite opens read-only/no-follow/immutable through the retained `Library/Preferences` directory descriptor. DB size is capped at 128 MiB; query work has a 2-second progress deadline and cancellation hook. Existing WAL/SHM/journal sidecars, an unreadable or busy database, empty count, query/schema error, cancellation/timeout or changed file/directory identity suppress the preview. These failures do not discard other trace candidates.
- No DB writes, row deletion, secure deletion or WAL checkpoint were added. The complete destructive action remains deferred until POSIX has a descriptor-anchored SQLite/VFS and sidecar recovery contract. Upstream is Kudu v3.8.0, commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT.
- Focused Rustfmt, three-language localization audit, diff/planning checks and locked offline macOS `app-unified` host Cargo check passed. No tests, GUI or real system DB query; Windows/Linux target build and runtime remain unverified.
- Git tracked file counts: Rust 740, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift/C# 0. Counts include upstream and support code and do not equal migration completion.

## 2026-11-19 Batch 47 Pi Material `/provider remove`

- `/provider remove <id>` now passes its requested ID from the chat command through the Agent page into Provider Settings. Matching waits for the asynchronous configured-provider load; exact IDs win and a unique case-insensitive ID is accepted.
- A resolved target is selected and the existing confirmation row opens immediately; deletion still requires the explicit confirm click. Missing/ambiguous targets leave no provider selected and show a three-language warning, so the first list item cannot be removed by fallback.
- Focused Rustfmt, three-language placeholder audit, `git diff --check`, explicit-path planning validation, and locked offline macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. Independent review confirmed exact/unique-case-insensitive selection, safe empty selection on unresolved targets, and the required confirm click. No tests, GUI, or Windows/Linux target validation were run. This batch closes only one Pi command handoff gap; full project Rust migration remains incomplete. Tracked source counts remain Rust 740, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift/C# 0; the counts include upstream and support code and are not a completion percentage.

## 2026-11-19 Batch 48 POSIX Kudu system cleanup

- POSIX Kudu selected cleanup now binds opaque IDs to the active scan and cached regular-file identity, validates exact confirmation, and refreshes exclusions and recent-file protection before action.
- Before calling Trash on the original path, the provider keeps a private same-parent hard-link recovery copy so the OS retains the correct restore location. Failure paths restore without overwriting a new path; uncertain outcomes preserve and report the recovery copy. POSIX browser-termination requests fail clearly until that behavior is implemented. Receipt retries are bounded to 100 entries and 30 minutes.
- Focused Rust 2021 rustfmt and `git diff --check` passed. Locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with existing Android integration/Homebrew dead-code warnings and `block 0.1.6` future-incompatibility notice. No tests, GUI, live Trash operation, Linux target build, or cross-platform runtime validation were performed. The workspace migration and legacy cleanup remain incomplete.

## 2026-11-19 Batch 49 POSIX Kudu browser close

- Replaced the Batch 48 temporary refusal with POSIX browser termination when the App Space checkbox is selected. It uses Kudu's exact Darwin/Linux allowlists, limits targets to the launching user, rechecks PID/start time/name before SIGTERM, waits at most five seconds, and never escalates to SIGKILL. Results flow through the existing execution/receipt fields; receipt retries read the saved Kudu setting.
- Upstream reference: Kudu v3.8.0 commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`, MIT.
- Focused Rust 2021 rustfmt, `git diff --check`, plan validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, live process closure, Linux target build, or runtime validation were performed.

## 2026-11-19 Batch 50 Pi Material skills command

- Bare `/skills` opens the existing current-session resource section. `/skills <name> [instructions]` resolves an exact loaded skill and invokes it via the existing pi-rust `ChatClient::invoke_skill` path. Unknown names are localized; busy turns are rejected and do not become queued prompts.
- Added the built-in to Material help/autocomplete and three-language descriptions/outcomes. Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT).
- Focused Rust 2021 `rustfmt --check`, three-language localization inspection, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests or GUI/session runtime validation were run.

## 2026-11-19 Batch 51 Pi Material theme command

- `/theme` now opens a Material selector for System/Light/Dark, and direct values update the existing application preference consumed by the main theme lifecycle. The command appears in Material help and autocomplete; invalid values receive localized guidance.
- Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Terminal-only monochrome/custom Pi palettes are not added to the app's required three-mode theme contract.
- Focused Rust 2021 `rustfmt --check`, three-language localization inspection, `git diff --check`, and planning validation passed. Locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed with existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice. No tests or interactive GUI theme changes were run.

## 2026-11-19 Batch 52 Pi Material trust command

- `/trust` now persists true, false, or cleared workspace trust in pi-rust's existing trust store. It preserves upstream default and aliases, and reconnects only when effective trust changes. Extension approval and per-call tool confirmation remain separate.
- Added localized help/autocomplete, usage, busy, and result messages. Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT).
- Focused Rust 2021 `rustfmt --check`, inspection of all seven three-language localization entries, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, trust-setting runtime changes, or Windows/Linux target checks were run.
- Tracked source-family snapshot remains Rust 740, JS/TS 553, PowerShell-family 229, Python 3, shell 4, cmd/batch 1, Swift/C# 0. These counts include upstream, tests, build/release, and compatibility sources; they are not a migration percentage. Full feature parity and legacy reachability/cleanup remain open.

## 2026-11-20 Batch 57 WinUtil Location privacy

- Migrated the four pinned `WPFTweaksLocation` actions into a separate Rust privacy catalog and the unified Material Location category: disable `lfsvc`, deny app location consent, disable location sensor permission, and disable offline map auto-updates. Apply/revert mutations are journaled with actual pre-change state; reverts follow WinUtil's fixed Manual/Allow/1/1 values. WinUtil source attribution is visible in the UI.
- Added bounded REG_SZ recovery with HKLM/HKCU key/name/value validation and Windows read/write/restore handlers. The existing Kudu catalog remains at 57 entries; the WinUtil catalog adds four. The comparison matrix now records 15/68 IDs with matching targets/actions, 35 partial, 14 missing, and 4 excluded. Preset orchestration remains unmigrated.
- Upstream: [WinUtil `config/tweaks.json`](https://github.com/ChrisTitusTech/winutil/blob/a94bf5d7008ddf87731a476f148c1334cca10ed2/config/tweaks.json#L106-L141), pinned commit `a94bf5d7008ddf87731a476f148c1334cca10ed2`, MIT.
- Focused Rust 2021 formatting, an 11-key three-language localization audit, `git diff --check`, explicit planning validation, and locked offline macOS `app-unified` host check passed. The macOS host check does not compile Windows-only registry branches. A host check of `app-platform-windows` cannot succeed on macOS; neither Windows target is installed. No tests, Windows registry mutations, Windows runtime, or GUI validation were performed.
- Tracked source-family inventory remains Rust 742, JS/TS 553, PowerShell 229, Python 3, shell 4, cmd/bat 1, Swift/C# 0. These counts include upstream, support, and build code and are not a migration percentage. Android device recipes, full Kudu/pi-rust parity, and legacy-source reachability/cleanup remain open.

## 2026-11-20 Batch 58 Retired redundant PowerShell menu launcher

- Removed `scripts/StartDefenderMaintenanceMenu.ps1` after reachability review confirmed its only behavior was starting the Rust root `AntiDefender.exe`; the Rust GUI remains the direct user entry point. No product or release code referenced this script.
- Removed its obsolete SHA-256 manifest row and static hygiene test reference. Updated the current Windows status matrix; historical migration records were left intact.
- Validation: repository reference audit now finds no active test, release, or source reference to the deleted path; `git diff --check` and explicit plan validation passed. Tests were not run. No Windows release or GUI launch was performed.
- Tracked source-family count changed from PowerShell 229 to 228; Rust 742, JS/TS 553, Python 3, shell 4, cmd/bat 1, Swift/C# 0 remain. Counts include upstream, support, and build code and are not a migration percentage. Other first-party compatibility and build scripts remain under review.

## 2026-11-20 Batch 60 Machunt DNS and proxy inventory

- Migrated Machunt section 9's read-only DNS nameserver and proxy inventory into the native macOS Rust audit. Existing Rust Hosts parsing remains unchanged.
- Rust calls `/usr/sbin/scutil` directly with fixed `--dns` and `--proxy` arguments. Each command is bounded to 5 seconds and 1 MiB per output stream. DNS rows are selected by `nameserver[`, deduplicated and sorted; proxy rows follow the upstream case-insensitive `Enable|Proxy|HTTPS|HTTP ` selector. Each report note retains at most 24 rows, 256 characters per row, and removes control characters.
- Added Simplified Chinese, Traditional Chinese, and English summaries and explicit incomplete/display-limit notes. Query output remains informational, creates no finding or score penalty, and does not enter persistent automation details.
- The retained Machunt Bash source and MIT notices are unchanged; standalone source still contains other behavior without native parity, so this partial audit did not justify cleanup.
- Validation and limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-60-macos-dns-proxy/`. No tests, desktop UI, live `scutil` scan, Windows/Linux target, or runtime verification was performed.

## 2026-11-20 Batch 61 Machunt TCP socket inventory

- Migrated Machunt section 8 into the native macOS Rust report using direct `/usr/sbin/lsof -nP -iTCP -sTCP:LISTEN` and `-sTCP:ESTABLISHED` queries. This source section is informational and does not create findings or change score.
- Each query is bounded to 5 seconds and 1 MiB per output stream; each display retains up to 40 rows at 384 characters per row with control characters removed. Nonzero status or a cap is reported as incomplete; no-result notes are shown only for successful empty output.
- The audit does not request elevated privileges. It warns that sockets owned by other users may not be visible; when already running as root, the listener output applies the source exclusions for `rapportd`, `sharingd`, `ControlCe`, and `launchd`. Established connection rows remain unfiltered.
- Expanded the existing three-language privacy disclosure to cover process and network endpoint details. Socket rows stay in the transient report and are not written to automation history. The Machunt Bash source/license remain because standalone parity and reachability review are incomplete.
- Validation and limitations are recorded in `documents/planning/2026-11-20-rust-migration-batch-61-macos-sockets/`; no tests, live socket scan, desktop UI, Windows/Linux target, or runtime check was run.

## 2026-11-20 Batch 62 Machunt recently modified files

- Machunt section 12 is now represented by a macOS-only Rust scanner over `/Library/LaunchAgents`, `/Library/LaunchDaemons`, `$HOME/Library/LaunchAgents`, `/etc`, `/Library/PrivilegedHelperTools`, and `$HOME/Library/Preferences`, preserving the source root order, seven-day modification window, depth 2 and path exclusions.
- The scanner uses filesystem metadata only, follows root aliases such as `/etc`, does not follow child symlinks, and bounds work to 5 seconds/5,000 directory entries. It displays at most 100 sorted paths at 512 characters each and localizes empty, incomplete and capped states in Simplified Chinese, Traditional Chinese and English. Results stay in the transient Machunt report and do not change findings or score.
- Machunt Bash and its license remain because other standalone behaviors have not completed parity and reachability review.
- Non-ignored source-family inventory after this batch: Rust 745, JS/TS 553, PowerShell-family 228, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream and support code and are not a migration percentage; full feature parity and legacy-source cleanup remain incomplete.
- Validation: focused Rust formatting on the new scanner, audit wiring and language file; three-language key/placeholder inspection; `git diff --check`; locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. The broader `security_ui.rs` rustfmt check still reports pre-existing import-order and Defender-status formatting outside this batch; the new localization hunk matches rustfmt output. Existing dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, live Machunt scan, GUI, Windows/Linux build, or platform runtime validation were run. Detailed plan and limits are in `documents/planning/2026-11-20-rust-migration-batch-62-macos-recent-files/`.

## 2026-11-20 Batch 63 Machunt IOC finding details

- Machunt section 14's eight fixed known paths now produce critical findings with the matched path; Apple-named launch items whose target is not Apple-signed produce warning findings with both the plist path and target program. The scanner's existing candidate checks, entry/time bounds and signature classification are unchanged.
- Preserved score penalties: 30 per fixed IOC path and 12 per Apple-named non-Apple-signed target. Findings respect the shared 300-item cap; overflow contributes to `other_findings` and `truncated`.
- Added Simplified Chinese, Traditional Chinese and English category, title and detail strings. Path and target data remain in the transient report only.
- Non-ignored source-family inventory remains Rust 745, JS/TS 553, PowerShell-family 228, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream and support code and are not a migration percentage; full feature parity and legacy cleanup remain incomplete.
- Validation: focused formatting for the IOC scanner and language file, three-language key/placeholder audit, Machunt-only detail call-site audit, `git diff --check`, five-phase plan validation and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. Full `security_ui.rs` rustfmt still reports pre-existing import-order and Defender-status formatting outside this batch; the new hunk is formatted. Existing dead-code and `block v0.1.6` future-incompatibility warnings remain. No tests, live IOC scan, GUI, Windows/Linux build or runtime check was run. Details are in `documents/planning/2026-11-20-rust-migration-batch-63-macos-ioc-details/`.

## 2026-11-20 Batch 64 Machunt persistence baseline

- Machunt section 17 now performs a bounded recursive `.plist` path inventory across the three source launchd roots and queries current login-item names with fixed `/usr/bin/osascript` arguments (4-second timeout, 1 MiB output cap). The compatible `$HOME/.machunt_baseline.txt` line format is retained.
- A complete first manual audit creates the initial baseline. Later additions become warning findings with the source's 12-point penalty; removed entries are informational. An incomplete directory walk or login-item query skips both comparison and writes. The report limits added findings through the shared 300-item cap and removed-item display to 100 entries.
- The UI has an explicit accept-current-state action. The path is shown before the first scan; replacement uses a same-directory temporary file, `O_NOFOLLOW`, owner-only permissions and atomic rename. Only the baseline file persists; scan snapshots, diffs and item names are not copied into automation history.
- Source-family inventory remains Rust 746, JS/TS 553, PowerShell-family 228 (including `.ps1xml`), Python 3, shell 4, CMD/BAT 1, Swift/C# 0. These counts include upstream and support code and are not a migration percentage; overall feature parity and legacy cleanup remain incomplete.
- Validation: focused Rust formatting for the baseline module, audit wiring and language file; 15-key three-language/placeholder audit; locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed with existing dead-code and `block v0.1.6` future-incompatibility warnings. A broad rustfmt check of the `main.rs` entrypoint traverses many pre-existing workspace style differences; no changed baseline/UI snippets appeared in its diff. No tests, live login-item query, baseline write, desktop UI, Windows/Linux build or platform runtime check was run. Details are in `documents/planning/2026-11-20-rust-migration-batch-64-macos-baseline/`.

## 2026-11-20 Batch 65 pi-rust history pagination

- `/history [older|newer|latest]` now selects transcript pages instead of scrolling by one viewport. Material displays Older/Newer/Latest controls and a localized range/total label; each page shows up to 50 visible chat messages.
- Session/branch history replacement and new submissions return to the latest page. Navigation is disabled while a turn, session mutation, or queued submission is active; slash commands show a localized reason.
- The UI slices the already-loaded `ChatMessage` list. It does not change storage reads or reduce current full-history memory usage; upstream pages up to 50 raw session entries with a 4 MiB read budget, including non-chat metadata that is not counted as visible chat messages here.
- Source-family inventory remains Rust 746, JS/TS 553, PowerShell-family 228 (including `.ps1xml`), Python 3, shell 4, CMD/BAT 1, Swift/C# 0. These are source-file counts, not a migration percentage; overall feature parity and legacy cleanup remain incomplete.
- Validation: focused rustfmt check for `agent_chat_ui.rs` and `language.rs`; 9 new localization keys and placeholders audited across all three locales; locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed with existing dead-code and `block v0.1.6` future-incompatibility warnings; plan format and `git diff --check` passed. No tests or UI/runtime verification were run. Details are in `documents/planning/2026-11-20-rust-migration-batch-65-pi-history-pagination/`.

## 2026-11-20 Batch 66 Machunt network neighborhood details

- Machunt section 20's default gateway, en0 Wi-Fi network name, ARP rows, and duplicate-MAC detail now appear in the native Rust Material report. Duplicate MACs keep the existing four-point/one-other-finding penalty; other network status remains informational.
- Fixed-argument calls to `route -n get default`, `ipconfig getsummary en0`, and one `arp -an` query use the bounded process helper. Gateway/Wi-Fi calls are limited to five seconds/256 KiB; ARP is limited to eight seconds/1 MiB. The report displays at most 40 ARP rows of 384 characters each and gateway/SSID values of 128 characters; control characters are removed. Data remains in the current report and is omitted from automation history.
- The three-language privacy disclosure now includes gateway, Wi-Fi name, and ARP data. Verification and platform limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-66-machunt-network-details/`.

## 2026-11-20 Batch 67 Android recipe source evidence

- Updated only the `oneplus-PHK110-android15` / `搜索提示词` catalog step with source-backed short-circuit branches, helper failure conditions, page polling and dialog rejection, unique exact-switch checks, confirmation, and post-click readback. The source permits a partial setting change when a later check fails and does not roll it back.
- The step remains `surface_label_only`, `sourceEvidence.status=partial`, `executionStatus=unsupported`, and `actions=[]`. Page ownership, control-row binding, protection snapshot, rollback, and device behavior remain unverified; all 38 recipes remain diagnostic-only with zero executable Rust actions.
- Validation: catalog JSON/invariants (38 diagnostic-only recipes, 301 unsupported steps, 0 actions), planning format, and `git diff --check` passed. The read-only `cargo run ... android recipe-coverage` attempt failed before CLI startup because the macOS host tried to compile Windows-only `app-platform-windows`; no Windows target stdlib is installed, so the report is unavailable here. No tests, ADB, device mutation, GUI, or device validation was run. Detailed evidence and remaining limits are in `documents/planning/2026-11-20-rust-migration-batch-67-gap-revalidation/`.

## 2026-11-20 Batch 69 Machunt report export

- The native Rust Machunt Material report card now exports text, JSON, and self-contained HTML to a user-selected path. It does not create automatic Desktop copies or persist report contents in automation history.
- All three outputs come from the current read-only report and are limited to 2 MiB. The UI warns that exports include finding details, network information, and paths; optional deep unified-log status is retained even when it has no matches. HTML report fields are escaped, and write failures use a generic localized message.
- Focused formatting, three-language localization checks, `git diff --check`, and locked offline macOS host Cargo check results are recorded in Batch 69 planning. No tests, Machunt scan, GUI, or actual export-file verification was performed.
- The Machunt v2.0.0 MIT upstream script and license remain; this batch migrates native-panel export and does not establish standalone Bash parity.

## 2026-11-20 Batch 70 macOS menu-bar memory and process details

- The Rust macOS tray menu now shows memory use/pressure, active/wired/compressed/available memory, swap rates, and the top five memory processes. The background helper refreshes this process list every five seconds only while menu-bar monitoring is enabled.
- The menu can request the existing administrator-authorized macOS purge asynchronously, disables the action while it runs, and records its outcome in the operation log. The main-app fallback tray uses the same menu and records purge actions through the existing automation state path.
- New menu text is localized in Simplified Chinese, Traditional Chinese, and English. The background helper reloads the saved UI language every five seconds. The 24-hour memory history, smart process suggestions, and process confirmation flow were already reachable in the Rust Automation and Monitoring pages and remain shared.
- The former direct Preferences menu shortcut is still not restored; users open the app and navigate to Monitoring settings. Menu visuals, accessibility, the administrator prompt, process sampling, and purge behavior were not exercised in the UI.
- Current tracked source inventory by extension family: Rust 756, JS/TS 553, PowerShell-family 228, Python 3, shell 4, CMD/BAT 1, Swift 0, C# 0. Counts include upstream/support files and are not a migration percentage. Android's 38 recipes / 301 steps remain diagnostic-only, POSIX Kudu full coverage remains false, and other Python/JS/TS/PowerShell parity audits remain open.
- Focused Rust formatting for the two tray modules, localization-key inspection, `git diff --check`, and locked offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests or runtime/UI validation were run; the detailed scope and first compile-fix history are in `documents/planning/2026-11-20-rust-migration-batch-70-macos-monitoring/`.

## 2026-11-20 Batch 71 POSIX Kudu dashboard scan history

- Dashboard history aggregation now uses `KuduScanHistoryStore`; Windows retains its provider and macOS/Linux use the existing `PosixKuduScanHistory`. Loads stay on the background refresh path; absent/error history stays unavailable and a successful empty load reports zero.
- This exposes only records already written by the POSIX scheduled scan runner. Manual POSIX scan recording and App Space cleanup receipts/deletion history were not migrated in this batch.
- Focused collector rustfmt, `git diff --check`, and locked offline macOS host Cargo check passed. Whole-file rustfmt on `main.rs` reports pre-existing drift in unrelated code; no broad reformat was applied. Existing dead-code and dependency future-incompatibility warnings remain.
- No tests, UI/runtime validation, or Windows/Linux target builds were run. See `documents/planning/2026-11-20-rust-migration-batch-71-kudu-posix-dashboard-history/`.

## 2026-11-20 Batch 73 Android adaptation exploration CLI

- Migrated Android CleanAD's `adapt explore` workflow into the Rust CLI: serial-bound vendor package discovery, app settings navigation, switch label/state collection, bounded scrolling and back/reopen recovery, plus the upstream six-column local TSV.
- Navigation taps verify the current package/component/title and reject switch-like targets, clickable switch ancestors and containers with switch descendants. Consent/permission pages are skipped; settings are not changed. UI labels remain out of logs and the existing privacy-minimized JSON report.
- The TSV has bounded rows/fields/bytes and uses `create_new`, retaining the user's manually reviewed selection column. The nested Python tree and build scripts remain pending Windows packaging and Android device parity.
- Focused formatting and `git diff --check` passed; `cargo check --locked --offline --jobs 6 -p app-integration` passed with existing dead-code warnings. `app-cli`'s Windows-only dependency graph cannot be host-compiled with the macOS target, and the Windows standard library is not installed. No tests, Android device, GUI, release build, or Windows/Linux runtime validation were run. Android remains incomplete: 38 diagnostic-only recipes, 301 unsupported steps, 0 executable Rust actions. Detailed scope and limitations: `documents/planning/2026-11-20-rust-migration-batch-73-android-explore/`.

## 2026-11-20 Batch 74 Defender CLI entry cleanup

- Removed `scripts/InvokeDefenderMaintenance.ps1`, a parameter-forwarding shim to the Rust `antidefender-cli.exe`. Current Windows maintenance examples invoke the Rust CLI directly; the checksum manifest and static hygiene script no longer reference the removed shim. Historical migration records and archived scripts retain their dated context.
- Static source comparison found all 19 former modes in the Rust parser and `run()` dispatcher. The active release path deploys the Rust GUI/CLI and did not call the shim. This cleanup does not complete migration of PowerShell build scripts, other compatibility entry points, archived implementations, or upstream sources.
- Current tracked source-family inventory: Rust 758, JS/TS 553, PowerShell-family 227, Python 3, shell 4, CMD/BAT 1, Swift 0, C# 0. Counts include upstream/support code and are not a migration percentage.
- `git diff --check`, mode mapping/dispatch comparison, checksum ordering, and stale-path checks passed. No tests, build, PowerShell execution, or Windows target validation was run; external script consumers and Windows runtime behavior remain unverified. See `documents/planning/2026-11-20-rust-migration-batch-74-defender-cli-entry/`.

## 2026-11-20 Batch 83 Rust migration status

- Added the pi-rust follow-up message action to the Rust Material chat, including configured shortcut overrides and three-language `/hotkeys` text. This changes behavior in the shared Rust UI; Windows/Linux target and runtime behavior still need platform validation.
- Source-family counts are unchanged by this feature-only batch: Rust 769, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. These counts include upstream/support/packaging files and are not a migration percentage.
- Kudu scanner coverage, remaining pi-rust TUI/extensions, Cleaner Plus workflows, Android CleanAD recipe execution/device evidence, cross-platform target validation, and whole-project legacy reachability review remain open. No legacy source was removed.
- Focused formatting, diff check, independent review, and locked/offline macOS host Cargo check passed. No tests, UI/runtime, or Windows/Linux target/runtime checks were run. Details: `documents/planning/2026-11-20-rust-migration-batch-83-pi-followup-keybinding/`.

## 2026-11-20 Batch 84 Rust migration status

- Added pinned pi-rust app.message.dequeue to the Rust Material chat. It restores ordered queue text and every queued image into the current draft and exposes the platform default keybinding and queue-card action. The Rust/Python/PowerShell/JS source-file inventory is unchanged because this batch edited existing Rust files only.
- Restored images beyond the ordinary draft cap remain in the draft; Material disables send/queue until the user removes enough attachments. This avoids data loss from a destructive queue drain.
- Kudu POSIX manual cleanup/receipt parity, remaining pi-rust TUI/extensions, Android CleanAD recipes/device evidence, Cleaner Plus remaining workflows, Windows/Linux validation, and project-wide legacy reachability review remain open. No legacy source was removed.
- Focused formatting, git diff --check, independent review, and locked offline macOS host Cargo check passed. No tests, GUI/keyboard interaction, or Windows/Linux target/runtime checks were run. Details: documents/planning/2026-11-20-rust-migration-batch-84-pi-dequeue/.

## 2026-11-20 Batch 85 Rust migration status

- Added the POSIX Kudu system cleanup Material flow for macOS/Linux: cancellable candidate scan, partial-coverage reporting, filtering/pagination, explicit selection and confirmation, optional browser close, and identity-checked move to system trash.
- Added durable POSIX cleanup receipts and shared receipt history/retry/export/clear UI. Scheduled scan history remains separate. Receipt storage is bounded/private and follows `cleaner.keepDeletionLog` for newly saved/exported paths; the broad cloud-history sharing action remains unavailable on POSIX.
- Source-family inventory: Rust 770, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support/packaging files and are not a migration percentage.
- Focused rustfmt checks, `git diff --check`, independent review, and locked/offline macOS host Cargo check passed. No tests, GUI/runtime, Windows target, or Linux target checks were run; only the macOS Rust target is installed. No legacy source was removed.
- Kudu POSIX manual cleanup is closed as a feature-parity gap. Remaining migration gates include pi-rust feature parity, Android CleanAD executable recipe coverage and device evidence, Cleaner Plus workflows, Windows/Linux validation, and project-wide legacy reachability review. Details: `documents/planning/2026-11-20-rust-migration-batch-85-posix-kudu-manual/`.

## 2026-11-20 Batch 87 Rust migration status

- Added persisted and live pi-rust tool-result cards to the Rust Material transcript, including status, arguments, sanitized output/images, per-session expansion state, and the configurable global expand shortcut.
- Source inventory is unchanged because this batch edits existing Rust files: Rust 770, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support/packaging files and are not a migration percentage.
- Remaining migration gates include specialized pi-rust TUI tool panels, Android CleanAD executable recipe coverage/device evidence, Cleaner Plus workflows, Windows/Linux target/runtime validation, and project-wide legacy-source reachability review. No legacy source was removed.
- Focused formatting, `git diff --check`, independent review, planning validation, and locked offline macOS host Cargo check passed. No tests or GUI/runtime verification were run. Details: `documents/planning/2026-11-20-rust-migration-batch-87-pi-tool-output/`.
- Follow-up source review confirmed pi-rust Bash events carry full output snapshots, not deltas. The Material handler now replaces each snapshot and retains streamed raw output at completion; corrective commit `4b510438` is pushed and verified, with the original Batch 87 commit unchanged.


## 2026-11-20 Batch 88 Rust migration status

- Added structured pi-rust Bash failure kind, nonzero exit code, and output-truncation/path metadata to the Rust Material tool cards. The path is display-only and appears only for truncated output.
- Source-family inventory is unchanged: Rust 770, JS/TS 553, PowerShell scripts/modules/manifests 218 plus 9 `.ps1xml`, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support/packaging files and are not a migration percentage.
- Specialized Bash controls, edit diff/plan/todo panels, Android CleanAD recipe execution/device evidence, Cleaner Plus workflows, Windows/Linux validation, and legacy-source reachability review remain open. No legacy sources were removed.
- Focused formatting and locked offline macOS host Cargo check passed. No tests or GUI/runtime verification were run. Details: `documents/planning/2026-11-20-rust-migration-batch-88-bash-panel/`.
- Implementation commit `d12358f3` is pushed and verified on `origin/main`.


## 2026-11-20 Batch 89 Rust migration status

- Added a bounded, sanitized Bash command preview to collapsed Rust Material tool cards; the expanded view still exposes complete arguments. This edits existing Rust files and does not change source-family counts.
- Remaining migration gates include specialized pi-rust terminal controls and other TUI panels, Android CleanAD recipe execution/device evidence, Cleaner Plus workflows, Windows/Linux validation, and legacy-source reachability review. No legacy source was removed.
- Focused formatting and locked offline macOS host Cargo check passed. No tests or GUI/runtime validation were run. Details: `documents/planning/2026-11-20-rust-migration-batch-89-bash-command-sum/`.
- Implementation commit `16fbcd04` is pushed and verified on `origin/main`.

- 2026-11-21 Batch 127 added transient Bash tool elapsed time to the egui Material card, with Simplified Chinese, Traditional Chinese, and English labels. Historical records remain without a duration; per-call tracking is capped at 256 active IDs. A macOS x86_64 release build succeeded after correcting a compile-time status-field reference. The local app bundle passed plist, x86_64 architecture, nested signature, and Mach-O UUID checks; 72 Cargo packages lack local license text, so the bundle is local preview only. No tests or GUI launch were performed.

- 2026-11-21 Batch 130: Windows service scan, recovery-record load, and confirmed service changes/restores/deletions now publish shared Activity start, stage, and terminal events. Results use `Success`/`Partial`/`Failure`; shared summaries are localized and count-only. `cargo check --locked --offline --jobs 6 -p app-unified`, `language.rs`/service-panel Rustfmt, localization-key scan, and diff check passed on macOS x86_64. `main.rs` has pre-existing whole-file rustfmt drift; its constructor wiring was reviewed directly without applying unrelated formatting. No tests or GUI ran; Windows target libraries are unavailable, so Windows-only code received static review only. Details: `documents/planning/2026-11-21-rust-migration-batch-130-service-activity/`.

- 2026-11-21 Batch 131: restored `.gitmodules` metadata for the Android CleanAD gitlink using its verified HTTPS origin and normalized the existing checkout into the parent submodule store; `git submodule status` matches the pinned SHA; the pinned commit remains `ed1cef11e955262caef20a4a90a7c7fe933f816c` and the pinned MIT license remains in the nested repository. This repairs fresh-checkout reproducibility only; Android recipe execution remains at 38 diagnostic-only recipes, 301 unsupported steps, and zero Rust actions. No source behavior, tests, or device operations changed. Details: `documents/planning/2026-11-21-rust-migration-batch-131-android-cleanad-source-checkout/`.
