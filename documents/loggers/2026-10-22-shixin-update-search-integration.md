# 2026-10-22 Shixin 更新与搜索能力集成记录

## 完成内容

- Applications 现在扫描 `/Applications` 与 `~/Applications`，支持按名称、Bundle ID、MacPorts port 名和路径筛选。
- 增加手动多来源更新检查：MacPorts、HTTPS Sparkle Feed、App Store 收据和已安装 Homebrew Cask；App Store 地区可在偏好设置选择。
- MacPorts 与 Homebrew Cask 使用原有/对应包管理器升级；App Store 打开系统更新页；Sparkle 打开厂商 HTTPS 地址，手动完成安装。
- README 与需求文档已同步。Shixin 仓库未声明许可证，因此没有复制上游源文件。

## 复核与验证

- 复核本次修改的应用扫描、版本识别、来源映射、命令参数校验、临时日志权限、UI 过滤和 Xcode 项目文件注册；修正了发现的问题。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`：成功。
- 未运行测试。真实供应商网络结果和图形界面行为未在设备上验证。

## 未覆盖范围

- Sparkle Feed 的直接归档替换、备份与回滚未实现；更新页面会打开厂商 HTTPS 地址，避免未经完整签名验证就替换任意应用。
- App Store 公共版本查询可能不包含私有、未上架或当前地区不可见的应用。
