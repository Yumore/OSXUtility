# Rust 迁移 Batch 85：POSIX Kudu 手动系统清理

**日期：2026-11-20**

## 变更记录

- 在 macOS/Linux Cleanup 导航新增 Kudu 手动系统清理页，复用 POSIX 清理 provider，支持可取消扫描、目标覆盖情况、候选筛选/分页/选择和明确确认。
- 清理前由现有 provider 重新核验候选文件身份和安全规则，并移入系统废纸篓。可选关闭浏览器，复用 `cleaner.closeBrowsersBeforeClean` 默认值并保留用户显式勾选。
- 新增 POSIX 清理回执持久化与共用回执 Material 页，支持详情分页、失败项重试、导出和确认清空。手动清理器与计划任务清理器使用独立实例，避免扫描会话互相覆盖。
- 手动确认清理回执与计划扫描历史分别保存。回执文件存放在私有目录，限制索引/详情大小并原子写入；新回执和导出根据 `cleaner.keepDeletionLog` 隐去文件路径。POSIX 不展示依赖完整云操作/删除历史接口的分享动作。
- 更新简中、繁中和英语 UI 文案，并把 POSIX 手动扫描与回执操作接入统一忙碌状态和操作记录。

## 验证

- 核心接口、POSIX 存储、共用回执面板、新增清理面板和本地化文件的 `rustfmt --check --edition 2021 --config skip_children=true` 通过。
- `main.rs` 和 `cleanup_ui.rs` 的新增接线已通过 Cargo 编译；未对这两个大型既有文件做全文件重排，以免引入无关格式差异。
- `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS 主机通过；保留已有 Android/Homebrew dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- 仅安装了 `x86_64-apple-darwin` Rust target。Linux/Windows 交叉编译、测试、GUI/运行时交互均未验证。
- 未删除 legacy 源码。本批只关闭 POSIX Kudu 手动清理与回执的 Rust 功能接线差距，不代表全工程迁移完成。

## 迁移状态

- 当前源码族数量：Rust 770、JS/TS 553、PowerShell 脚本/模块/清单 218、`.ps1xml` 9、Python 3、shell 4、CMD/BAT 1、Swift 0、C# 0。数量包含上游、支持和打包文件，不是功能迁移百分比。
- 后续仍需完成 pi-rust 功能对齐、Android CleanAD recipe 可执行覆盖与设备证据、Cleaner Plus 工作流、Windows/Linux 验证，以及全工程 legacy 可达性审查。

详细计划和复核：`documents/planning/2026-11-20-rust-migration-batch-85-posix-kudu-manual/`。

## 2026-11-20 已推送批次的回执重试状态复核

- Batch 85 原始实现已存在于远端提交 `9554dceb`。复核发现 Unix 回执页虽然完成失败项重试并保存子回执，却把返回的执行结果丢弃；手动清理页因此仍展示已成功移入废纸篓的候选。
- POSIX 手动清理面板现在接收重试结果：成功回收的候选从活动扫描和勾选集合移除，失败候选保留，确认状态重置；回执写入成功或失败会显示在面板中。
- 初次清理和回执重试共用成功候选移除逻辑，并用集合查找，避免大扫描中逐候选线性搜索。
- 定向新面板 `rustfmt --check`、`git diff --check` 和锁定离线 macOS host Cargo check 通过。Cargo check 保留已有 Android/Homebrew dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- `cleanup_ui.rs` 全文件 rustfmt 仍报告两个未修改的既有格式差异，未扩大格式化范围。未运行测试、GUI/实际清理交互或 Linux target/运行验证。
- 原 Batch 85 已推送，此处修正将作为后续提交推送，不改写已推送历史。
