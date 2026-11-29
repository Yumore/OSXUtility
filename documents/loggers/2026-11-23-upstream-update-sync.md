# 上游仓库更新盘点与 Rust 同步（2026-11-29）

## 2026-11-29 同步

| 上游正式版 | 固定提交 | 本轮接入 |
| --- | --- | --- |
| [pi-rust v0.33.0](https://github.com/bigfish1913/pi-rust/releases/tag/v0.33.0) | `77d6bc3a551bcc14506c7904e4f447ca357d797f` | 从 v0.27.1 更新 11 个 crate 与本地 `rpi-cli` 快照。Material 使用新版 AgentHome 和扩展加载流程，保留加载诊断、清理跟踪和重载保护。上游宿主登记与生命周期统计共用工作区的 SQLite。MIT 许可和 NOTICE 已核对。 |
| [Mole V1.75.0](https://github.com/tw93/Mole/releases/tag/V1.75.0) | `9c8d45cfa256df5fdce8c804e28b6b486bd6efaf` | 更新缺少 Mole 时的安装版本。现有工具仍从本机发现，清理入口仍读取 `mo clean --dry-run` 生成的预览。GPL-3.0。 |
| [Kudu v3.15.0](https://github.com/AdventDevInc/kudu/releases/tag/v3.15.0) | `770a4dc55e4440c4d74032f1f8141aaaf61b253e` | 迁移 macOS 安全页防火墙状态、WinGet 多词表头和 Windows 回滚保护。上游 MIT 许可与本地归档一致。现有 v3.8.0 源快照和 v3.12.0 规则记录保留。 |

- macOS 安全页首次打开或刷新时从后台读取 Application Firewall 状态，区分关闭、开启、阻止所有传入连接和无法读取。Machunt 审计共用探测。
- WinGet 更新与已装列表共用修正后的表格解析，保留韩语多词列名下的完整包 ID。见 [Kudu #613](https://github.com/AdventDevInc/kudu/pull/613)。
- 普通及计划 Kudu 扫描共用的规则排除了 `Windows.old`。已有的专用系统维护入口负责预览并明确确认删除。见 [Kudu #607](https://github.com/AdventDevInc/kudu/pull/607)。

| 复核来源 | 核对结果 |
| --- | --- |
| [C Cleaner Plus v0.8.5](https://github.com/Kiowx/c_cleaner_plus/releases/tag/v0.8.5) | `432bc46967ad32583cffe6df19a63717d4be8bba`。10 个规则文件与本地逐字节一致。回收站批处理涉及 Windows Shell 逐项回调和删除复核，留待 Windows 环境迁移；本地延续现行处置默认值。 |
| [WindowsClear](https://github.com/tanaer/WindowsClear/releases/tag/v0.1.3) | 正式标签 v0.1.3，发布页显示 0.1.13，指向现有 `e8ccc7d6d8f08adbee6731729877d71e81a7af29`。 |
| [Win11Debloat 2026.10.30](https://github.com/Raphire/Win11Debloat/releases/tag/2026.10.30) | `5d88bfe9ef2be5a8a643166a6400eb78a30c46ec`，上一轮已核对其活跃 Rust 数据。 |
| [Android CleanAD v0.4.5](https://github.com/rddmwmddr/android-ad-cleaner/releases/tag/v0.4.5) | `62cf9f1fe59adf87bb9c43cd5863a3829e8fac70`，仍为最新正式版。配方与设备写入仍待独立迁移。 |
| Machunt、Uninstally | 上游 HEAD 均与本地参考提交相同。 |
| Kudu POSIX 清理配置 | v3.15.0 的 macOS/Linux `system.json` 与本地快照逐字节一致。 |

### 本轮验证

- macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过，覆盖 Material、app-agent、vendored rpi-cli 和 macOS C 进程枚举编译。保留已有 Android/Homebrew dead-code 与 `block 0.1.6` 未来兼容性警告。
- `cargo test --locked --offline --jobs 6 -p app-core --lib kudu_software_updater` 通过 11 项，包含多词韩语表头、空来源列与既有英文和 CJK 表格。
- 本机防火墙只读查询返回预期格式。独立复核了安全页入口、Machunt 状态处理、WinGet 包 ID、普通及计划清理共用的规则、Material 的扩展批准和重载保护路径。
- `rpi-cli` 文件集合与上游一致，核对了 6 个本地适配文件。非 pi-rust 的 Cargo.lock 条目与基线一致。Win32 清理 JSON 只移除了回滚目录，Git 差异检查通过。
- 本轮未运行 GUI、远程会话、Windows/Linux 实机、设备写入、清理或 Mole 安装。

## 2026-11-23 同步记录

### 已同步

- **pi-rust**：从 `v0.24.0` / `668d7d7b570954715f7781bf22e005ad83d51b2e` 升级至 `v0.27.1` / `10a608e39081437afcf8d6249a316859d1e020a3`。更新根 Cargo pins、Cargo.lock 和本地 `vendor/pi-rust/rpi-cli` 快照；重接现有诊断回调注入，保持 Material 宿主扩展加载诊断。许可证仍为 MIT，通知文件与 pi-rust 需求文档已更新。上游：[v0.27.1 release](https://github.com/bigfish1913/pi-rust/releases/tag/v0.27.1)。
- **Mole**：将缺失时的安装固定版本由 `V1.69.0` / `5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235` 更新到 `V1.74.0` / `5ac537f14cc0249ff598e903ae353b952fd375f9`。仍只调用 `mo clean --dry-run` 并展示预览；不会自动替换用户已安装的 Mole。上游：[V1.74.0 release](https://github.com/tw93/Mole/releases/tag/V1.74.0)。

### 盘点结果与处置

| 上游 | 本地基线 / 当前正式版 | 复核与处置 |
| --- | --- | --- |
| Kudu | v3.8.0 (`f7fbe86f…`) + v3.12 规则数据 (`6f3a659f…`) / v3.13.0 (`c85fffab…`) | Rust 已有 Windows 磁盘读写吞吐诊断和 winget 发现/启动错误处理；v3.13 的 macOS 防火墙启停状态尚无同等 Kudu 页面，记录为待迁移差异。上游 Electron/TypeScript 源快照不直接覆盖 Rust 实现。 [v3.13.0](https://github.com/AdventDevInc/kudu/releases/tag/v3.13.0) |
| C Cleaner Plus | v0.8.0 (`5c3e2213…`) / v0.8.4 (`71e2e853…`) | v0.8.4 的 `config/` 清理规则与当前上游快照逐文件相同；差异集中在 Python UI/预览流程，Rust 清理器使用自身规则与审批路径，不更新 Python 源副本。 [v0.8.4](https://github.com/Kiowx/c_cleaner_plus/releases/tag/v0.8.4) |
| WindowsClear | v0.1.3 (`e8ccc7d6…`) / v0.1.13 | Rust 已实现批量清理与批量恢复入口；本轮不导入 Windows 脚本或覆盖 Rust 清理策略。上游版本：[releases](https://github.com/tanaer/WindowsClear/releases)。 |
| Win11Debloat | 本地主源 v2026.08.24 (`f431c561…`)，补充数据取自 v2026.10.30 (`5d88bfe9…`) / 最新正式版 v2026.10.30 | 最新正式版 AppX 目录及默认关闭的 `DisableDriverUpdates` 已有逐项审阅的 Rust 数据映射；release 后 master 的额外未发布项未直接导入，因为上游 Feature 行缺少本地 Material 所需的完整说明/撤销元数据。 [2026.10.30](https://github.com/Raphire/Win11Debloat/releases/tag/2026.10.30) |
| Android CleanAD | v0.3.1 (`ed1cef11…`) / v0.4.5 (`62cf9f1f…`) | 发现新 release 并更新 Android 映射文档；不移动子模块基线或启用写设备配方。Rust 目前 38 条目录记录均为诊断用途，301 个来源步骤尚无可执行映射；v0.4.5 的机型/通知/Sui 变化须另行重新审计。 [releases](https://github.com/rddmwmddr/android-ad-cleaner/releases) |
| Machunt | 独立脚本 v2.0.0 (`ee21b2ac…`) | Material 安全审计走 Rust；仓库保留的脚本仅支撑 standalone `--deep`/报告兼容，未将 upstream main 原样覆盖到经过本地适配的脚本。 |
| Uninstally | `26ac1a0e…` | 作为本地化与功能参考，没有完整的活动运行时源码依赖，本轮没有可安全同步的数据包。 |
| CAS / Windows activation | CAS 实现已退休 | Windows 激活行为已由 Rust 实现；不把历史 PowerShell 源码更新回产品路径。 |
| YARA / TwinClams | YARA 按版本记录；TwinClams 使用 rolling `master` | 规则在运行时下载并验证，不在本轮生成一份可能过期的内置快照。 |

### 验证

- `cargo check --offline -p app-agent`：通过。
- `cargo check --locked --offline -p app-unified`：通过；出现现有 Android/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。Cargo.lock 仅保留 pi-rust 版本/依赖变化，无其它 registry 包升级。
- 独立对照确认 vendored `rpi-cli` 除 `session.rs` 中宿主诊断适配及根工作区专用 `Cargo.toml` 外，与 pi-rust v0.27.1 源码一致；许可证文件逐字相同。
- 未运行测试、未启动 GUI、未连接 Android 设备、未执行系统清理或安装 Mole。
