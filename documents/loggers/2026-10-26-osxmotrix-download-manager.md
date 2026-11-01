# OSXMotrix 接入记录（2026-10-26）

## 实现

- OSXMotrix 排在 OSXHosts 后面，作为主窗口内的下载管理页。
- 新增 aria2 进程/RPC 服务、任务模型和主窗口生命周期管理。支持 aria2 任务列表轮询、添加 URL/magnet/`.torrent`、暂停、继续、移除和打开目标目录。
- RPC 使用 `127.0.0.1` 与随机 token；token 保存在权限为 `0600` 的应用支持配置中，session 文件存放在 OSXUtility 应用支持目录。
- 长操作使用 async/await 与 actor 服务，下载数据由 aria2 子进程处理；应用内操作使用 `PortsManager.withOperationLog`；轮询失败仅在错误变化时记录，下载完成或失败时记录终态事件，控制台沿用每秒增量刷新。
- 运行环境需要独立安装的 `aria2c`。没有复制 MotrixMac 源码或它随仓库提供的 aria2 二进制。

## 审查与验证

- 审查导航顺序、aria2 可执行文件缺失、RPC localhost/token 限制、会话路径、任务失败和移除文件保留行为；发现并修复运行期间切换下载目录后目录可能不存在的问题，也将打开目录纳入成功/失败日志。暂停任务在未知大小时显示连接指示的问题一并修复。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-osxmotrix-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build` 通过；仅有 Xcode generic destination 元数据警告。
- `git diff --check` 和 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- 未运行网络下载、magnet/torrent 联机或实际 UI 验收；未进行 Release 打包。
