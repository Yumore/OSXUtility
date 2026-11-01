# 2026-10-23 Sparkle 更新源解析崩溃

## 症状

OSXUtility 在检查软件更新、解析 Sparkle appcast 的 enclosure 节点时发生 `SIGABRT`。系统崩溃报告的故障线程落在 `SparkleAppcastParser.parser(_:didStartElement:...)`。

## 根因

解析器用 `currentItem?.version = ... ?? currentItem?.version` 更新可选结构体属性。该表达式在右侧读取 `currentItem` 的同时，左侧通过可选链独占修改同一属性，触发 Swift 动态独占访问检查并终止进程。

## 修复

先将 `currentItem` 复制到局部可变值，更新下载地址、版本和短版本，再将完整条目写回 `currentItem`，避免同一表达式对存储属性重叠读写。

## 验证

- Release 构建通过，产物支持 arm64 和 x86_64，Bundle ID 为 `com.yumore.OSXUtility`。
- 未运行自动化测试，也未进行应用内更新流程交互复测。
