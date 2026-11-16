# 不可定制第三方独立界面组件退役与 Rust 迁移复核（更新于 2026-11-17）

## 范围

移除 Kudu、WindowsClear、C Cleaner Plus 三个独立桌面界面的产品构建、启动和发行入口。当前 Rust 主界面已有对应功能页面。MaterialSkin 是可定制的控件库，PowerShell 维护引擎的旧窗口仍在使用，因此保留。

三处运行目录在本次变更前共含 159 个文件、263,662,844 字节（约 251.5 MiB）：

| 目录 | 文件数 | 字节 |
| --- | ---: | ---: |
| `runtimes/kudu` | 5 | 128,448,743 |
| `runtimes/windowsClear` | 6 | 4,956,959 |
| `runtimes/cCleanerPlus` | 148 | 130,257,142 |

## 已实施

- `AntiDefender.exe` 改由 Rust GUI 构建，`antidefender-cli.exe` 同步构建到工程根目录，满足 Rust 计划任务调用。
- 旧维护菜单入口改为启动 Rust 主程序；删除三项组件专用的下载、构建、主题补丁和运行时 helper 脚本。
- 删除历史归档中的 WindowsClear 下载并启动脚本；发行包不再带入 `scripts/archive/`。
- 发行构建排除三项组件的运行目录及上游源码；保留 Rust 离线规则库需要的十个 C Cleaner Plus JSON 规则包和第三方许可证文本。
- 更新 `Sha256Sums.txt`，登记 Rust GUI/CLI、许可证和离线规则包，并剔除已退役目录、已删除文件及归档入口的记录。
- WindowsClear 原配置已复制到 `%LOCALAPPDATA%\AntiDefender\windows-clear-settings.json`，并校验副本与源文件 SHA-256 相同。
- Kudu Rust 扫描器的 Windows 文件身份读取改为使用 Win32 句柄信息 API，以兼容当前稳定工具链；目录祖先检查改为先收集再反向遍历。

## 验证

- `scripts/BuildDefenderExe.ps1 -MainOnly` 成功完成 release 构建；生成根目录 Rust GUI（20,987,392 字节）及 CLI（6,194,176 字节）。
- `BuildDefenderExe.ps1`、`BuildRust.ps1`、`StartDefenderMaintenanceMenu.ps1`、`FinalizeAntiDefenderRelease.ps1` 的 PowerShell 语法解析通过。
- 未运行测试或启动应用进行 UI/真实系统功能验证。
- Rust Kudu 扫描实现当前仍将全覆盖迁移标记为未完成（`KUDU_SCAN_FULL_COVERAGE_MIGRATED = false`）；本次构建通过不能证明与上游 Kudu 扫描能力完全等价。

## 尚未完成

本机自动审批策略拒绝了对以下运行目录执行递归物理删除的操作，因此这些目录仍存在于工作区：

- `runtimes/kudu`
- `runtimes/windowsClear`
- `runtimes/cCleanerPlus`

它们已从新构建及发行包中排除，但工作区节省约 251.5 MiB 尚未实现。继续物理清理需要由策略允许的删除操作完成。

## 2026-10-28 全工程空间与路径复核

### 空间检查与处理

| 目录 | 清理前占用 | 处理 |
| --- | ---: | --- |
| `target/` | 772.2 MiB，1,483 个文件 | 确认没有 Cargo/Rust 构建进程后，使用项目本地 Rust 工具链执行 `cargo clean`；已释放 772.2 MiB，`target/` 当前不存在。 |
| `outputs/toolchains/` | 约 2.49 GiB | 保留：包含离线 Rust、MinGW 与 Cargo 工具链，`BuildRust.ps1` 和主程序构建依赖它们。 |
| `runtimes/` | 983.2 MiB，899 个文件 | 保留仍在用的 WinGet、PowerShell、ClamAV、YARA-X、MaterialSkin 和病毒库；三款已退役 GUI 仍在工作区，物理删除受自动审批策略阻止。 |
| `databases/` | 307.8 MiB，338 个文件 | 保留活动病毒库与规则；其中仍有旧 ClamAV 数据副本和 YARA-X 意外重复副本，无法安全清除的项目见下文。 |
| `.git/` | pack 约 4.21 GiB，另有 6 个 `tmp_obj_*`（95.68 MiB） | 保留 Git 历史与回收对象；未运行会重写或裁剪对象库的维护命令。 |
| `downloads/`、`reports/` | 105.2 MiB、6.6 MiB | 保留离线安装归档及用户操作报告。 |

### 路径和数据检查

- Rust ClamAV、YARA-X 扫描及维护模块，PowerShell 扫描模块和发行脚本都已使用根目录 `databases/`；图标引用也已统一到根目录 `assets/`。活动 ClamAV 数据位于 `databases/clamAv/current/`，其中 7 个文件与旧运行时数据逐个 SHA-256 一致。
- `databases/clamAv/` 父目录仍留有与 `current/` 重复的签名文件，以及 2026-10-21 的旧 `daily.cld`（86,272,000 字节）；对旧 `daily.cld` 的精确删除请求被自动审批策略拒绝。当前扫描器和发行流程只使用 `databases/clamAv/current/`。
- 根目录 YARA-X 活动版本为 `e0a0be54aa1e11ccfd6854e4f19e9476f328fd84-1.22.0`，规则数为 310，编译库 SHA-256 与清单一致（`3537e2d8…d87d6239`）。根目录版本目录下仍有 3 个内容完全相同的意外嵌套副本（约 2.30 MiB）；本次对该精确目录的删除请求被自动审批策略拒绝，未尝试其他删除方式。
- 根目录和旧运行时的 `FreshClam.conf` 仍写有旧绝对路径。当前 Rust 与 PowerShell 更新流程都会按活动数据库目录重新生成配置，发行包也只从根目录的 `databases/clamAv/current/` 收集签名；代码检索没有发现对这两份旧配置的读取调用。
- `runtimes/kudu`、`runtimes/windowsClear`、`runtimes/cCleanerPlus` 合计 159 个文件、263,662,844 字节，已从构建哈希清单、构建流程及发行包排除，但仍占工作区约 251.5 MiB。此前对这些运行目录的递归物理删除也被自动审批策略拒绝。
- 上游源码快照仍保存在 `scripts/kudu/upstream/`、`scripts/windowsClear/` 和 `scripts/cCleanerPlus/upstream/`，均不进入发行包。C Cleaner Plus 的 10 个 JSON 规则包仍被 Rust 构建和发行流程使用；其余上游源码仅用于迁移溯源。定时清理的新任务使用 Rust CLI，旧 C Cleaner Plus 命令仅用于安全识别和转换。

### 验证与边界

- PowerShell 语法解析覆盖本次修改的 10 个 `.ps1` / `.psm1` 文件，错误数为 0；`git diff --check` 无空白错误。
- `Sha256Sums.txt` 共 1,185 个条目，缺失文件 0、哈希不匹配 0。
- Rust GUI/CLI 主程序已在前序步骤构建成功；本次未重建。未运行测试、启动 UI、验证真实扫描或生成发行 ZIP。Kudu 恶意软件扫描的全覆盖迁移标志仍为未完成。
- 其余旧病毒库副本和受策略阻止的 GUI 目录仍占空间；没有清理 `.git/`、工具链、下载归档、病毒数据库或报告。

## 2026-10-28 目录结构调整实施

### 迁移结果

| 原路径 | 新路径 | 迁移结果 |
| --- | --- | --- |
| `crates/app-*` | `runtimes/app-*` | 5 个 Rust crate 已迁移，合计 331 个文件；根 `Cargo.toml` 的成员与本地依赖路径已更新，`crates/` 已删除。 |
| `.cargo/` | `configs/.cargo/` | Cargo 配置已迁移，并新增 `outputs/cargo-target/` 目标目录；仓库构建脚本通过 `--config configs/.cargo/config.toml` 加载。 |
| `outputs/toolchains/` | `runtimes/toolchains/` | 23,145 个文件、2,677,424,845 字节已原位迁移；文件数和总字节数一致。`outputs/` 现在只留构建中间文件与临时发布暂存。 |
| `configs/hostsBackups/` | `runtimes/backups/hosts/` | 5 个 `.bak` 文件已迁移，逐个与原 Git blob 比较一致；Rust 和 PowerShell 写入路径已更新。 |

- `.gitignore` 现在忽略 `databases/` 和第三方 `runtimes/` 内容，同时保留 `runtimes/app-*` Rust 源码为可跟踪文件。数据库 326 个旧索引条目和运行库 894 个旧索引条目已从 Git 索引移除；删除记录留在暂存区，本机文件全部保留，未提交。
- Cargo 配置将编译目标目录设为 `outputs/cargo-target/`，Rust 构建脚本从该路径收集发布程序，避免把 Cargo 构建缓存写回工程根目录。
- `runtimes/databases/` 仍有 12 个本地文件（115,235,691 字节）；逐文件 SHA-256 均与根目录 `databases/` 中对应文件一致，代码不再引用该旧路径。自动审查拒绝了对该目录递归物理删除的操作，因此这些副本暂时保留；未尝试绕过。
- `licenses/third-party/runtime/` 保存了 28 份活跃运行库及 ReversingLabs 规则的许可证/通知副本，复制哈希已核验。`Sha256Sums.txt` 已按现有清单更新；数据库、Rust 源码、工具链和备份不列入清单。
- MaterialSkin NuGet 下载缓存路径从 `outputs/materialSkin/` 改到 `downloads/materialSkin/`。发行脚本跳过 Rust 源码、构建工具链和备份目录，并且不会把 `configs/.cargo/` 打包进发行配置；发布和校验流程完成后都会删除 `outputs/release-staging-*`。
- README 已说明新的代码、工具链、备份、数据库和运行库位置；发行 ZIP 和 SHA-256 sidecar 仍按产品版本名输出到 `releases/`，日志仍按 `reports/YYYYMMDD/` 分目录。

### 验证与边界

- 项目本地 Cargo 执行 `metadata --locked --offline --no-deps` 成功，识别到 5 个 crate，manifest 路径均位于 `runtimes/app-*/`，解析出的目标目录为 `outputs/cargo-target/`。
- 5 个修改后的 PowerShell 脚本语法解析通过；`Sha256Sums.txt` 1,213 个条目无缺失、无哈希不匹配；`git diff --check` 通过。
- 未运行测试、Rust 编译或发行包验证。数据库和第三方运行库文件留在本机但已从 Git 索引移除；当前暂存的是索引删除记录，没有提交。

## 2026-11-04 Rust 迁移完整性与工作量复核

### 结论

- **Rust GUI/CLI 主入口已迁移并成功完成 MainOnly Release 构建。**当前五个 crate 共 334 个 Rust 源文件，应用主界面和 CLI 均为 Rust。
- **全工程 Rust 迁移尚未彻底完成。**非 `-MainOnly` 的完整发行构建路径仍会组装 `AntiDefenderEngineRelease.ps1`，模块清单包含 17 个 PowerShell 模块；本地还保留 185 个 `.ps1/.psm1` 脚本、24 个 `scripts/modules` PowerShell 模块和 659 个 bundled PowerShell runtime 文件（244.8 MiB）。`runtimes/AntiDefender.Engine.exe` 与 `runtimes/materialSkin/MaterialSkin.dll` 仍存在。
- Rust 源码仍有多处启动系统 PowerShell 执行维护/兼容流程。PowerShell 进程调用不等同于 Rust 原生实现；是否保留这些系统桥接，需在逐项功能等价性审计中确认。
- 第三方引擎/运行时二进制也未全部退役：当前仍有 ClamAV `clamscan.exe` / `freshclam.exe`、YARA-X `yr.exe`、WinGet 的 MSIX bundle、bundled PowerShell 和 MaterialSkin。Rust 包装调用这些组件不代表其二进制依赖已迁为 Rust。
- Kudu 恶意软件扫描全覆盖标记仍为 `KUDU_SCAN_FULL_COVERAGE_MIGRATED = false`，因此扫描能力等价性仍有明确未完成项。

### 尚需完成的主要工作

1. 建立旧 PowerShell 业务模块到 Rust 功能的逐项映射，列明功能、数据源、权限/确认边界、异常语义和验证方式；先区分仅用于系统兼容的 PowerShell 调用与仍承载业务逻辑的模块。
2. 补齐 Kudu 恶意软件扫描的 Rust 全覆盖和与旧实现的行为等价验证。
3. 将尚未迁移且计划由 Rust 接管的 PowerShell 业务能力迁入 Rust，并逐项执行构建、测试与 Windows 实际功能验证。
4. 等上述能力有替代实现且发行验证通过后，再退役旧引擎、bundled PowerShell、MaterialSkin 和不再需要的依赖；避免先删运行时导致功能回退。

### 工作量估算与验证边界

- 仓库没有一份覆盖全部旧模块和功能点的权威迁移清单，文件数也不能代表实现难度；因此不存在可审计的精确完成百分比。
- 仅供排期的粗估：Rust 主入口已完成；全量业务等价、旧 PowerShell 引擎/运行时退役和回归验证仍未闭环，**剩余工作量约 40%–60%（低置信度）**。该范围是按未完成工作流估计，不是按源码文件比例计算。
- 本次核对为静态源码、构建脚本和文件清单检查。未运行测试或启动 GUI；MainOnly 构建成功只能证明当前构建路径通过，不能证明所有业务功能与旧实现等价。

## 2026-11-17 Windows 全盘大文件扫描 Rust 接入

- 新增 Rust 全盘扫描页，复用 Windows 本地盘符检测、现有大文件扫描 provider 和清理执行器；支持多磁盘选择、最小大小、结果上限、可选镜像过滤、排序、复制路径和候选复核。
- 默认把所选文件移入 Windows 回收站。永久删除要求输入 `DELETE-LARGE-FILES`；处置前执行器仍会复验文件状态。完成结果写入自动化操作历史。
- 为全盘递归扫描增加最多 4,096 个待处理目录的上限；超限时丢弃部分扫描结果并停止，避免不完整候选项进入处置。错误明细最多保留 100 条。
- `cargo check -p app-unified --locked --offline --jobs 6` 在 macOS 主机通过，`rustfmt --check` 覆盖扫描器、清理 UI、语言表和新面板，`git diff --check` 通过；编译输出包含仓库已有的未使用代码警告。
- 本机只安装了 `x86_64-apple-darwin` 标准库。直接在 macOS 上检查 `app-platform-windows` 会尝试编译 Win32 专用代码并因缺少 `std::os::windows` 等平台 API 失败，不能用于验证 Windows 实现；Windows 条件编译、实际全盘扫描或处置 UI 尚未验证，需要 Windows 目标编译和运行确认后再判断行为等价。

## 2026-11-17 NTFS MFT 扫描库接入

- 将 MFT parser 收入 `runtimes/app-fast-ntfs`，同时供统一 Windows Rust provider 与旧 Python helper 的 JSON-lines wrapper 调用；Rust app 不再依赖 Python 进程完成 NTFS 快速扫描。
- 统一扫描优先读取 NTFS `$MFT`，取消信号会传入读取与记录处理过程；非 NTFS、权限不足或受支持边界外的 MFT 返回后回退 Rust 目录遍历。完整候选结果在 UI 前重新检查重解析路径、文件类型和大小，并读取当前修改时间供后续复核。
- `cargo metadata --locked --offline --no-deps`、`cargo check -p app-fast-ntfs -p app-unified --locked --offline --jobs 6`、旧 helper crate 的离线 Cargo 检查、格式检查和 `git diff --check` 均通过；Windows 分支未编译，NTFS 实盘扫描尚未运行。旧 Python UI 和 helper 可执行文件保留，不宣称旧 Cleaner Plus 全部功能已迁移。

## 2026-11-17 全盘大文件操作 Activity 任务接入

- 统一全盘扫描在 Activity 中显示本地化运行任务、阶段和耗时；Activity 取消与页面停止按钮共享同一个取消令牌。扫描 provider 没有中间进度回调，因此扫描期间显示不定进度阶段。
- 确认后的回收站/永久删除操作也显示 Activity 任务和耗时，按候选处理结果区分成功、部分完成或失败。删除 provider 没有取消接口，因此任务明确为不可取消。
- 两种任务的摘要与日志都只包含候选/问题计数、状态和阶段，不含磁盘路径或原始 provider 错误。
- `cargo check -p app-unified --locked --offline --jobs 6`、定向格式检查、三语言 key/placeholder 检查和 `git diff --check` 通过。Windows cfg 页面未被 macOS 构建覆盖，Windows 构建与 UI 运行仍待验证。

## 2026-11-17 Rust Activity 会话日志迁移

- Activity 任务详情现在按顺序保留开始、进度、日志和终态消息，单任务最多 200 行/50 KB；任务事件也进入当前会话内存日志，诊断导出新增独立章节并沿用现有路径裁剪和控制字符过滤。
- 会话缓冲最多保留 1200 行、200 KB，单行最多 4096 字符。旧 Cleaner Plus 页面文本框逐行日志及未进入 Activity/操作历史的会话消息仍未完成迁移，因此 Python 主程序继续保留。
- `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check -p app-unified --jobs 6` 通过；本机检查不覆盖 Windows cfg，未运行测试、GUI 或 Windows 实机验证。
