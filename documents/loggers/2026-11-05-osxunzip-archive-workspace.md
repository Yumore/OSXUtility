# OSXUnzip 压缩包工作区集成记录（更新于 2026-11-14）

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

- Rust Material 归档页通过跨平台文件对话框选择归档并立即启动异步预览；压缩页可分次添加多个文件或多个目录，最多 256 个输入，去重已选择父目录覆盖的嵌套项，并拒绝符号链接、重复归档项和超过 100 GiB/100,000 项的输入。
- 压缩预览后可通过保存对话框选输出路径，自动补齐 ZIP/TAR.GZ 扩展名；更换输入和压缩格式会清除过期预览、结果和确认状态。预览或压缩运行期间锁定输入编辑，避免后台结果与显示路径不一致。开始压缩前重扫输入，输出目录必须仍是规范化的现存目录，输出使用 create_new，拒绝覆盖已存在目标。
- 解压预览可选择目标父目录，输出仍使用 archive basename 和无冲突编号；操作前重扫归档，复核输出父目录仍为规范化路径且目标仍不存在，再原子创建输出目录。
- 仍待迁移：macOS 默认处理程序注册；RAR 多卷、LRZIP、ZIPX 未支持算法/加密、Apple Archive 等原 Swift 支持格式。WIM/ESD 单卷多镜像预览与解压已迁入 Rust，取消文件对话框会保留原选择；手动路径输入仍可用。
- 定向 `rustfmt --check`、`git diff --check`、锁定离线 macOS `cargo check` 与 release 构建通过；v71 包的主程序和 helper 均为 x86_64，两个 Info.plist 与 deep strict 签名校验通过。
- 未实际打开文件选择器、执行归档操作或验收 GUI，Windows/Linux 目标未编译或运行。许可收集器报告的 46 个 Cargo 依赖许可文件缺失仍会使预览包仅供本机使用。

## Rust Archives 页面三语本地化（2026-11-14）

- 统一 egui + Material Archives 页面现跟随持久化语言偏好，覆盖解压/压缩标签、输入说明、预览摘要、确认、进度、取消和常见应用生成的结果/错误提示；简体中文、繁体中文和英语各有对应文案。
- 文件名、归档条目、用户路径及未识别的底层归档/系统错误详情保留来源文本；ZIP、TAR.GZ 等格式名仍使用技术标签。未改变预览校验、目标重扫、禁止覆盖、确认和取消流程。
- 70 个 Archives 文案引用键均在三种语言中唯一匹配定义；定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过。未运行测试、GUI、实际文件选择器或归档操作；Windows/Linux 目标未编译或运行。
- 全工程 Rust 迁移与剩余页面本地化仍在进行。

## Rust ZIPX 常见算法支持（2026-11-14）

- Unified Archives 页增加 `.zipx` 识别和安全预览/解压入口；`zip` 2.4.2 reader 启用 BZIP2、Deflate64、LZMA 和 Zstandard 解码。AES 加密及未启用/厂商专用算法明确不支持；单卷 ZIP 路径校验、重名拒绝、展开大小、取消和独占新目录行为继续沿用。
- macOS Rust package 注册 ZIPX UTI 和 Finder 文件打开扩展名；简中、繁中、英语说明列出支持的 ZIPX 条目算法。zip-rs 来源、版本和许可证不变且未修改上游源码；启用 codec 的依赖版本与许可证已列入 `LICENSES/ThirdPartyNotices.md`。
- 本次定向 `rustfmt --check`、锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified`、打包脚本 `bash -n` 与生成 plist 校验、6 个 ZIPX 相关键各含 3 个语言值和 `git diff --check` 均通过。未运行测试、ZIPX 样例、Finder/GUI 或 Windows/Linux 目标构建。

## Rust WIM/ESD 多镜像读取与解压（2026-11-14）

- Unified Archives 现通过纯 Rust `burnout-wim` 3.4.1 读取 `.wim`/`.esd`，支持 XPRESS、LZX、LZMS 资源解码；一个归档内的所有镜像分别放入 `Image-{序号}-{镜像名}` 目录，避免静默忽略其他镜像。macOS bundle 注册 WIM/ESD 文件类型和 Finder 打开扩展名。
- 解码前校验资源文件边界、压缩分块索引和分块尺寸；元数据解析前预扫描条目数、路径深度和累计路径长度，限制解析器内存放大。限制 64 个镜像、32 MiB lookup/chunk table、32 MiB 单镜像元数据、64 MiB 累计完整路径、100,000 个条目和 100 GiB 展开总量，并在流写入时检查取消与声明大小。拒绝多卷/跨卷资源、重解析点、命名备用数据流、重复/冲突目标路径、跨平台不安全路径；硬链接按内容分别写出。
- 新依赖 `burnout-wim` 与传递依赖 `burnout-core` 均为 MIT，来源 revision `9064f205f804e8c5e43bb8c73ad3740b0d059d3d`，许可证记录已加入第三方声明。归档页说明、错误提示和多镜像说明提供简中、繁中、英语。
- 锁定离线 macOS `cargo check --offline --jobs 6 -p app-unified` 通过；本次未运行测试、真实 WIM/ESD 样例、GUI/Finder 操作或 Windows/Linux 目标编译。全工程 Rust 迁移与其他归档格式差异仍在进行。

## 2026-11-13 Swift 主应用登录项设置迁入 Rust
- 统一 Monitoring 页现在通过 `SMAppService.mainAppService()` 显示主应用登录项状态，并支持注册、移除、审批跳转和手动刷新；此服务与菜单栏监控 helper 分开，所有状态读取和修改均在后台线程完成。
- Runtime class check 将旧版 macOS 显示为 API 不可用；对 `RequiresApproval` 状态提供系统设置入口。复核后增加刷新按钮，避免用户从系统设置返回时继续看到旧授权状态。
- `rustfmt` 定向格式化、`git diff --check` 与锁定离线 macOS `cargo check` 通过。未运行测试、真实登录项操作、打包 App/UI 或 Windows/Linux 验证。


## Rust Apple Archive 读取与解压（2026-11-14）

- `.aar` 已接入统一 Rust Archives 页。macOS 运行时动态加载系统 Apple Archive stream API；其他平台或系统库/符号不可用时显示三语提示。macOS bundle 将 `.aar` 路由到统一预览队列。
- 解析/解压采用有界分块流，不将归档或文件内容整体读入内存；复核预览计划、响应取消、限制条目、单条/累计路径、元数据和展开大小，拒绝链接、特殊条目及跨平台不安全路径。只写普通文件和目录。
- 系统 API 声明参考 [Apple Archive framework](https://developer.apple.com/documentation/applearchive) 与 [Apple Archive stream functions](https://developer.apple.com/documentation/applearchive/apple-archive-functions/)。运行时检测使用 `dlopen` / `dlsym`，可用能力以当前系统实际导出符号为准。
- 验证：锁定离线 macOS `cargo check --jobs 6`、定向 `rustfmt --check`、打包脚本 `bash -n`、两份内嵌 plist 解析及 `.aar` document type 检查、23 个三语键引用和 `git diff --check` 通过；运行时确认全部 15 个所需 dylib 符号可加载。未运行测试、真实 `.aar` 样例或 GUI/Finder，也未编译 Windows/Linux 目标。
