# 2026-11-08 Rust 跨平台整合记录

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
