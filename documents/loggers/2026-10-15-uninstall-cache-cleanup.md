# 卸载缓存清理修复日志（2026-10-15）

- 已将卸载后的 MacPorts 缓存清理纳入同一次管理员授权操作。
- 清理命令：对本次卸载的每个端口执行 `port clean --all <portname>`。
- 已保留应用内缓存失效和已安装端口列表刷新逻辑。
- 已执行 `xcodebuild -project MacPortsUtility.xcodeproj -scheme MacPortsUtility -configuration Debug -derivedDataPath /tmp/MacPortsUtility-derived-data-cache-cleanup build CODE_SIGNING_ALLOWED=NO`，结果为 `BUILD SUCCEEDED`。
