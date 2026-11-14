# 2026-11-14 Rust Windows 进程管理 UI 迁移

## 变更

- 在 `app-unified` 添加仅 Windows 显示的 Process Management 导航和 egui + Material 页面，复用 `app-core` 的进程快照、资源搜索及受身份/系统保护规则约束的进程树终止流程。
- 搜索在后台采样两次进程状态（间隔 750 ms），可按进程名称或打开的文件路径查找，并允许取消；列表显示 CPU、内存、映像路径、后代进程数和打开资源。
- 保护原因非空的进程不可选择。结束前列出所选进程并要求确认；退出确认窗口或离开页面会撤销待确认状态。执行结果由共享逻辑重新验证进程身份及保护状态。
- 搜索、待确认和终止状态参与统一安全操作互斥；Monitoring 页进程终止及清理任务也会阻止本页启动任务，Monitoring 终止按钮使用同一互斥。
- 每帧后台轮询进程搜索和终止结果，即使用户离开页面也会更新状态并释放忙碌锁。Monitoring 和 Process Management 各自的确认窗口在离开页面、点击取消或关闭窗口时撤销待确认状态。
- 固定文案和状态信息覆盖简体中文、繁体中文和英语。进程名称、文件路径及底层 provider 诊断保持原值。

## 验证

- `cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS 主机目标）。
- 新 UI 模块 `rustfmt --check`、46 个引用文案键及其三语言数量/占位符静态核对、`git diff --check` 通过。
- 未运行测试、实际进程/文件占用搜索、结束操作或 GUI 验收。当前 MacPorts Rust sysroot 未安装 Windows 标准库，因此 `cfg(windows)` 的主程序接线和 Windows provider 未完成目标编译检查。
- 编译输出保留既有 Android recovery dead-code 警告；Cargo 同时提示 `block 0.1.6` 的未来兼容性警告。

## 未完成的关联工作

旧 PowerShell 进程管理和 C# 打开文件句柄枚举仍有调用方，尤其高资源进程清理会动态编译 C# Material 确认界面。因此本次仅增加统一 Rust UI，不删除旧源文件；需继续审计该流程和其余旧 Swift/C#/PowerShell 入口，达到功能对等后再退役旧入口。
