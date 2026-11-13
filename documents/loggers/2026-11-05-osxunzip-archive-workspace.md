# OSXUnzip 压缩包工作区集成记录（更新于 2026-11-13）

## 初次集成（2026-11-01）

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

## 创建压缩包（2026-11-05）

- 保留 OSXUnzip 现有侧栏入口，在工作区标题栏增加 ZIP/TAR.GZ 创建菜单；通过系统文件选择器选择多项输入，再用保存面板指定输出路径。
- ZIP/TAR.GZ 调用已锁定版本的 MacZipCore；归档任务和输入快照校验在后台执行，通过 `ArchiveProgressReporting` 更新界面进度。
- 输入去重并移除由已选父目录覆盖的嵌套路径；拒绝把归档输出写进待压缩目录；TAR.GZ 校验所有输入和输出在同一目录，避开上游系统 tar 对相对路径和工作目录的限制。
- 文件选择器授权在整个任务期间保持有效；MacZipCore 自动生成不冲突的唯一输出名，完成后确认结果文件存在并允许在 Finder 中定位。
- 第三方来源及许可在 `ThirdPartyNotices.md` 更新，README 与 10 种界面语言同步说明压缩流程。

### 本次验证（2026-11-05）

- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-github-macos-integrations-derived CODE_SIGNING_ALLOWED=NO -jobs 6 build`：退出码 0。
- `plutil -lint` 检查 Xcode 工程及 10 个 `Localizable.strings` 文件通过；归档新文案的 key 在 10 种语言中齐全；`git diff --check` 通过。
- 未运行自动化测试或真实压缩/解压任务，未打开 macOS 文件选择器、保存面板或在设备上检查 UI；编译通过不代表归档运行时、文件权限或 UI 交互已验证。

## Rust 统一入口文件选择器迁移（2026-11-13）

- Rust Material 归档页现可通过跨平台文件对话框选取要预览的归档，并立即启动后台预览；选取压缩输入支持单个文件或目录，后续沿用现有异步输入扫描、预览和进度流程。
- 取消文件对话框不改当前路径；归档预览及压缩输入仍可手动输入路径。选择新的压缩输入会清空旧预览、结果消息和确认状态，避免确认过期候选。
- 目前 Rust 压缩仍一次选择单个文件或目录并自动生成唯一输出路径；旧 Swift 页的多选输入、保存面板自选归档路径、归档解压目标文件夹选择，以及 macOS 默认处理程序注册仍未迁移。
- `rustfmt --edition 2021 --check` 针对归档 UI 文件通过，`git diff --check`、`cargo check --locked --offline -p app-unified -j 6` 和 `cargo build --release --locked --offline -p app-unified -j 6` 通过。v69 macOS `.app` 包的主程序和 helper 均为 x86_64；两个 Info.plist、deep strict 签名校验通过。
- 打包器提示 46 个 Cargo 依赖缺少 crate 级许可文件，v69 仅供本机预览，不可分发。未实际打开文件选择器、执行归档操作或检查 GUI；本次也未编译/运行 Windows 或 Linux 目标。
