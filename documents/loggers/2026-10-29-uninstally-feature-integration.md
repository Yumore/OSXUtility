# Uninstally 能力集成与残留扫描扩展日志（2026-10-31）

## 参考与现状

- 检查 `gostonx/uninstally` 提交 `26ac1a0e967c0effac390122ef4f1ab8f61409a1`；上游许可证为 MIT，保留其十种语言目录及许可证声明。
- OSXUtility 原有应用扫描、应用残留项审阅与移入废纸篓、Homebrew Cask、OSXClear 入口、原生 SwiftUI、后台日志和本地数据处理保留并继续复用。

## 实施

- 将 OSXClear 卸载器拆为应用、Homebrew、残留扫描和最近卸载四个区域。
- 扩展应用卸载服务：可选审核残留项、批量卸载、按名称/大小/添加日期/开发者排序、应用集合、Trash 历史及安全恢复。
- 新增 Homebrew Formula 列表与卸载；Cask 卸载可选择 `--zap`。命令输出进入操作日志。
- 新增当前用户 Library 范围的孤儿文件候选扫描；候选需要人工选择，移动前复核路径、类型、修改时间、大小和应用是否重新安装。
- 新增 Finder Sync 扩展。右键只对标准 `/Applications` 与 `~/Applications` 内的 `.app` 显示入口；扩展通过 URL scheme 打开主应用，由主应用重新发现条目并走确认流程。
- 新增 Sparkle 2.10.1 updater、stable/beta/nightly 通道设置、自动检查设置和更新状态日志。安全配置 fail closed：`SUPublicEDKey` 无有效 EdDSA 公钥时 updater 不会初始化；发布地址指向本项目 GitHub Release `appcast.xml`。
- 集合与卸载记录仅保存在本机。卸载历史文件权限为 `0600`，目录为 `0700`。不添加分析、账户或遥测。
- 将应用本地化目录扩为英文、意大利文、西班牙文、法文、德文、葡萄牙文、日文、韩文、简体中文、繁体中文，并为本次新增界面增加翻译。
- 新增 `OSXUtilityFinderExtension` 独立 target，注册 `osxutility://uninstall` URL scheme。Finder 扩展须用户在系统设置中启用。

## 验证

- `plutil -lint` 检查工程、应用与扩展 Info.plist、扩展 entitlements 以及十种 `.strings` 资源通过。
- Xcode Debug 和 Release macOS 构建成功（均使用 `-jobs 6`）；Release 命令为 `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Release -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-uninstally-release-derivedData CONFIGURATION_BUILD_DIR=/tmp/OSXUtility-uninstally-release-products CODE_SIGNING_ALLOWED=NO -jobs 6 build`。Sparkle 2.10.1 SPM 依赖已解析并参与编译。
- Release `.app` 内确认包含 Sparkle.framework、Finder Sync `.appex` 与十种 `Localizable.strings`；主程序注册 `osxutility://uninstall`。构建使用 `CODE_SIGNING_ALLOWED=NO`，未验证 Finder 扩展在签名应用中的系统启用与运行。
- Release 编译有一条 `ApplicationsView.swift:783` unused-result 警告，位于已有应用卸载调用处；不影响构建，本次未改动该处。
- 未运行测试；未在设备上启用 Finder 扩展，也未执行真实卸载/恢复演练或签名更新发布验证。

## 尚需发布者配置

- 将自己的 Sparkle 公钥写入 Release 构建设置 `OSXUTILITY_SPARKLE_PUBLIC_ED_KEY`；私钥保存在发布密钥库/CI secret，不提交到 Git。
- 发布经过代码签名、EdDSA 签名的更新归档及 `appcast.xml` 到 `https://github.com/Yumore/OSXUtility/releases/latest/download/appcast.xml`。当前仓库未提供发布私钥或已签名 appcast，故此 Release 构建的自动更新设置显示为未配置并禁用更新检查。

## 残留扫描扩展（2026-10-30）

- 参考 `ura14h/AppList` README 中 MIT 许可的匹配范围，独立加入 Bundle ID、唯一应用名和代码签名信息中的 Team ID、App Group 匹配；没有复制上游代码。
- 已安装应用的残留列表现在检查精确 Bundle ID 路径、ByHost 偏好设置、Application Scripts、HTTPStorages、WebKit、Cookies、LaunchAgents 和应用/扩展签名声明的 Group Containers；应用名路径只在名称唯一且是单一路径组件时扫描。
- Team ID 匹配只在当前扫描到的应用中该 Team 唯一时作为低置信度候选显示；多个已安装应用声明同一 App Group 时不将共享目录归入单个应用。
- 不使用宽泛的厂商 Bundle ID 前缀来匹配应用数据，以免把同厂商其他应用的目录混入候选。
- 手动孤儿扫描新增 Application Scripts、HTTPStorages、Cookies、WebKit、LaunchAgents 和 Group Containers；同 Team 的已安装应用存在时隐藏其组目录候选。移入废纸篓前仍通过既有路径、文件类型、符号链接、修改时间、大小和当前安装身份复核，应用卸载流程也会在扫描确认及移动前再次检查 App Group 所有者。
- 新增说明已接入英语、意大利语、西班牙语、法语、德语、葡萄牙语、日语、韩语、简体中文和繁体中文。
- `plutil -lint` 检查工程及十种语言资源通过；`git diff --check` 通过。
- Debug macOS 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-leftover-scan-derivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。只报告编译结果，未运行测试。
- 构建保留一条既有警告：`ApplicationsView.swift:783` 的 `withOperationLog` 返回值未使用，超出本次改动范围。
- 独立审查覆盖签名身份匹配、共享 App Group 过滤、用户 Library 路径约束、符号链接与状态复核；未执行真实卸载演练或界面运行验证。

## Applications 卸载流程收敛（2026-10-31）

- 从 OSXClear 移除 App Uninstaller 分段；OSXClear 保留 Cleaner、Storage 和 Leftover Scanner。
- Applications 已安装软件行的普通应用卸载改为重新发现应用与残留候选，先逐项审阅并二次确认，再复用既有安全服务移入废纸篓、写入历史和操作日志。
- Finder 右键 URL 将主窗口切到 Applications，并复用同一审阅弹窗。Applications 列表承接批量选择与集合筛选/管理，集合继续按 Bundle ID 保存；Homebrew 包管理和最近卸载历史收进工具菜单。
- 删除 OSXClear 专用的重复卸载列表与分段容器；MacPorts、Homebrew Cask 与 App Store 继续按来源调用原卸载命令。
- 十种语言资源增加审阅与菜单文本；更新 README 以及 Applications、OSXClear 需求记录。
- 工程文件与十种 `.strings` 均通过 `plutil -lint`，`git diff --check` 通过。Release macOS 构建通过；未运行测试或真实 Finder/GUI 卸载演练。产物未启用代码签名或公证。
- 独立复核覆盖 OSXClear 分段穷尽性、Applications/ Finder 路由、来源卸载分支、残留审阅及服务侧再校验；未验证 Homebrew、MAS、Finder 扩展及实际废纸篓行为。

## Leftover Scanner 接入 AppCleaner 审阅与包管理器（2026-10-31）

- 保留原有 Leftover Scanner 入口，在同一页面新增普通应用、Homebrew Cask/Formula、MacPorts Port 和孤儿文件分区，没有新增侧边栏或 OSXClear 导航项。
- 普通应用复用已安装应用残留扫描和 `ApplicationUninstallReviewSheet`；Homebrew/MacPorts 应用按来源从普通应用区过滤，包由其所属管理器命令卸载。
- 新增 MacPorts 安装清单的轻量刷新方法，扫描时只读取已安装 Port，不触发过时包检查或应用重复扫描。
- 更新 README、需求说明与操作日志；补齐十种语言的新增界面文本。参考 AppCleaner 的先审阅后移除流程，没有复制其代码。
- 兼容边界：只列出 Homebrew 和 MacPorts 登记的包。应用外独立执行的任意命令、自解压 shell 安装程序没有通用文件清单，不能据此承诺自动卸载；仍由现有用户 Library 孤儿扫描提供审阅候选。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/OSXUtility-leftover-scanner-derivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build` 通过；Xcode 有一条非阻断的 `Supported platforms for the buildables in the scheme is empty` 目标提示。`swiftc -frontend -parse` 对扫描视图、卸载服务和 PortsManager 通过；工程与十种 `.strings` 经 `plutil -lint` 通过，`git diff --check` 及字符串键重复检查通过。
- 未运行测试、未构建 Release、未在运行中的应用中验证界面，也未执行 Homebrew/MacPorts 实际卸载。Homebrew Cask 与 `.app` 的关联依赖 Cask 元数据；元数据不可用时只记录日志，无法确认的应用来源仍是残留风险。
- 独立复核确认普通应用继续走现有重新发现、残留审阅、确认及 Trash 服务；包卸载只调用对应管理器；孤儿路径仍通过原有 Library 包含关系、文件类型、时间、大小和安装身份复核。没有发现需要修正的本任务范围内安全回归。
