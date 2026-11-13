# Android 通知渠道管理接入统一 Rust 页面

日期：2026-11-14

## 修改范围

- 将共享 Rust `AndroidNotificationChannelScanner` 从 Windows-only integration module/reexport 改为桌面跨平台可用。
- 在统一 Android Material 页添加通知渠道扫描和筛选、最多 512 项选择、关闭/启用预览及确认执行。
- 从当前设备已核验且含通知渠道记录的备份显示专用恢复入口；执行仍复用共享 provider 的设备绑定、页面身份、前置备份、单项开关和写后复核流程。
- 添加简中、繁中和英语界面文案，并在 ADB 候选/设备变更、离页、取消时清理或取消工作。

## 验证

- 定向 `rustfmt --edition 2021 --check` 通过。
- `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；仅报告现有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 警告。
- 静态审计确认面板引用的 36 个界面/错误 key 均存在简中、繁中和英语三条翻译。

## 未验证范围

- 未运行测试、GUI、真实 Android 设备扫描/写入或 release build。
- Windows/Linux target 未编译；macOS 检查只能证明本机目标代码可编译。
- 老 Windows Android 页面保留；其余备份类型、快应用和旧 runtime 退休仍需迁移。
- 渠道备份仅保存 enabled 状态，不恢复 importance；未知 OEM 页面仍由 provider 失败关闭。
