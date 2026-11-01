# OSXClam 界面与开源病毒库记录（2026-10-24）

## 实现

- 移除 OSXClam 页面顶部的“Security Scan / ClamAV”分区切换，改为单页展示 ClamAV 管理与本机安全检查。
- 将 ClamAV 状态、病毒库更新、文件/文件夹扫描及安装引导合并到 Statistics 卡片。
- 精简扫描结果区域，并展示检测数量；保留控制台执行日志、定时安全扫描、发现项审阅和隔离操作。
- 增加 TwinClams 开源社区签名库更新；签名文件先暂存并由 ClamAV 检查，成功后替换当前版本。
- 扫描参数同时加载 FreshClam 官方数据库目录和已验证的 TwinClams 社区数据库目录；两类库的就绪与更新时间分开展示。
- 在 `ThirdPartyNotices.md` 和 `LICENSES/` 记录 TwinClams BSD 2-Clause 许可。

## TwinClams 逻辑签名校验修复（2026-10-24）

- 去掉 `.ldb` 每条规则必须包含 `;Engine:` 的过严校验，改为检查签名名称、逻辑表达式和子签名字段。
- ClamAV 仍会在暂存目录执行最终数据库校验；只有通过后才启用新版本，因此无效数据库不会替换活动版本。
- 修复依据：[ClamAV 官方逻辑签名格式](https://docs.clamav.net/manual/Signatures/LogicalSignatures.html)允许目标描述块使用不同属性组合，格式由 `SignatureName;TargetDescriptionBlock;LogicalExpression;Subsig...` 构成。
- `git diff --check` 通过；本次未运行测试、真实下载或 GUI 实机检查。

## 审查与验证

- 审查 `ClamAVCommunityDatabaseManager.swift`、`ClamAVManager.swift`、`ClamAVView.swift` 和 Xcode 项目引用；确认下载校验失败不会覆盖现有社区库，扫描参数会显式传入官方和社区数据库目录，并保留两代旧库供并发扫描完成。
- `git diff --check` 与 `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- 2026-10-24 Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Debug CODE_SIGNING_ALLOWED=NO -jobs 4 build`（此前 UI 与开源病毒库实现的核验）。
- 未运行自动化测试、真实病毒库下载或 GUI 实机检查。
- 开源签名源和 ClamAV 自定义数据库目录加载方式参考 [TwinClams](https://github.com/splunk/twinclams) 及 [ClamAV 官方签名文档](https://docs.clamav.net/manual/Signatures.html)。
