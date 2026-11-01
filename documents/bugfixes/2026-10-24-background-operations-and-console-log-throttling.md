# 2026-10-26 耗时操作后台执行与控制台日志节流

## 现象与定位

部分扫描和操作虽然由异步入口触发，仍会在主线程执行同步文件访问、钥匙串读写、结果解析或废纸篓操作；进程终止与批量移除大文件也直接从界面调用同步服务。控制台每追加一条消息都会替换完整的 `consoleOutput`，连续输出会频繁触发 SwiftUI 刷新。

## 修复

- 将 ClamAV 状态枚举、签名文件检查、FreshClam 配置写入，Mole 可执行文件查找与预览文件解析，Hosts 文件读写前处理，以及 MacPorts 配置/钥匙串读写移出主线程。
- 将 MacPorts 大段结果解析、OSXClear 扫描结果合并、自动化历史的 JSON 编码与偏好读写移到后台执行。
- 将进程归属校验与 SIGTERM、批量移入废纸篓放到后台任务，并在对应操作期间显示加载状态。
- 新增统一操作日志，记录开始、完成/失败、耗时和错误信息；主要扫描、更新、Hosts、清理、卸载、进程及钥匙串操作均接入操作日志。
- 控制台先缓存日志，每秒最多发布一次合并后的增量；待刷新的缓存和已展示文本各自限制在 50,000 字符，避免短时间大量输出导致单次刷新过大。完整日志仍写入文件，OSLog 写入也从主线程移出。
- 命令输出通过并行读取 stdout/stderr，避免在等待进程退出时因管道缓冲区写满而停滞。
- 将每条控制台日志异步追加到 `~/Library/Logs/OSXUtility/operations.log`；日志队列串行写入，单文件达到 10 MiB 后保留一份轮转文件，目录和文件权限分别限制为当前用户访问。
- 补齐应用搜索、Cask 目录加载、应用打开及跳转更新页等操作记录；偏好保存、登录项注册和控制台清空也记录到文件。
- 应用大小统计继续在后台枚举，并补上开始、完成和耗时日志；控制台待刷新缓存也限制在 50,000 字符，避免大段命令输出集中回灌 UI。
- 将 Homebrew Cask 安装目录扫描、应用与 Cask 匹配、应用图标读取、下载缓存清理和登录项注册移出主线程；列表用已有缓存状态渲染，并以占位图标异步替换。
- 应用启动时在后台恢复 MacPorts 状态、安装队列和钥匙串状态；准备期间应用列表展示扫描状态，避免与应用更新检查并发启动。
- 将安全扫描计划及扫描时间写入转为后台串行保存；搜索被新关键词或来源替代时记录取消结果。
- 应用搜索结果与本机已安装应用的匹配和排序也在后台执行，主线程只接收最终列表状态。
- 控制台待刷新的日志改为数组缓存，每秒合并一次更新界面；日志文件写入独立串行队列，不等待文件系统操作完成后才刷新 UI。

## 验证与限制

- `git diff --check` 通过。
- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-io-audit-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。Xcode 仅提示 scheme 未声明 supported platforms。
- 未运行自动化测试，也未通过实际 UI 操作、压力扫描或权限弹窗做运行验证。
- 控制台保留最近 50,000 字符；操作起止、耗时及返回错误有单独记录，但超出上限的旧控制台内容会被裁剪。

## 2026-10-26 补充审查

- 将已安装端口列表过滤/排序、更新项选择、卸载目标准备移到后台计算，界面显示轻量 loading 状态并只接收最终列表。
- 将 OSXClear 候选文件类型筛选、目录分组、统计和文件选择状态整理移到后台；大文件/重复文件选择保护分析及批量结果日志格式化也在后台完成。
- 将进程列表排序、内存与进程历史下采样、安全扫描结果排序和 ClamAV 目标路径检查移出主线程；图表仅发布最多约 600 个采样点。
- 将多路安全扫描结果合并、排序和状态摘要统计整体放到后台，避免大结果集在发布 UI 前仍占用主线程。
- 将应用启动、Finder 展示等 NSWorkspace 操作封装为异步后台调用，并保留操作日志。
- 将 OSXSnap 剪贴板图像/文本读取与写入移到后台，界面任务等待异步结果，图片解码、绘制、编码、OCR 和文件写入继续由后台处理。
- 列表 UI 不再对完整历史/扫描结果进行排序、分组或多次遍历；UI 负责显示状态、接收完成数据和绘制图表。

## 本轮验证

- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-background-operations-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。
- `git diff --check` 与 Xcode 项目文件 `plutil -lint` 通过。
- 编译仅有 scheme 未声明 supported platforms 的 Xcode 提示；未运行自动化测试、真实 UI 操作或压力扫描。
