# Android USB 只读扫描面板迁移记录（2026-11-14）

## 改动

- 在统一 Android Material 页新增 Windows 专用 USB PnP 扫描区；macOS/Linux 展示平台能力说明，Windows 分支由 `cfg(windows)` 控制。
- 扫描通过后台任务调用现有 `WindowsAndroidUsbDevices`，并在每个有界 PnP 项间检查取消令牌；页面显示厂商、Windows 健康状态和 ADB 接口检测结果，并提供嵌入式清单中的官方信息/驱动链接及华为、荣耀、Samsung 等连接提示。
- 界面不显示实例 ID、硬件 ID或原始 PnP 设备名；provider 错误被替换为本地化通用错误。扫描结果仅在当前页面内存保留，离页后清空；Automation 仅写通用成功/失败摘要。
- 每页最多显示 128 项；超过上限时显示提示。USB 扫描与 Android 设备/Platform-Tools 操作互斥。
- Google USB 驱动包预检和签名后安装仍未迁移，本面板不下载驱动或调用 PnPUtil。

## 验证

- 定向格式检查、差异空白检查、24 个 UI/error 引用键三语审计和锁定离线 macOS `cargo check` 通过；编译仅覆盖当前 macOS cfg。
- 未运行测试、GUI、Windows PnP 扫描、Windows 目标编译或设备/驱动操作。

## 限制

- 本机没有 Windows Rust 目标，Windows PnP provider 和面板未目标编译。取消检查位于 PnP 项之间；单次同步 Windows API 调用返回前无法中断。
- 全工程与 Android 上游工作流迁移仍在进行。
