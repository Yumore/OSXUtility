# Cleaner Plus Activity 日志、POSIX/Windows Privacy Traces 与 Rust 迁移（更新于 2026-11-19）

## Cleaner Plus 页面操作日志

- Cleaner Plus 规则扫描/清理、大文件处置、重复文件与空目录扫描/处置、卸载、无效快捷方式、注册表修复、上下文菜单和文件关联还原将页面级结果及错误写入现有 Activity 任务日志。诊断导出复用现有 Activity 聚合、长度限制和用户目录路径遮蔽。
- 每项详情最多 768 字节，每个操作最多记录 40 条；截断时显示简体中文、繁体中文或英语的遗漏数量。没有新增第二套日志存储，也没有修改 Cleaner Plus Python 来源。

## POSIX Privacy Traces

- Rust provider/UI 扫描 Linux 和 macOS 的标准 Shell/REPL 历史；Linux GTK `recently-used.xbel`、KDE `.desktop` 最近记录；macOS Finder Recent Items 与每应用 `.sfl2`/`.sfl3` 最近文档列表。
- 候选默认不选择；用户勾选并再次确认后才清理。扫描候选上限 4,096；只接受普通单链接文件，通过目录文件描述符和 `O_NOFOLLOW` 打开，清理前复核文件身份。历史文件截断，桌面列表文件按上游方式删除；UI 候选不展示本地路径。
- 行为参考 Kudu 3.8.0，MIT，commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（[上游仓库](https://github.com/AdventDevInc/kudu)）。本次未复制或修改上游 TypeScript 源码，未新增依赖。
- 自定义 `HISTFILE` 现已支持，但仅限用户主目录内、逐级打开的父目录均非符号链接的绝对路径。macOS `LSQuarantineEvent` 数据库清理仍未迁入。Legacy 源码继续保留。

## Windows Privacy Traces 复核

- Windows Recent 与 Office Recent 目录中的直接 `.lnk` 子项已由既有 Kudu system-cleaner provider 接入 Material 审核流程：默认不选择，用户逐项确认，处置前复核缓存文件身份，再移入回收站。本批只核实源码到用户入口的可达性，没有新增实现。
- 上游 Kudu v3.8.0 还支持 8 类注册表 MRU：RecentDocs、RunMRU、TypedPaths、WordWheelQuery、OpenSavePidlMRU、LastVisitedPidlMRU、Map Network Drive MRU 与 RDP Default（限 MRU0–MRU9）。迁移需先快照精确值类型/数据、显示候选并要求确认、成功备份后再变更，并在处置前拒绝扫描后发生的值漂移。
- 当前 Privacy Traces provider 只表示文件路径及扫描身份并走回收站；独立注册表清理 provider 虽有备份，但没有同等确认参数或扫描值快照复核，不能直接复用。没有新增 MRU 或 UI 源码。
- Kudu 明确排除 `Recent\\AutomaticDestinations` 和 `CustomDestinations`，因为 Jump Lists 混有固定项目；本工程不应将整文件作为待清理候选。Registry MRU、Jump Lists 与固定项目仍未迁移。

## 2026-11-19 SQLite/扩展诊断审计

- macOS `LSQuarantineEvent` 未接入。POSIX provider 只锚定父目录 fd 和文件身份，没有把数据库 fd 交给 SQLite；安全实现还需为主库、WAL、SHM 和 journal 提供目录描述符锚定的 no-follow VFS、禁止删除主库、有界可取消执行，并显式返回“行已清理但 WAL checkpoint 忙”的部分状态。未采用路径子进程实现。
- Pi durable SQLite 保持未接入：固定 upstream backend 仅存储 journal frames，未定义会话身份/父子 lineage、JSONL 兼容、replay/recovery、fork/rebind 和删除/保留策略。附加 sidecar 会形成与 canonical JSONL 分离的历史。
- Pi Material 已有扩展能力摘要及 `UiComponent` 面板；loader 启动警告仍被固定版本 `rpi-cli` 的 `NullDiagnostics` 丢弃，应用没有可传入 diagnostics sink 的公开 `prepare_extensions` 参数。本批未新增代码，后续需要上游接口或本地 loader 接缝。
- 本批四项均为接口审计，没有清理用户数据、没有修改 Rust 源码，也没有运行测试或 Cargo 构建；这些条目仍是未迁移功能，不作为完成证明。

## 2026-11-19 macOS quarantine SQLite 可行性审计

- 对照 Kudu v3.8.0 的 SQLite 查询、`secure_delete`、`LSQuarantineEvent` 删除和 WAL checkpoint 行为，并检查 POSIX provider、rusqlite 0.39.0 与 bundled SQLite Unix VFS。直接按路径打开仍有身份复核后的普通文件替换竞态。
- 同目录硬链接工作区不能单独保留 rollback journal 的原路径恢复语义；WAL 模式还要求 SQLite 与其它进程对同一个 SHM inode 协调。当前没有经 ABI 审核并能约束 xOpen/xDelete/xAccess/xFullPathname 及 Unix VFS 内部 xShmMap 的安全实现。
- 决定暂缓 macOS quarantine 数据库清理；保留 Rust UI 的不支持说明，不执行数据库扫描/更改，不声称完成此项迁移。重新启动实现前须解决主库、WAL/SHM/journal 身份、锁、取消、崩溃恢复和 checkpoint partial result 的端到端契约。

## Batch 13 增量

- Cleaner Plus 重复文件扫描现支持最多 32 个独立扫描根，跨根分组并保留每个副本的根索引和元数据；统一限制 200,000 个目录项/30 秒，处置前检查扫描根、路径、身份、修改时间和 SHA-256。零字节文件被排除。Windows 系统盘仍可扫描，但系统盘候选不能移入回收站，和 Python 隐藏 C 盘选择器存在差异。
- Pi Agent 聊天现支持受信任工作区 `@` 路径补全，异步搜索并按代次丢弃过期结果；限制 10,000 项、2,048 个目录、深度 64 和 50 条建议，跳过符号链接及非 UTF-8 名称，并过滤隐藏/常见构建输出/敏感名称。单次文件系统调用无法被取消，符号链接检查和后续读取之间仍有本机 TOCTOU 窗口；本功能不读取文件内容。

## 验证范围

- 受影响叶文件的定向 `rustfmt --check` 与 `git diff --check` 通过；修改了 main/UI 文件的行格式，避免整理无关的既存文件格式差异。
- 最终集成后的 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过。仍有既存 Android integration/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、macOS GUI/文件操作或 Windows/Linux target 构建与运行；当前 sysroot 仅安装 `x86_64-apple-darwin`。

## Batch 17 Cleaner Plus 与 POSIX Kudu parity

- Cleaner Plus 规则管理器现为可见规则路径提供复制、打开现存文件和定位现存目标的右键菜单。对照 `scripts/cCleanerPlus/upstream/main.py` 的规则行上下文菜单，复用现有跨平台文件动作 helper 与简中/繁中/英语字符串；上游 Python 主程序仍有其它未迁流程，不能删除。
- POSIX Kudu YARA 扫描现从固定上游 Darwin/Linux trusted install roots 与用户安装 roots 构建路径信任；只对 `PublisherTrust::Full` 的 vendor 安装路径跳过 YARA-X，复用 app-core 信任目录策略。可信根必须是现存、规范化且末级不是符号链接的目录；根缺失或验证失败时不授予信任。双扩展名、脚本、ClamAV、macOS code-sign、Hosts 和 persistence 检查保持运行。
- Kudu 行为来源为 v3.8.0 MIT，commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（`https://github.com/AdventDevInc/kudu`）；本次没有修改或复制上游 TypeScript。Kudu 其它上游扫描阶段仍未全迁，`KUDU_SCAN_FULL_COVERAGE_MIGRATED` 保持 false。
- 验证：受影响 Rust 文件 rustfmt 与 `git diff --check` 通过；macOS host app-unified Cargo check 通过。未运行测试、真实扫描、隔离动作、GUI 或 Windows/Linux 构建与运行。

## 2026-11-19 Batch 18 安全边界复核

- Windows Kudu scanner phases 2–7 与固定 v3.8.0 上游比对后未发现可安全单独补齐的检测差异；Windows native AV 两边均不执行，Rust 对部分扫描采取更严格的 fail-closed 结果处理。
- Cleaner Plus 大文件选项提示与 Rust 扫描器及 Python 常量逐项一致：所有 `.sys` 文件始终跳过；启用可选跳过后，还跳过 `pagefile.sys`、`hiberfil.sys`、`swapfile.sys`、`MEMORY.DMP` 和 VHD/VMDK/VDI/QCOW/OVA 等配置扩展名。提示支持三语。
- Windows Registry MRU 和 macOS quarantine SQLite 本批只完成安全契约审查，没有更改用户数据或增加清理实现。前者仍缺精确类型和值快照、写前复核、完整备份及 MRU 分组有序处置；后者仍缺覆盖主库/WAL/SHM/journal 的 descriptor-anchored native SQLite VFS、锁/cancel 和 checkpoint partial result。

## 2026-11-19 Batch 19 Windows shortcut target parity

- 上游 Kudu shortcut target resolver 会区分 missing 与 unknown。Rust Windows provider 现在要求 drive/UNC root 可达并收到明确 `NotFound`，才将目标列为断链；离线 share、访问拒绝、其它 I/O 错误及非支持 URI 均跳过。扫描指纹复核、SHA-256、用户确认和回收站处置未改。`rustfmt --check` 与 `git diff --check` 通过；未运行 Windows target 构建、扫描或处置。

## 2026-11-19 Batch 21 Windows/Mac privacy trace safety review

- Windows Registry MRU remains unimplemented. Generic per-value cleanup has no grouped typed-value/subkey snapshot or order-metadata partial-failure contract. The existing Kudu backup provider requires elevation and writes integrity seals under HKLM; the Privacy Traces panel only owns the POSIX provider. A safe implementation needs a verifiable non-elevated HKCU backup path, exact list snapshots, revalidation after backup, a grouped clear action, and localized partial results. No admin-only behavior narrowing was introduced.
- macOS `LSQuarantineEvent` remains unimplemented. Upstream validates the database by path and later opens it again through SQLite; `-nofollow` prevents a symlink but not replacement of a regular file between validation and open, and WAL/SHM identity is not snapshotted. A safe implementation needs a custom SQLite VFS constrained to the retained directory fd and `openat`/`O_NOFOLLOW`, with cancellable bounded transactions and explicit secure-delete/checkpoint partial status. No path-based subprocess mutation was introduced.
- No tests or builds were run for these read-only contract audits. Legacy files remain pending parity and reachability review.

## 2026-11-19 Batch 35 Windows registry MRU migration

- The shared Material Privacy Traces panel now uses an app-core provider contract. POSIX keeps its descriptor-relative file identity checks; Windows adds the eight Kudu v3.8.0 HKCU registry lists: RecentDocs, RunMRU, TypedPaths, WordWheelQuery, OpenSavePidlMRU, LastVisitedPidlMRU, Map Network Drive MRU, and Remote Desktop Default MRU0–MRU9.
- Registry candidates expose only an opaque ID, localized category, and entry count. The Windows provider keeps exact typed/raw value snapshots in memory, uses bounded value/key/byte counts, and refuses to mutate if the list changes before or after backup. Only matching name/type values and eligible leaf sublists are removed; ordering values are last and remain when an earlier deletion is incomplete.
- Each selected list is exported to the existing Kudu backup folder and validated against the exact HKCU SOFTWARE list scope before cleanup. A SHA-256 seal is stored under the current user's HKCU Kudu key, so backup and cleanup can run without elevation. Recovery Centre retains its existing administrator requirement for registry import. The per-user seal detects accidental or mismatched-file changes; it does not protect against a compromised same-user account.
- Simplified Chinese, Traditional Chinese, and English labels describe the Windows lists and registry-entry counts. No Jump Lists, ShellBags, UserAssist, Timeline, Recall, clipboard history, or first-party legacy source was added or removed.
- Verification: targeted leaf-source Rust 2021 formatting, `git diff --check`, and locked offline macOS `app-unified` host `cargo check` passed. Direct host compilation of `app-platform-windows` is not a valid Windows check and fails on existing `std::os::windows`/Windows API references; the Windows GNU target library is absent. No tests, Windows target build, GUI, registry scan, or cleanup were run.
