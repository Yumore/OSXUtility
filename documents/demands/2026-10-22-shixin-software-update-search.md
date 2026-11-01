# 2026-10-22 Shixin 软件更新与搜索能力迁移

## 需求

参考 [Shixin](https://github.com/1m01m0/shixin) 的本机应用搜索和更新源检查能力，将应用名称、Bundle ID 搜索，以及多来源版本检查接入 OSXUtility 现有的 Applications 页面。

## 实现

- 应用目录扫描 `/Applications` 和 `~/Applications`，读取应用名称、Bundle ID、显示版本、构建版本、Sparkle Feed 地址、App Store 收据和 MacPorts 归属。
- 搜索支持应用名称、Bundle ID、MacPorts port 名和应用路径；更新来源菜单支持 MacPorts、Sparkle、Homebrew Cask 和 App Store。
- 用户手动点击“Check Updates”后并发查询 Sparkle Feed 与 App Store；存在 Homebrew Cask 安装目录时，读取 Homebrew Cask 公共目录并缓存 12 小时。
- MacPorts 和已安装 Homebrew Cask 可直接调用其包管理器升级；App Store 结果打开系统更新页；Sparkle 结果打开厂商提供的 HTTPS 页面，用户按厂商方式完成下载和安装。
- 偏好设置新增 App Store 地区选择，默认使用美国目录。
- 应用更新检查不会自动上传应用清单；仅访问应用自己的 Sparkle Feed、Homebrew 公共 Cask 目录，并向所选地区的 Apple 查询带 App Store 收据应用的 Bundle ID。

## 边界

- Sparkle 更新源只做安全的 HTTPS 查询与版本比较，不会自动替换任意应用包；下载和安装仍由应用厂商或其 Sparkle 更新器完成。
- App Store 版本以所选国家/地区的公开目录为准，私有、未上架或该地区未返回的应用会显示查询失败/待确认，不会被误判为最新版。
- Homebrew 更新只对本机常见 Homebrew Caskroom 中已安装的 token 执行 `brew upgrade --cask`，不会因同名匹配而将其他来源安装的应用接管。
- Shixin 仓库未声明项目许可证，本次依照公开功能说明独立实现，没有复制其源文件。

## 验证

- Debug `xcodebuild` 构建通过；未运行测试。
- 未覆盖真实 App Store、Sparkle、Homebrew 网络响应及 GUI 交互，仍需在安装有对应来源应用的 macOS 设备上做实机确认。
