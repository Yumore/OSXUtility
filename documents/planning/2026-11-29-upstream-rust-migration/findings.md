# Findings & Decisions

## Requirements
- 移植最新上游仓库的适用变更，推进现有 Rust 迁移并创建本地提交。

## Research Findings
- 起始 `main` 与远程 `origin/main` 一致，为 `b22932f79`，工作树干净。
- 上次已接入 pi-rust v0.27.1 和 Mole V1.74.0；Kudu 的 macOS 防火墙状态列为迁移差异。
- GitHub Releases API 返回 pi-rust v0.33.0、Mole V1.75.0、Kudu v3.15.0、C Cleaner Plus v0.8.5、Win11Debloat 2026.10.30 和 Android CleanAD v0.4.5。WindowsClear 的正式标签为 v0.1.3，网页展示名需与标签区分。
- Machunt 桌面审计已有 macOS Application Firewall 的只读检测。Kudu 对应视图可以复用现有探测语义。
- pi-rust v0.33.0 为 `77d6bc3a551bcc14506c7904e4f447ca357d797f`，11 项 Git 依赖需要一并更新。本地 rpi-cli 的差异限于 Cargo 工作区依赖声明和宿主诊断注入。
- Mole V1.75.0 为 `9c8d45cfa256df5fdce8c804e28b6b486bd6efaf`，tag 参数、`--prefix` 与清理预览路径仍兼容。
- Kudu v3.15.0 为 `770a4dc55e4440c4d74032f1f8141aaaf61b253e`，macOS 状态从 `socketfilterfw --getglobalstate` 读取；数字 0、1、2 分别表示关闭、启用、阻止所有传入连接。
- C Cleaner Plus v0.8.5 为 `432bc46967ad32583cffe6df19a63717d4be8bba`，当前 10 个规则文件逐字节一致。新版将回收站操作改为带回调的 Windows Shell 批处理，并改变快速检查的默认删除方式。
- Kudu 的 WinGet 本地化修复（`0d5e19bae0cbfb1fd2ad024926230314a792cab6`）适用于本地 Rust 核心，当前代码会按空白拆分韩语多词表头。Kudu 的 Windows.old 回滚保护（`6103a59b10e909e2e16def26e2848aa7a8ffd101`）也适用；普通清理规则仍列出了该目录，Rust 已有单独的确认入口。
- Kudu v3.15.0 的 macOS 和 Linux 系统清理规则与本地快照逐字节一致。上游 MIT 许可与本地留存文本相同。

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| 核对 Releases API 与固定标签 | 网页缓存可能滞后，移植以标签实际指向的 commit 为准。 |
| 从普通 Kudu 清理目标移除 Windows.old | Kudu 手动和计划扫描共用这份规则，Rust 已有专用的旧系统安装清理、扫描预检和显式确认。 |
| 复用工作区的 SQLite | Cargo 只允许一个 `libsqlite3-sys` 链接目标，pi-rust CLI 的宿主登记和生命周期统计使用现有 `rusqlite`。 |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| GitHub 的短时间归档请求超时，部分 API 请求达到频率限制 | 使用 Git 获取 pi-rust 固定提交，Kudu/Mole 用固定提交原始文件及已取到的 GitHub compare 核对。 |
| 旧诊断补丁与 pi-rust v0.33.0 的启动和重载代码冲突 | 以新版源码为基线，将 Material 回调接到上游清理追踪旁，继续使用新版重载许可。 |
| 工作区 `rusqlite 0.39.0` 不支持直接将 SQL 整数读入 `usize` | SQL 计数以 `i64` 读取，向外暴露的非负数量经范围检查后转换。 |

## Resources
- `documents/loggers/2026-11-23-upstream-update-sync.md`
- `documents/demands/2026-11-08-rust-cross-platform-integration.md`
