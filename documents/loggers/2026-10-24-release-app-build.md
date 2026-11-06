# Release App 构建与安装记录（更新至 2026-11-07）

## 2026-11-07 菜单栏位置保存功能 Release 构建

- 构建前确认没有其他 Xcode 构建任务运行。
- Release 编译成功：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData -jobs 6 CODE_SIGNING_ALLOWED=NO build`。
- 使用 `ditto -c -k --sequesterRsrc --keepParent build/DerivedData/Build/Products/Release/OSXUtility.app build/Release/OSXUtility.zip` 打包；`unzip -t build/Release/OSXUtility.zip` 检查通过。
- 产物：`build/DerivedData/Build/Products/Release/OSXUtility.app`（约 30 MiB）和 `build/Release/OSXUtility.zip`（约 9.0 MiB）；Bundle ID `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）。
- 主程序包含 `arm64` 与 `x86_64`；App 的 `Info.plist` 校验通过。本次 Release 包含为菜单栏 `NSStatusItem` 添加的固定 `autosaveName`。
- Xcode 提示 scheme 未声明 supported platforms，但 Release 构建退出码为 0。产物未签名、未公证；未安装或启动 GUI，未验证实时菜单栏排序。

## 2026-11-06 Release 构建与 ZIP 打包

- 构建前确认没有其他 Xcode 构建任务运行。
- Release 编译成功：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData -jobs 6 CODE_SIGNING_ALLOWED=NO build`。
- 使用 `ditto -c -k --sequesterRsrc --keepParent build/DerivedData/Build/Products/Release/OSXUtility.app build/Release/OSXUtility.zip` 打包；`unzip -t build/Release/OSXUtility.zip` 检查通过。
- 产物：`build/DerivedData/Build/Products/Release/OSXUtility.app`（约 30 MiB）和 `build/Release/OSXUtility.zip`（约 9.0 MiB）；Bundle ID `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）。
- 主程序包含 `arm64` 与 `x86_64`；App 的 `Info.plist` 校验通过。
- Xcode 提示 scheme 未声明 supported platforms，但 Release 构建退出码为 0。产物未签名、未公证；未启动 GUI 或运行测试。

## 2026-11-01 OSXUnzip 修复后的 Release ZIP

- 构建前确认没有其他 Xcode 构建任务运行。
- Release 编译成功：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData -jobs 6 CODE_SIGNING_ALLOWED=NO build`。
- 使用 `ditto -c -k --sequesterRsrc --keepParent build/Release/OSXUtility.app build/Release/OSXUtility.zip` 打包。
- 产物：`build/Release/OSXUtility.app`（约 30 MiB）和 `build/Release/OSXUtility.zip`（约 8.9 MiB）；Bundle ID `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）。
- 主程序包含 `arm64` 与 `x86_64`；ZIP 完整性检查、应用 `Info.plist` 检查通过，包内包含 OSXUnzip 许可文件及新的解压目录错误文案。
- Xcode 提示 scheme 未声明 supported platforms，但 Release 构建退出码为 0。产物未签名、未公证；未启动 GUI 或运行真实归档解压。

## 2026-10-31 Release 构建与 ZIP 打包

- 构建前确认没有其他 Xcode 构建任务运行。
- Release 构建成功，命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 使用 `ditto -c -k --sequesterRsrc --keepParent build/Release/OSXUtility.app build/Release/OSXUtility.zip` 打包。
- 产物：`build/Release/OSXUtility.app`（26 MiB）和 `build/Release/OSXUtility.zip`（7.8 MiB）；Bundle ID `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）。
- 主程序包含 `arm64` 与 `x86_64`；Finder Sync 扩展、菜单栏 helper 与 Sparkle.framework 均包含在 App 包中；Info.plist 校验通过。
- Xcode 提示 scheme 未声明 supported platforms，但构建退出码为 0。产物未签名、未公证；未安装、启动 GUI 或运行测试。

## 2026-10-28 国际化版本 Release 构建

- 构建前确认没有其他 Xcode 构建任务运行。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- Release 构建成功，产物为 `build/Release/OSXUtility.app`（约 20 MiB）；主二进制包含 arm64 与 x86_64。
- App 包包含英语与简体中文 `Localizable.strings`（英语 70 项、简体中文 733 项），两种资源及 Info.plist 均通过 `plutil -lint`。
- 可执行文件包含 x86_64 与 arm64，Release App 约 20 MiB。
- 未签名、未公证、未安装到 `/Applications`，未启动 GUI 验证语言切换。

## 2026-10-28 Release 构建

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：Release 构建成功，退出码为 0；Xcode 提示 scheme 未声明 supported platforms。
- 产物：`build/Release/OSXUtility.app`，大小约 20 MiB；Bundle ID `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）；可执行文件包含 `arm64` 与 `x86_64`，嵌入的 `OSXUtilityMenuBarAgent.app` 存在。
- `Contents/Info.plist` 校验通过。本次未安装到 `/Applications`；构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-25 OSX 应用图标与 Release 构建

- AppIcon 主视图和备选预览的文字由 MPU 改为 OSX；保留蓝色渐变、白色字样和底部短横线，并重新生成 AppIcon.appiconset 中全部 10 张 PNG。
- Release 构建成功：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-release-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。Xcode 提示 scheme 未声明 supported platforms。
- 产物：`/tmp/OSXUtility-release-derivedData/Build/Products/Release/OSXUtility.app`。Bundle ID 为 `com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`），可执行文件包含 `arm64` 和 `x86_64`。
- 从 Release 产物提取 AppIcon.icns 并确认显示 OSX。构建未启用代码签名，未安装到 /Applications，未做公证或 GUI 启动验证。

## 2026-10-25 移除窗口全局同步按钮后的 Release 构建

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-release-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`
- 结果：构建成功，退出码为 0；产物位于 `/tmp/OSXUtility-release-derivedData/Build/Products/Release/OSXUtility.app`。Xcode 提示 scheme 未声明 supported platforms。
- Bundle ID：`com.yumore.OSXUtility`，版本：`0.9`（构建号 `1`）；可执行文件包含 `arm64` 与 `x86_64`。
- 本次只构建，没有替换 `/Applications/OSXUtility.app`；构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-25 Release 构建

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-release-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`
- 结果：构建成功，退出码为 0；产物位于 `/tmp/OSXUtility-release-derivedData/Build/Products/Release/OSXUtility.app`。Xcode 提示 scheme 未声明 supported platforms。
- Bundle ID：`com.yumore.OSXUtility`，版本：`0.9`（构建号 `1`）；可执行文件包含 `arm64` 与 `x86_64`。
- 本次只构建，没有替换 `/Applications/OSXUtility.app`；构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-24 本次 Release 构建（08:41 CST）

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：构建成功，退出码为 0；产物位于 `build/Release/OSXUtility.app`。Xcode 输出一条非致命提示：当前 scheme 未声明 supported platforms。
- Bundle ID：`com.yumore.OSXUtility`，版本：`1`；可执行文件包含 `arm64` 与 `x86_64`，`Info.plist` 校验通过。
- 本次只构建，没有替换 `/Applications/OSXUtility.app`；构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-24 再次构建 Release

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：构建成功，退出码为 0；产物位于 `build/Release/OSXUtility.app`。Xcode 输出一条非致命提示：当前 scheme 未声明 supported platforms。
- Bundle ID：`com.yumore.OSXUtility`；可执行文件包含 `arm64` 与 `x86_64`，`Info.plist` 校验通过。
- 本次只构建，没有替换 `/Applications/OSXUtility.app`；构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-24 构建与安装

- 启动前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：Release 构建成功，退出码为 0。Xcode 输出一条非致命提示：当前 scheme 未声明 supported platforms。
- 新构建的 `OSXUtility.app` 已移动到 `/Applications/OSXUtility.app`。替换前的版本保留在 `build/PreviousRelease/OSXUtility-installed-20261024-074726-79425.app`。
- Bundle ID：`com.yumore.OSXUtility`；可执行文件包含 `arm64` 与 `x86_64`。
- `Info.plist` 校验通过。构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-23 历史构建

- 清理 `build/` 下旧的 Debug/Release 产物及 DerivedData 缓存后执行全量 Release 构建。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：构建成功；产物为 `build/Release/OSXUtility.app`（约 14 MB）。
- Bundle ID：`com.yumore.OSXUtility`；可执行文件包含 `arm64` 与 `x86_64`。
- 构建未启用代码签名，未做公证或 GUI 启动验证。

## 2026-10-27 Release 构建

- 构建前未发现其他 Xcode 构建任务。
- 命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Release CODE_SIGNING_ALLOWED=NO -jobs 6 build`
- 结果：构建成功，退出码为 0；产物位于 `build/Release/OSXUtility.app`，大小约 19 MiB。Xcode 提示 scheme 未声明 supported platforms。
- Bundle ID：`com.yumore.OSXUtility`，版本 `0.9`（构建号 `1`）；可执行文件包含 `arm64` 与 `x86_64`，`Info.plist` 校验通过。
- 本次只构建，未替换 `/Applications/OSXUtility.app`；构建未启用代码签名，未做公证或 GUI 启动验证。
