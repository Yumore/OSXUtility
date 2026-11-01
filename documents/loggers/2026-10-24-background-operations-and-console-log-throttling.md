# 后台操作与控制台日志节流记录（2026-10-26）

## 实施记录

- 核查 PortsManager、ClamAV、Mole、OSXHosts、OSXClear、OSXStats、BeagleX 清理/扫描和相关 SwiftUI 按钮的同步 I/O、加载状态及日志调用。
- 将需要同步等待的进程、文件和钥匙串工作交给后台任务；将大段端口结果解析、清理结果合并和自动化历史持久化移出主线程。
- 增加带操作名、开始/完成/失败和耗时的统一日志包装，并为相关界面显示加载反馈。
- 控制台消息先写入缓存，再每 1 秒合并发布一次；单次发布时完成长度裁剪，避免反复完整文本更新。
- 新增 `~/Library/Logs/OSXUtility/operations.log` 持久日志，控制台日志及应用搜索、设置变更、登录项操作均异步写入；文件串行落盘并按 10 MiB 轮转。
- 复查应用列表渲染中的同步 Caskroom 访问和图标请求，将目录扫描、应用匹配、图标加载、更新包清理及登录项操作放入后台任务；增加启动状态 loading。
- 控制台未发布缓冲区也限制为最近 50,000 字符，完整命令输出仍保留在日志文件；应用大小统计纳入操作耗时日志。
- 修正安装、卸载和更新被并发操作拦截时只写 OSLog、未进入应用控制台的情况，确保这些拒绝结果也进入日志文件。
- 安全扫描计划及扫描时间偏好写入转为后台串行保存；被后续查询取消的搜索也会记录结束状态。
- 应用搜索结果与本机应用的匹配、排序移到后台计算，避免结果量增大时占用 UI 线程。
- 保留工作区原有 ClamAV 社区签名、授权、资源和项目文件改动，并在其上追加线程与日志处理。
- 二次审查视图侧热点：将已安装端口过滤排序、批量选择准备、OSXClear 文件分组及大文件保护选择分析移到后台，并增加结果准备中的 loading。
- 进程采样排序、安全结果排序、ClamAV 扫描目标检查和进程/内存历史图表下采样均在后台执行，图表只发布有限采样数据。
- NSWorkspace 打开链接、应用与 Finder 定位操作改为异步后台调用；原生面板等仅负责用户交互的操作保留在 UI 线程。
- OSXSnap 剪贴板图像/文本读写改为后台异步调用，和既有的后台图像解码、绘制、PNG 编码、OCR、文件写入保持同一执行边界。
- 多路安全扫描结果的合并、排序和状态摘要统计也转到后台，界面只接收扫描结果及状态摘要。
- 审查并修复本轮 Debug 构建发现的列表模型引用及大文件日志结果返回问题。

## 验证结果

- `git diff --check` 通过。
- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-io-audit-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。
- Xcode 输出 scheme 未声明 supported platforms 的提示；已修正本次新增的 Sendable 捕获警告。
- 未运行自动化测试或设备/UI 验证。
- 2026-10-26 macOS Debug 编译通过，命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-background-operations-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`；仅有 scheme 未声明 supported platforms 提示。
- 本轮 `git diff --check` 和 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过，未运行自动化测试、真实 UI 操作或压力扫描。
