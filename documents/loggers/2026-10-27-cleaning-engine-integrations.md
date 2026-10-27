# 2026-10-27 清理与应用管理引擎接入记录

## 实现范围

- 在 `OSXClearRuleCatalog` 中按 Adieu、MacAegis、AIMacCleaner 的公开功能归类缓存、浏览器、开发工具、包管理器和日志候选；每条结果保留分类、模块来源、规则 ID、说明和最高风险级别。
- 扩展路径通配符展开以支持 Firefox profile 下精确定位 `cache2`，不把整个 Firefox profile 作为缓存候选。
- OSXClear 合并 Cache 和 Mole 结果时合并来源/分类/规则 ID，并取较高风险；Mole 单独发现的结果保留手动审阅风险。
- Applications 卸载器只按 Bundle ID 关联已知 Library 残留，移除应用名称猜测；每个残留显示路径、原因和风险，可逐项选择。卸载前复核路径、类型、大小和修改时间。
- 新增孤儿容器独立服务，根据容器 metadata 标识与标准应用目录进行本地比对。候选显示为手动审阅；执行前再次检查 metadata、目录快照、Bundle ID 和安装状态，再移入废纸篓。
- Applications 与 OSXClear 扫描、目录大小计算、元数据读取、卸载和废纸篓操作运行在 detached 后台任务；每项主操作经 `withOperationLog` 记录开始、结果、耗时，路径级结果进入控制台/日志文件。
- 对无法从常规应用目录确认的情况保持保守处理。应用源管理、Launch Items、大文件/重复项扫描和 OSXStats 监控继续使用现有模块。

## 许可与隐私边界

- 未复制或链接上游源码。Adieu 和 AIMacCleaner 标注 MIT；MacAegis README 与 LICENSE 的许可说明不一致，因此不复用其代码。MacAegis 未公开的 Privacy Vault 不接入。
- 不扫描 AI Agent 会话正文、提示词、聊天数据库、附件、凭据或 dotfile 配置；未加入远端 AI 分析。
- 应用支持目录、偏好设置、沙盒容器和孤儿容器均标为手动审阅；操作始终由用户选择并移到废纸篓，不直接永久删除。

## 验证与代码审查

- `plutil -lint OSXUtility.xcodeproj/project.pbxproj`：通过。
- `git diff --check`：通过。
- `xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -derivedDataPath /tmp/OSXUtility-cleaning-integration-derived CODE_SIGNING_ALLOWED=NO -jobs 6 build`：退出码 0。
- 未运行测试，也未在真实用户目录执行清理/卸载；未验证容器 metadata 在所有 macOS 版本和权限组合下的分布，也未做 UI 运行时检查。
- 独立审查覆盖 Bundle ID 归属、符号链接/路径边界、风险标注、移动前快照复核、旧 Applications 入口兼容性和部分失败后的刷新；没有发现阻塞编译的问题。
