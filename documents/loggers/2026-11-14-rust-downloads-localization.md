# Rust Downloads 页面三语迁移记录（2026-11-14）

## 改动

- 将统一 Rust Downloads 页面接入持久化语言偏好，覆盖引擎说明、下载目录、启动/刷新、链接与 torrent 输入、任务状态、进度操作和移除确认。
- 完成/失败通知和动态成功反馈跟随简体中文、繁体中文或英语；翻译应用生成的常见校验/状态错误前缀。
- 下载名称、来源链接、目标路径、aria2 原始错误内容及系统底层错误详情保留原文。
- 更新既有国际化需求文档，补充繁体中文与跨平台系统语言跟随要求。

## 验证

- `rustfmt --check`、`git diff --check`、Downloads 页面与通知 82 个引用键的三语和唯一性审计通过。
- 锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；既有 Android recovery helper dead-code 警告与 `block 0.1.6` future-incompatibility 提示仍在。
- 未运行测试、启动 GUI、启动 aria2 或执行真实下载；不据此宣称通知或下载器运行时行为已验证。

## 后续

- 全工程仍有大量 Swift 与平台脚本源文件，需继续逐功能核对 Rust 对应实现及尚未迁移的界面文案；保留旧入口，直到功能等价得到验证。
