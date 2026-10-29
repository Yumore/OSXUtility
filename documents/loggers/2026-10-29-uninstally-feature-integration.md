# Uninstally 能力集成日志（2026-10-29）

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
