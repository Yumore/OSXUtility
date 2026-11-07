# 2026-10-28 系统进程静默执行与日志记录

## 问题

Rust GUI 通过 `std::process::Command` 启动 Windows 控制台工具时，没有统一设置 `CREATE_NO_WINDOW`。因此部分维护操作会闪出控制台窗口；进程输出也只在各自调用路径中读取，没有统一追加到持久日志。

## 处理

- 共享 `ProcessRunner` 在 Windows 上隐藏控制台窗口，并继续捕获 stdout、stderr、退出码、耗时、超时和取消状态。
- 新增公共的静默输出执行器，供计划任务、DNS 缓存刷新、Junction 创建、robocopy、MSI、PowerShell、DISM 和 taskkill 等非交互命令使用；进程输出通过该执行器捕获。
- 包管理器、网络清理和 AppX PowerShell 自定义管道也设置隐藏窗口标志并记录已捕获的输出。
- 记录按 UTC 日期追加到 `reports/YYYYMMDD/system-processes.jsonl`。每条记录保留可执行文件名、启动时间、退出码、耗时、超时/取消状态及 stdout/stderr；每种输出最多保留 32 KiB。为避免泄露令牌或路径中的命令参数，日志不记录参数和工作目录。
- HTCondor MSI 改为 `/qn /norestart` 静默安装，同时保留 MSI 自身的详细安装日志文件。
- Explorer 打开目录等面向用户的入口保持现有可见行为。

## 验证

- 使用仓库本地 Windows GNU Rust 工具链对改动文件运行 rustfmt。
- `cargo check -p app-ui --bin antidefender --locked --jobs 4` 通过。
- 未运行测试，也未启动应用执行真实 Windows 系统操作；JSONL 文件的运行时落盘和 GUI 窗口表现尚未在设备上手动确认。

## 限制

日志记录尽力写入；日志目录或文件不可写时不会把已执行成功的系统操作改判为失败。`ProcessResult` 会保留共享执行器的日志写入错误信息。
