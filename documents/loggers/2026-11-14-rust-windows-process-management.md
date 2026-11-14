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

## 2026-11-14 高资源进程工作流迁移续

- 在 Process Management 页添加“高资源进程”页签，复用 `app-core` 扫描模型和 Windows 扫描/处置 provider；后台按现有默认阈值采样并核验签名，按映像父目录分组，预览目录快照及已迁移范围的启动引用。
- 只允许已核验的未签名、哈希不匹配或不受信任候选进入选择。处置需管理员权限和二次确认；结束前 provider 重核进程 ID/启动时间/映像、签名哈希和保护策略。移除启动引用需目标匹配及指纹复核。整个父目录删除默认关闭，须显式勾选；要求本组候选已全部选择并成功结束、所有已发现启动引用均可移除且已选择并成功移除。provider 会再次检查目录快照、保护路径和仍在运行的映像。
- 复核发现取消目录/启动引用预览后，已返回的部分分组仍可选择处置；已添加全局不完整预览门控，取消预览时禁止结束进程、移除引用及删除目录，直到重新扫描。目录删除的界面说明也明确要求所有已发现引用都可移除且已选择。
- 扫描、预览、处置和待确认状态纳入应用级互斥；即使切页也继续轮询。Automation 历史仅记录操作类别和汇总数量，不记录进程路径或引用详情。固定界面文案覆盖简中/繁中/英语。
- `cargo check --locked --offline --jobs 6 -p app-unified`、目标文件 `rustfmt --check`、三语言键/占位符静态核对和 `git diff --check` 通过（macOS 主机共享代码）。未运行测试、实际扫描/处置或 GUI。当前 Rust 安装缺少 Windows 标准库；另一次直接在 macOS 主机检查 `app-platform-windows` 因该 crate 的 Windows 专属 API/条件分支和无关的既有重复定义报错，不能替代 Windows 目标编译，故 Windows-only 构造接线/provider 尚未编译验收。
- 旧 PowerShell/C# 高资源清理入口仍保留；继续核实其余迁移点后才能删除。既有 app-platform Windows provider 逻辑经源代码复核其管理员、进程身份、签名哈希、保护路径和目录快照检查；未在 Windows 上执行。
