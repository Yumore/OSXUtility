# 2026-10-23 Sparkle appcast 解析崩溃修复记录

## 修改

- 根据 macOS 崩溃报告，将问题定位到 Sparkle appcast 的 `enclosure` 元素解析。
- 将 `currentItem` 的可选链读写改为局部可变副本，消除 Swift exclusivity violation。
- 重新生成 Release `.app`。

## 验证与复核

- Release `xcodebuild` 全量构建通过；Bundle ID 为 `com.yumore.OSXUtility`，产物包含 arm64 和 x86_64。
- 独立复核崩溃栈对应的解析回调及 `currentItem` 更新路径；未发现同类的重叠访问表达式。
- 未运行自动化测试或应用内更新流程交互复测。Release `.app` 当前未签名。
