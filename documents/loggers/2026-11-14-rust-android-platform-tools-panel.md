# Android Platform-Tools 安装面板迁移记录（2026-11-14）

## 改动

- 在统一 Android Material 页增加 Windows 专用的 Google Platform-Tools 本机安装入口；macOS/Linux 在编译期隐藏这段 Windows 二进制流程。
- 复用现有固定版本安装器，展示固定版本、Google 官方下载地址和许可证链接；每次安装都需要明确勾选确认。
- 下载、ZIP 与文件 SHA-256、解压条目和安装后 ADB 版本校验均由现有安装器执行，并使用任务取消令牌；只写入应用本地运行目录，不安装 USB 驱动、不连接或操作手机。页面离开会请求取消，安装完成后仅在页面仍可见时自动扫描 ADB。
- 安装只记录泛化的 Automation 成功/失败摘要，不记录本机路径或下载来源错误文本；完成后清除确认勾选。
- 新增简体中文、繁体中文、英语的标题、版本/许可证、确认、进度和错误文案。

## 验证

- 定向 `rustfmt --check`、`git diff --check`、13 个 UI/error 引用键三语审计通过；锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过。保留既有 Android recovery helper dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、GUI、实际下载、Windows 目标编译或安装操作。

## 限制

- 本机没有 Windows Rust 目标；Windows 专用面板、路由和固定二进制安装行为未编译或运行。
- 设备 USB 扫描、品牌说明和签名校验驱动安装入口仍留在旧 `app-ui`；整体 Android 与全工程迁移仍在进行。
