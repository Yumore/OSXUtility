# OSXUnzip 压缩包工作区集成记录（2026-11-01）

## 实施

- 在 `NavigationItem` 和 `ContentView` 加入 OSXUnzip 侧边栏入口、文件导入页及归档打开 URL 路由。
- 增加 MacZipCore、LiteZipCore 固定 revision Swift Package 依赖；ZIP/JAR/TAR 常见格式走 MacZipCore，扩展格式走 LiteZipCore。
- `.aar` 通过 LiteZipCore 的 Apple Archive 系统 API 解压，不依赖 7zz。
- LiteZip 路由与 MacZip ZIP/JAR 路由设置 100 GB 展开大小限制，并使用唯一输出目录；MacZip TAR/GZIP fallback 由系统 tar/gzip 处理，不做相同的总展开量预检。
- Info.plist 声明支持的归档 UTI；默认解压工具按钮逐类调用 macOS Launch Services 用户确认接口。ISO 仅作为 Alternate handler，不替换系统磁盘映像默认应用。
- 更新 README、ThirdPartyNotices 和应用内许可资源。

## 上游核对

- `wzlstudy/MacZip`：revision `f41d40b9dbfa86e4fd2ab25e4418a89ee49abb8f`，MIT；Package.swift 暴露 `MacZipCore` library。
- `gentpan/LiteZip`：revision `ea3ad1242a6ab44e1099aca0520b84383dc3c4e8`，MIT；Package.swift 暴露 `LiteZipCore` library。
- `kadevin/ilab-zip`：revision `bbb3af4d1dfafc99d8e6ca256396ae6bd157b207`，LGPL-2.1；是应用工程，不是 Swift Package library，7zz 带 unRAR 限制。本次未复制 iLab-zip 源码或二进制；解压需要高级 CLI 的类型复用本机 `7zz`/`7z`。

## 验证

- Xcode Package 解析成功；`Package.resolved` 锁定 MacZip `f41d40b9dbfa86e4fd2ab25e4418a89ee49abb8f`、LiteZip `ea3ad1242a6ab44e1099aca0520b84383dc3c4e8` 与 Sparkle `2.10.1`。
- Release 编译成功，命令：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 产物：`build/DerivedData/Build/Products/Release/OSXUtility.app`；主程序为通用二进制，包含 `arm64` 与 `x86_64`。应用包内已包含 `OSXUnzip-Licenses.md`。此构建使用 `CODE_SIGNING_ALLOWED=NO`，未签名、未公证。
- `plutil -lint` 检查源码 Info.plist、Xcode 工程和构建产物 Info.plist 均通过；默认关联的 21 个 UTI 均在 Info.plist 声明，ISO 保持 Alternate；`git diff --check` 通过。
- Xcode 输出 scheme supported platforms 为空的非阻塞提示；该 macOS Release 构建完成且退出码为 0。
- 首次编译曾使用自定义相对 `CONFIGURATION_BUILD_DIR`，造成 SwiftPM 模块搜索路径不匹配；改用 Xcode 默认产品目录后编译通过。随后修复默认关联按钮重复触发状态，并再次完成 Release 编译。
- 未运行实际解压或 macOS 默认关联确认 UI；编译结果不代表已验证归档运行时或系统弹窗行为。
