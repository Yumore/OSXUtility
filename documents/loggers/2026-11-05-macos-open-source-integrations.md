# macOS 开源功能接入记录（2026-11-05）

## 模块复核

- 杀毒：沿用 OSXClam 的 ClamAV 扫描与 TwinClams 社区库，以及 BeagleX 中已集成的 Machunt 检查；没有新增导航入口或另装第二套杀毒流程。
- 清理：沿用 OSXClear 的本机缓存规则和 Mole dry-run 结果。Mole 缺失时的用户主动安装从未固定的 `main` 改为官方 `V1.69.0`（commit `5e44e5a7755cbce2e0d9c782ccbf6a5ddb624235`），安装调用传入明确版本参数；扫描前读取并记录本机 Mole 版本。仍只调用 `mo clean --dry-run`。
- 压缩/解压：在既有 OSXUnzip 页面增加 ZIP、TAR.GZ 创建操作，继续复用 MacZipCore；原有 MacZipCore、LiteZipCore 解压逻辑保持，未复制 iLab-zip 应用或 7zz 二进制。
- App Store：沿用 Applications 通过 mas CLI 执行应用操作和 Apple iTunes Search API 查询元数据的既有流程。

## 压缩实现

- 从系统文件选择器多选文件或文件夹，再用保存面板确定输出位置；没有增加新的侧栏或顶层入口。
- 对输入路径去重，已选目录覆盖的子路径不再重复加入归档；文件系统检查、压缩和进度回报在后台执行。
- TAR.GZ 校验所有输入与输出目录一致，防止系统 tar 的相对路径处理打包失败；MacZipCore 对已有文件名自动选择不冲突的结果名。
- 保持输入和输出安全作用域在任务期间有效；压缩结束后检查文件存在并提供 Finder 定位。
- 新增进度适配器，复用共享 `PortsManager.withOperationLog` 操作记录；相关 UI 文案已翻译到工程支持的 10 种语言。

## 来源与许可

- Mole CLI：GPL-3.0，运行时按用户请求作为独立命令安装，不随应用打包；安装脚本和源代码均固定到 V1.69.0 对应提交。
- MacZipCore：MIT，revision `f41d40b9dbfa86e4fd2ab25e4418a89ee49abb8f`；LiteZipCore：MIT，revision `ea3ad1242a6ab44e1099aca0520b84383dc3c4e8`。
- mas：MIT，外部用户安装工具，版本由 Homebrew/MacPorts 管理，未复制其源代码或分发其二进制。
- Machunt MIT、TwinClams BSD-2-Clause 及其许可文件已在既有第三方声明中保留；ClamAV 扫描器同样由用户单独安装。

## 审查与验证

- 独立复核五类功能仍映射到 OSXClam、OSXClear、OSXUnzip 和 Applications 既有入口；侧栏和导航未增加条目。压缩边界覆盖重复/嵌套输入、TAR.GZ 输入输出目录、输出写回源目录、唯一文件名及任务期间的安全作用域。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-github-macos-integrations-derived CODE_SIGNING_ALLOWED=NO -jobs 6 build`：退出码 0。
- `plutil -lint` 检查 Xcode 工程和 10 种语言资源通过；压缩 UI/error keys 在所有语言中齐全；`git diff --check` 通过。
- 未运行测试、真实归档压缩/解压、杀毒扫描、Mole dry-run 或 App Store 操作，也未在设备上检查 UI。编译仅确认 Swift/Xcode 工程构建，不证明外部工具、文件选择器授权或运行时业务行为。
