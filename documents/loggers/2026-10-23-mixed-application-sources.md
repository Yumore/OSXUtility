# 2026-11-12 Applications 混合来源与安装迁移记录

## 修改内容

- 移除 Applications 的 MacPorts、Homebrew、Sparkle、App Store 来源筛选项，只保留全部应用和有更新筛选。
- 搜索统一匹配已扫描应用的名称、Bundle ID、MacPorts port 名和路径；列表和详情展示各来源状态。
- 更新检查改为并发查询 App Store 收据、Sparkle Feed 与 Homebrew Cask 公共目录，并与 MacPorts 已安装/待更新版本合并；按来源显示版本。更新操作优先选择可自动安装来源中版本最高者。
- 移除进入 MacPorts 页面时的全屏安装提示。缺少 MacPorts/Homebrew 时，在执行依赖该工具的安装/更新动作时才显示对应下载入口。
- README 已同步更新。

## 验证与复核

- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 未运行测试，未进行 GUI 实机检查。
- 独立复核范围：混合来源查询并发上限、按应用聚合与去重、版本排序、UI 来源展示、MacPorts/Homebrew 缺失时的操作提示。

## 2026-10-23 Repo Store 接入 Komi Store 搜索

- Repo Store 搜索改用 Komi Store 后端 `/v1/search`，传入关键词及 `platform=macos`，使用接口返回的仓库、版本和 Releases 页面信息。
- 过滤没有 macOS 安装包的仓库；保留本机应用与仓库名的安装状态匹配。
- 删除逐条请求 GitHub repository search 和 latest release 的逻辑，减少请求数并复用 Komi Store 的 macOS 应用筛选。
- 按仓库返回的 macOS 最新版本显示版本号；安装入口打开该仓库的 Releases 页面。

## 验证与复核

- 实时请求 Komi Store `/v1/search?q=firefox&platform=macos&limit=2`，确认返回项包含仓库全名、描述、星标数、Releases URL、最新版本和 `hasInstallersMacos`。
- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- `git diff --check` 与 Xcode 工程文件 `plutil -lint` 通过；未运行测试，未进行 GUI 实机检查。
- 独立复核范围：Komi Store DTO 字段、macOS 安装包过滤、版本及 Releases URL 映射、本机应用名匹配、移除 GitHub 逐条查询逻辑。

## 2026-10-23 Applications 列表操作按钮

- 移除 Applications 顶部的 Check Updates 按钮；进入页面时自动检查更新，15 分钟内的结果复用，刷新按钮同时刷新应用和更新状态。
- 列表和详情操作按状态显示：有更新的已安装软件显示 Uninstall 与 Upgrade；没有更新的已安装软件只显示 Uninstall；未安装软件只显示 Install。
- Upgrade 复用 MacPorts、Homebrew Cask、Sparkle 和 App Store 的现有更新执行逻辑；更新检查期间展示状态，并禁用冲突操作。
- 未运行测试；通过 Debug 构建检查编译，未进行 GUI 实机检查。
- 独立复核范围：更新可用性与按钮显示、MacPorts 搜索结果的更新关联、已安装状态刷新后的搜索结果重匹配、原有安装和卸载分支。

## 2026-10-23 Applications 双栏详情页

- Applications 改为可调节比例的左右两栏，初始宽度按左侧 1/4、右侧 3/4 设置；列表默认不选中应用，点击条目后右栏展示详情。
- 详情页标题前增加返回按钮；返回会清除选中项并恢复列表空详情面板。安装、卸载和升级按钮遵循列表的安装状态及更新状态规则。
- 详情页显示安装状态、更新状态、应用大小、开发者、来源、简介、版本、Bundle ID 和安装路径；应用大小在后台按需计算，各来源只显示其实际提供的元数据。
- 独立复核范围：默认选择状态、分栏初始尺寸与拖动布局、返回行为、远程及本机元数据回退、异步大小计算对主线程的影响。
- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`；未运行测试，未进行 GUI 实机检查。

## 2026-10-24 后台自动更新

- 更新检查完成后自动处理当前版本最高且可安全静默安装的更新；Sparkle 下载使用 URLSession 进度回调，应用行与详情只显示百分比。Homebrew/MacPorts 不提供可读取的下载字节进度，使用后台忙碌状态和控制台日志。
- Sparkle 只接受 HTTPS、带 `sparkle:edSignature` 的 ZIP/DMG；从现有应用读取 `SUPublicEDKey`，校验归档签名、Bundle ID、目标版本及代码签名团队。新应用先复制到原目录并校验，再替换旧应用；替换失败时恢复备份，应用目录扫描前还会修复中断替换遗留的隐藏备份。
- Homebrew Cask 调用 `brew upgrade --cask --greedy`，成功后通过 `brew --cache --cask` 精确定位并删除缓存包。MacPorts 仅在钥匙串已有管理员凭据时升级，并对目标 port 执行 `port clean --all`。
- 不自动更新运行中的应用；不可写的安装目录会失败并保留原版本。App Store 只提供公开版本信息，无法据此静默安装，仍需手动处理。
- 每个后台更新记录开始、下载/签名/解压/安装/清理阶段、完成或失败和耗时；失败时清除临时归档与解压目录。下载进度状态以整数百分比发布。
- Debug 编译通过：xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-auto-update-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build。仅有 Xcode scheme 平台元数据提示，无 Swift 编译警告。
- git diff --check 与 plutil -lint OSXUtility.xcodeproj/project.pbxproj 通过；未运行测试，未进行 GUI 实机或真实下载/签名安装验证。
- 独立复核范围：只接受 HTTPS 与 EdDSA 归档；核对安装包大小、Bundle ID、版本、代码签名与团队 ID；检查正在运行的应用和安装目录权限；替换失败时恢复旧应用，并核对 Homebrew 缓存路径范围与 MacPorts 清理范围。
- 未覆盖：App Store 无公开静默安装接口；未签名 Sparkle Feed、非 ZIP/DMG 归档、运行中的应用和不可写目录会跳过或失败并保留当前版本。Homebrew/MacPorts 安装百分比无法从其命令接口准确取得。

## 2026-10-24 手动 Sparkle 更新与控制台进度

- Applications 中点击 Sparkle 更新的 Upgrade 后，直接调用现有下载、签名验证和应用替换流程，不再跳转到厂商网页。
- 自动与手动 Sparkle 更新都把下载百分比写入应用控制台；日志缓冲仍按每秒合并刷新，并写入操作日志文件。
- 无签名归档或应用正在运行时拒绝自动替换并记录原因；更新成功后重新检查软件版本状态。
- MacPorts 与 Homebrew Cask 继续执行各自的升级命令；App Store 更新仍打开系统更新页面。
- 独立复核范围：Sparkle 手动按钮路由、自动/手动共用安装器、下载进度状态与控制台日志、安装前拒绝条件和安装后的更新状态刷新。
- `git diff --check` 通过；macOS Debug 编译通过（Xcode 提示 scheme 未声明 supported platforms）。未运行测试、真实签名归档下载或 GUI 实机更新。

## 2026-10-24 AppLite Homebrew Cask 搜索与安装

- Homebrew 搜索改为完整 Cask 目录的本地 SQLite FTS5 前缀搜索，并按 BM25 相关度排序；保留 12 小时目录缓存，网络失败时回退到过期缓存。更新匹配仍只采用具有 `.app` artifact 的 Cask。
- 安装优先使用 `/opt/homebrew` 或 `/usr/local` 的现有 brew；两者都不存在时，仅在用户点击 Install 后下载 Homebrew `main` tarball，暂存、解压、执行版本验证后再移动到 `~/Library/Application Support/OSXUtility/Homebrew`。
- 安装/卸载/升级通过带伪终端的进程 runner 实时收集 Homebrew 输出，识别下载百分比并送入既有日志文件和 1 秒控制台刷新缓冲。Caskroom 路径用于选择该 Cask 实际所属的 brew。内置 Homebrew 使用 Git 版本 shim；损坏目录包含已安装 Cask 时保留原目录并报错。
- 新增 Applite MIT 许可证与第三方声明；Homebrew 本体在用户触发安装时从官方源下载，未放入应用包。
- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-applite-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`。`git diff --check` 与 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- 未运行测试、未进行 GUI 实机操作，也未触发真实 Homebrew 下载或 Cask 安装。
- 独立复核范围：FTS 索引事务与错误回退、过期目录网络回退、完整目录对既有应用更新匹配的影响、系统/内置 Caskroom 路由、安装暂存验证与旧目录恢复、PTY 进程输出分帧及进度日志、安装后搜索结果状态刷新。
- 未覆盖：内置 Homebrew 下载的是滚动 `main` 分支，尚未在真实机器验证未来版本兼容；依赖 Git 仓库下载的特殊 Cask 不由内置 Git shim 支持；需要管理员交互的安装包类型未验证。

## 2026-10-25 Repo Store 安装包自动安装

- RepoStore Install 现在查询仓库最新 GitHub Release，筛选 HTTPS macOS 资产并按本机架构优先选择下载包。
- ZIP/TAR 在临时目录解压；唯一的 .app 用管理员授权复制到 /Applications 的临时目标后原子移动，拒绝覆盖同名应用。DMG 只读挂载后查找 .app 或 .pkg；PKG 通过系统 installer 安装。
- 下载、格式识别、解压、DMG 挂载/卸载、安装、清理和失败都会写入现有操作日志文件及应用控制台；下载进度异步回传，控制台仍按每秒节流刷新。成功或失败后清理临时工作目录。
- 未运行测试；macOS Debug 编译通过：\`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-package-install-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build\`。Xcode 仅提示 scheme 未声明 supported platforms；\`git diff --check\` 与 \`plutil -lint OSXUtility.xcodeproj/project.pbxproj\` 通过。
- 未进行真实 GitHub 下载、管理员安装或 GUI 实机验证。
- 独立复核范围：仓库标识和下载 URL 校验、Release 资产过滤与架构优先级、归档载荷唯一性、临时目录和下载大小限制、特权命令 shell 引号、DMG 卸载成功/失败路径、已存在应用保护、失败清理及安装期间冲突操作阻止。
- 未覆盖：当前支持 ZIP/TAR 压缩包、DMG 和 PKG；7z/RAR 等格式不支持。Release 资产没有清晰 macOS 线索时会按兼容架构和格式评分选择，真实仓库资产命名仍需运行验证。

## 2026-10-25 MAS App Store 应用源管理

- App Store 搜索继续使用 iTunes Search API，以保留 Preferences 中配置的商店地区；结果携带 ADAM ID 和价格信息，并仅将带 App Store 收据且 Bundle ID 相同的本机应用识别为该来源已安装。
- App Store 安装、升级和卸载改为通过已安装的 `mas` CLI 执行；免费应用使用 `mas get`，付费或价格未知的应用使用 `mas install`（仅安装当前 Apple Account 已领取/购买的应用），升级和卸载调用对应 ADAM ID 或 Bundle ID 命令。
- MAS 命令解析、安装/升级/卸载均走现有异步管理员授权流程；每个操作写入开始、命令、输出、完成/失败和耗时日志，保持 1 秒控制台缓冲。成功后重新扫描应用并刷新版本状态。
- 找不到 `mas` 时显示 Homebrew/MacPorts 安装指引；App Store 更新保持手动操作，不加入后台自动更新。`mas` 依赖已登录的 App Store Apple Account 与 Spotlight 对应用的索引。
- macOS Debug 编译通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-mas-integration-derivedData -jobs 4 CODE_SIGNING_ALLOWED=NO build`；仅有 Xcode scheme 未声明 supported platforms 提示。`git diff --check` 与 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- 未运行测试、未执行真实 `mas` 下载/安装/升级/卸载，也未进行 GUI 实机验证。
- 独立复核范围：来源结果与 App Store 收据匹配、ADAM ID 和 Bundle ID 校验及 shell 引号、免费/付费命令选择、管理员操作互斥、成功后的列表/版本刷新、缺少 CLI 与命令失败日志。
- 未覆盖：MAS 真实 Apple Account 验证、管理员授权交互、Spotlight 未索引场景和 App Store 实际下载/升级进度；命令进行中以应用现有忙碌状态提示，不提供 MAS 百分比下载进度。

## 2026-10-31 Repo Store 安装格式与源文件清理

- 保持现有 Repo Store 安装入口，ZIP/TAR 解包后继续处理唯一的 `.app`、DMG 或 PKG/MPKG；DMG 只读挂载，`.app` 复制到 `/Applications`，PKG/MPKG 通过 macOS `installer` 命令执行。
- TAR 识别新增 `.tar.lzma`、`.tlz`、`.tar.Z`、`.taz`、`.tbz` 后缀，继续由系统 `tar` 自动解压；保留已支持的 ZIP、gzip、bzip2、xz、TAR、DMG 和 PKG。
- 安装成功后清理本次 GitHub 下载源文件和整个临时工作区。清理失败时返回明确的“应用已安装、源文件清理失败”提示；调用方仍刷新已安装应用列表，避免误把成功安装显示为失败。
- 安装流程异常时继续尽力清理临时工作区。用户原始下载目录不参与清理。
- 未引入外部解压器；7z、RAR 和任意自解压程序仍不支持自动解包/执行。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-repo-install-compat-derivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build` 通过；Xcode 有一条非阻断的 scheme supported-platforms 目标提示。`swiftc -frontend -parse`、`plutil -lint OSXUtility.xcodeproj/project.pbxproj` 和 `git diff --check` 通过。
- 未运行测试或 Release 构建，未进行真实 GitHub 包下载、管理员授权安装、DMG 挂载或 UI 实机验证。
- 独立复核覆盖归档载荷递归识别、PKG/MPKG 命令分派、DMG 挂载/卸载、管理员命令路径引用、下载源限定在私有临时工作区，以及安装成功后清理失败仍刷新应用列表。7z、RAR 和任意自解压程序仍不支持。

## 2026-11-12 Rust Sparkle 签名更新安装

- Rust 应用清单读取 `SUPublicEDKey`；appcast 更新记录保留 HTTPS ZIP/DMG 地址、EdDSA 签名、归档长度和 appcast build version。
- 新增 Rust 更新安装器：下载上限 1.5 GB、HTTPS-only 重定向、5 分钟超时；Ed25519 校验整个归档；ZIP 检查条目数量、解压总量、路径和符号链接边界，再由系统 `ditto` 解压/复制以保留 macOS bundle 元数据；DMG 只读挂载并在各路径尝试卸载。
- 安装前核验 Bundle ID、公钥、版本和运行状态；暂存目录创建在目标应用同一文件系统，校验代码签名与可比较的 Team ID 后原子替换。失败时恢复隐藏备份；启动时扫描 `/Applications` 与 `~/Applications`，对最多 6 个中断备份进行恢复或清理。
- Material 更新卡片提供签名更新安装入口、下载进度/阶段状态和错误消息；更新检查、恢复、应用包管理、清理及安全操作期间互斥。没有可验证签名归档时保留厂商网页入口。
- 新增 `ed25519-dalek` 3.0.0（BSD-3-Clause），上游版本、仓库和许可证文本记录在第三方声明中；Rust release 许可证收集器会同时收集其传递依赖的许可文件。
- `rustfmt` 针对修改的 Rust 源文件通过；`cargo check --locked --offline -p app-unified -j 6` 通过，仅报告既有 `block v0.1.6` future-incompatibility 提示。
- 未运行测试，未进行真实 appcast/归档下载、EdDSA 设备验证、DMG 挂载、代码签名替换、故障注入或 GUI 实机验证。
- 独立复核覆盖签名与长度校验、HTTPS 重定向限制、ZIP 路径/符号链接防逃逸、DMG 卸载、同 Bundle ID/版本/Team 校验、运行中保护、原子替换、回滚、备份恢复和应用更新并发互斥。
