# TwinClams 逻辑签名误判修复（2026-10-24）

## 问题

OSXClam 更新病毒库时报告 `twinclams.ldb has an unexpected signature format`，导致 TwinClams 社区病毒库无法启用。

## 原因

下载后的 `.ldb` 预校验要求每条规则都包含 `;Engine:`。ClamAV 逻辑签名的目标描述块可以省略 `Engine` 属性；合法规则因此会在 ClamAV 引擎验证暂存数据库之前被应用自己的校验拒绝。

## 修复

- 将 `.ldb` 预校验改为检查逻辑签名的字段结构：签名名称、逻辑表达式及至少一个子签名。
- 不再把 `Engine` 属性作为必填项；完整兼容性与数据库有效性仍由 ClamAV 对暂存目录进行最终验证。
- 校验失败时原有活动病毒库保持不变，暂存目录仍会清理。

## 核验范围

- 已对照 [ClamAV 官方逻辑签名格式说明](https://docs.clamav.net/manual/Signatures/LogicalSignatures.html)：`.ldb` 由签名名称、目标描述块、逻辑表达式和子签名构成；`Engine` 是目标描述块中的属性，不是独立必填字段。
- 未运行自动化测试、真实病毒库更新或 GUI 实机检查。
