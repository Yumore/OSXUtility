# Cleaner Plus Activity 日志与 POSIX Privacy Traces Rust 迁移（2026-11-19）

## Cleaner Plus 页面操作日志

- Cleaner Plus 规则扫描/清理、大文件处置、重复文件与空目录扫描/处置、卸载、无效快捷方式、注册表修复、上下文菜单和文件关联还原将页面级结果及错误写入现有 Activity 任务日志。诊断导出复用现有 Activity 聚合、长度限制和用户目录路径遮蔽。
- 每项详情最多 768 字节，每个操作最多记录 40 条；截断时显示简体中文、繁体中文或英语的遗漏数量。没有新增第二套日志存储，也没有修改 Cleaner Plus Python 来源。

## POSIX Privacy Traces

- Rust provider/UI 扫描 Linux 和 macOS 的标准 Shell/REPL 历史；Linux GTK `recently-used.xbel`、KDE `.desktop` 最近记录；macOS Finder Recent Items 与每应用 `.sfl2`/`.sfl3` 最近文档列表。
- 候选默认不选择；用户勾选并再次确认后才清理。扫描候选上限 4,096；只接受普通单链接文件，通过目录文件描述符和 `O_NOFOLLOW` 打开，清理前复核文件身份。历史文件截断，桌面列表文件按上游方式删除；UI 候选不展示本地路径。
- 行为参考 Kudu 3.8.0，MIT，commit `f7fbe86ff8b604349ff91cb0c47ebdafb67f01a9`（[上游仓库](https://github.com/AdventDevInc/kudu)）。本次未复制或修改上游 TypeScript 源码，未新增依赖。
- 尚未迁入 macOS `LSQuarantineEvent` 数据库清理和位于用户主目录内的自定义 `HISTFILE`；Windows Privacy Traces 不在本批 POSIX 切片内。Legacy 源码继续保留。

## 验证范围

- 受影响 Rust 叶文件的定向 `rustfmt --check` 与 `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 `x86_64-apple-darwin` 通过。仍有既存 Android integration/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、macOS GUI/文件操作或 Windows/Linux target 构建与运行；当前 sysroot 仅安装 `x86_64-apple-darwin`。
