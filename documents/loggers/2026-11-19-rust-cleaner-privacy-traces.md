# Cleaner Plus Activity 日志、POSIX Privacy Traces 与 Rust 迁移（2026-11-19）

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
- 注册表 MRU、Jump Lists 与固定项目仍未迁移。

## Batch 13 增量

- Cleaner Plus 重复文件扫描现支持最多 32 个独立扫描根，跨根分组并保留每个副本的根索引和元数据；统一限制 200,000 个目录项/30 秒，处置前检查扫描根、路径、身份、修改时间和 SHA-256。零字节文件被排除。Windows 系统盘仍可扫描，但系统盘候选不能移入回收站，和 Python 隐藏 C 盘选择器存在差异。
- Pi Agent 聊天现支持受信任工作区 `@` 路径补全，异步搜索并按代次丢弃过期结果；限制 10,000 项、2,048 个目录、深度 64 和 50 条建议，跳过符号链接及非 UTF-8 名称，并过滤隐藏/常见构建输出/敏感名称。单次文件系统调用无法被取消，符号链接检查和后续读取之间仍有本机 TOCTOU 窗口；本功能不读取文件内容。

## 验证范围

- 受影响叶文件的定向 `rustfmt --check` 与 `git diff --check` 通过；修改了 main/UI 文件的行格式，避免整理无关的既存文件格式差异。
- 最终集成后的 `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS host 通过。仍有既存 Android integration/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、macOS GUI/文件操作或 Windows/Linux target 构建与运行；当前 sysroot 仅安装 `x86_64-apple-darwin`。
