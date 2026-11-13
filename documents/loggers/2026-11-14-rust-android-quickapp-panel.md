# Android 快应用 Material 面板迁移记录（2026-11-14）

## 改动

- 将 `AndroidQuickAppServiceProvider` 接入统一 Android 设备页，支持服务状态读取、固定 `hap://app/x` 处理器识别、固定清单中的 `ACTIVITY_RESUMED` 使用计数、关闭预览、同设备备份恢复，以及 Windows 专属的旧版 `quickapp-setting.json` 导入。
- 快应用关闭和恢复操作要求确认预览；现有 provider 继续负责设备绑定、预期状态复核、执行前备份、设置写入与复读验证，以及关闭时对固定组件 `com.vivo.hybrid` 的 force-stop。
- 使用计数只在内存中显示；处理器识别只返回与固定清单比对的类别。原始系统查询输出不进入 UI、持久化记录或自动化历史。
- 所有面板工作复用已选 ADB 路径和授权设备校验，并与组件、通知渠道、备份及常亮恢复任务串行。设备切换或离页时取消并清除面板状态；执行结束后刷新同设备备份列表。
- 新增简体中文、繁体中文和英语文案，并更新 Android 上游功能映射表。

## 验证

- 定向 `rustfmt` 与 `git diff --check` 通过；47 个引用到的快应用文案/错误键全部各有一组三语翻译。`cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过，仅有既有恢复辅助 dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、GUI、Android 设备操作、Windows/Linux 目标编译或 release 打包。

## 限制

- Windows-only 旧版 JSON 文件导入受本机 macOS Rust 目标限制，未进行目标编译；真实 Android 设备和 OEM 行为未验证。
- 全仓 Rust 迁移仍在进行，旧 Windows Android UI 和其他未迁移功能继续保留。
