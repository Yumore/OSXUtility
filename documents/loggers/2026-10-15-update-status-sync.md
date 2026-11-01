# 软件更新状态与升级命令修复日志（2026-10-15）

- 已定位到 `outdatedPorts` 与 `installedPorts` 状态未同步的问题。
- 已增加更新状态回写、搜索结果状态继承和检测失败提示。
- 无更新界面现提供“同步并检查”，用于刷新 Port 树后重新检测。
- 本机执行 `port outdated` 的输出为 `No installed ports are outdated.`；该环境当前没有可升级端口，未执行会改变软件状态的真实升级操作。
- 已执行 `xcodebuild -project MacPortsUtility.xcodeproj -scheme MacPortsUtility -configuration Debug -derivedDataPath /tmp/MacPortsUtility-derived-data-update-status build CODE_SIGNING_ALLOWED=NO`，结果为 `BUILD SUCCEEDED`。
- 已复现单个升级的旧版 AppleScript 编译失败，与界面所报的语法错误一致。
- 新增 `PrivilegedPortCommandBuilder`，分别处理 shell 参数和 AppleScript 字符串，替换所有管理员命令的旧版混合转义。
- `PrivilegedPortCommandBuilderSmoke` 的编译及参数往返测试通过；测试不执行 MacPorts 的实际安装、卸载或升级。
- 未签名 Release 构建通过，已更新 `build/Release/MacPortsUtility.app`。
