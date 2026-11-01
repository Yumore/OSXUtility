# OSXClear 清理工作区接入记录（2026-10-25）

## 实现

- 移除 Cache Cleaner 与 Mole Cleanup 页面切换；OSXClear 页面默认不扫描、不勾选、不清理。
- 用户点击后先扫描 Cache 根目录，再调用 `mo clean --dry-run` 读取 Mole 预览清单，并按文件路径去重、按所在文件夹归组。
- 新增文件类型筛选、按文件/文件夹选择、清理确认和移动到废纸篓；清理后保留“重新扫描”状态。
- 扫描状态、结果和最近扫描时间保存在应用进程级管理器中，侧栏切换不丢失；新进程从“开始扫描”开始。
- 清理只接受本次扫描结果中的用户目录文件，并排除废纸篓与符号链接路径。
- 不在进入 OSXClear 时检查 Mole；每次用户发起扫描、Cache 阶段完成后，检查 Mole 命令是否存在，缺失则用官方脚本安装至当前用户的 `~/.local/bin` 并继续 Mole dry-run。安装失败时显示原因，重新扫描可重试。

## 审查与验证

- 审查 `OSXClearManager.swift`、`MoleManager.swift`、`BeagleXCacheCleanerService.swift`、`BeagleXCleanerItem.swift`、`OSXClearView.swift`、`BeagleXCacheCleanerView.swift`、`MacPortsUtilityApp.swift` 和 Xcode 项目文件。
- `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 与 `git diff --check` 通过。
- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Debug CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 未运行自动化测试、GUI 实机检查或真实 Mole dry-run；运行时扫描与废纸篓权限仍需在 macOS 界面确认。

## Mole 预览接口

使用官方 Mole CLI 的 `mo clean --dry-run`，并读取其 `~/.config/mole/clean-list.txt` 预览路径；不调用会执行删除的 `mo clean`。
参考：[Mole README 安装说明](https://github.com/tw93/Mole#quick-start)、[Mole README 安全预览说明](https://github.com/tw93/Mole#safety)、[官方 install.sh](https://github.com/tw93/Mole/blob/main/install.sh)、[clean.sh](https://github.com/tw93/Mole/blob/main/bin/clean.sh)。

## MacOSCleaner 与 PureMac 功能接入（2026-10-25）

- OSXClear 改为 Cleaner、Storage、App Uninstaller 三段式工作区；将原 Large Files 侧栏项目收进 Storage，并把已有应用卸载器纳入 OSXClear。
- Cleaner 增加通用用户缓存、用户日志、Homebrew 下载、Xcode Simulator 缓存和 Mail 下载附件扫描项；有潜在数据保留价值的候选显示风险提示，仍需逐项选择并确认移入废纸篓。
- Storage 移除前检查普通文件、文件大小和修改时间；重复项另外核验 SHA-256。整组选择重复项时保留一个副本；后台删除前复核保留副本，如已变化或消失则跳过整组；切换大文件/重复文件模式时清空旧选择。
- 成功移入废纸篓的每条文件路径以及失败原因都会写入已有应用日志文件；扫描、卸载和 Storage 的逐项结果继续通过现有日志封装记录。
- 沿用现有后台扫描、界面 loading 与 `withOperationLog` 操作日志机制，未引入上游源码或新增第三方依赖。
- 许可核对：MacOSCleaner 仓库说明其为 GPLv3 + Commons Clause，商业/专有分发受限；PureMac 仓库说明采用 MIT。本次只参照功能说明，复用本项目代码实现。
- 需求文档：`documents/demands/2026-10-23-osxclear-unified-cleanup.md`（标题日期已更新）。

### 本次审查与验证（2026-10-25）

- 独立复核 OSXClear 分段导航、扫描后台执行、清理快照校验、重复文件保护、卸载入口和日志路径；发现并修正了存储页缺少清理入口、重复项模式切换残留勾选，以及保留副本变化时仍可能继续清理的边界。
- 缓存扫描额外跳过软件包内容；缓存清理成功时逐条记录移入废纸篓的路径。
- `git diff --check` 与 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-osxclear-integration-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。
- 未运行自动化测试或 GUI 实机验证；未验证对不同 macOS 权限状态、超大目录和真实重复文件的运行表现。
