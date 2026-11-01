# 2026-10-31 OSXClear 清理、存储与残留扫描工作区

## 目标

参考 [MacOSCleaner](https://github.com/AlexTkDev/MacOSCleaner) 和 [PureMac](https://github.com/momenbasel/PureMac) 的公开功能文档，将清理、存储扫描和手动残留扫描收纳到 OSXClear。应用卸载从 Applications 的已安装软件列表发起，避免在清理工具中重复列出软件。优先复用本项目已有服务，保持 macOS 14+ 与 Intel/Apple Silicon 支持。

OSXClear 提供 Cleaner、Storage、Leftover Scanner 三个区域：

- **Cleaner**：用户点击 Start Scan 后扫描本机用户目录中的缓存候选，再运行 Mole `clean --dry-run` 并合并预览；进入页面不自动扫描或清理。
- **Storage**：复用大文件与重复文件扫描器，用户选择扫描文件夹；重复项按文件大小、头部校验和及 SHA-256 分组，整组勾选移除时至少保留一份。
- **Leftover Scanner**：手动扫描当前用户 Library 中已知目录的孤儿候选；每项由用户审阅并确认后移入废纸篓。
- **Applications 卸载**：从已安装软件行发起，重新发现目标应用与已知用户 Library 残留；逐项选择后确认移入废纸篓。Finder 右键卸载走相同流程，Apple 系统应用不可卸载。

## 清理目录与安全规则

- 在现有 Xcode、SwiftPM、CocoaPods、Node、Yarn、pnpm、Gradle、Maven、浏览器和媒体应用候选之外，增加动态 `~/Library/Caches/*`、`~/Library/Logs/*`、Homebrew 下载缓存、Xcode Simulator 缓存，以及 Mail 下载附件候选。
- 扫描包含路径、大小、来源及风险提示；候选项默认不选择。Mail 下载附件、应用日志、通用缓存和 Simulator 缓存须显示可见提醒。
- Cleaner 仅扫描用户目录内的普通文件；Storage 仅扫描用户明确选择的目录，并跳过软件包内容。两者都排除符号链接；移动前复核文件类型、大小和修改时间，重复文件还复核 SHA-256，拒绝已变化或已消失的候选项。
- 清理、重复文件移除和手动孤儿残留扫描均要求用户选择并确认，然后移动到废纸篓。Applications 中的应用和可选 Library 残留使用同一确认原则。重复文件每组至少保留一份。
- 不扫描或直接删除 iOS 设备备份、Docker 镜像/容器、系统缓存、Time Machine 快照或模拟器运行时；这些内容需要独立的包级/系统级清理流程。

## 后台任务与日志

- 文件枚举、目录大小计算、哈希和卸载发现都在后台线程执行；UI 显示对应加载状态，不阻塞其他控件响应。
- 每个扫描、安装 Mole、合并结果、清理及卸载操作记录开始、结果/失败和耗时到日志文件；应用控制台复用每秒增量刷新。
- Cleaner 扫描首次运行时按需检查并安装 Mole 到当前用户 `~/.local/bin`，然后继续 dry-run；失败后可重新扫描重试。

## 接入实现

- 参考 MacOSCleaner 与 PureMac 的缓存/日志清理、存储浏览、大文件、重复文件与应用卸载功能；OSXClear 仅提供 Cleaner、Storage、Leftover Scanner 分段。Applications 现有安装/卸载软件行承载应用卸载；Finder 请求切到该工作区，并复用同一审阅与确认流程。
- 清理候选新增动态 `~/Library/Caches/*`、`~/Library/Logs/*`、Homebrew 下载、Xcode Simulator 缓存和 Mail 下载附件，并在可能删除本地附件或诊断日志的类别显示提醒。
- 重复文件整组勾选时按路径排序选择保留副本；后台移除前校验保留副本仍存在且内容匹配，如已变化则跳过该组。模式切换清空勾选，防止把旧模式的选择带入另一种扫描。移动前校验扫描快照，重复组额外复算 SHA-256。
- 未复制上游源码。MacOSCleaner 仓库标注 GPLv3 与 Commons Clause，按上游许可边界仅采用公开功能作为设计参考；PureMac 为 MIT，本次也复用本项目实现。

## 参考与许可边界

- MacOSCleaner 文档列出的缓存清理、磁盘分析、重复项和应用卸载能力作为功能参考。上游采用 GPLv3 + Commons Clause，商业分发还需单独商业许可；不复制或链接其源码。
- PureMac 文档中的清理分类、存储浏览、重复项和应用卸载能力作为功能参考。上游为 MIT；本次复用 OSXUtility 现有实现，不导入 PureMac 源码。
- 参考：[MacOSCleaner README](https://github.com/AlexTkDev/MacOSCleaner)、[PureMac README](https://github.com/momenbasel/PureMac)。
