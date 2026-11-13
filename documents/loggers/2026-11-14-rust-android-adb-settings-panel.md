# Android 手动 ADB 配置统一 UI 迁移记录（2026-11-14）

## 改动

- 在统一 Android Material 页增加手动 ADB 文件/文件夹选择、后台版本验证、保存和恢复自动查找入口。只有 `adb version` 校验成功才保存；验证失败保留旧配置，清除配置后自动重扫候选。
- Windows 继续复用 `WindowsAndroidAdbSettingsStore` 和原有 LocalAppData 路径。macOS 使用 `~/Library/Application Support/OSXUtility/Android/adb-settings.json`；Linux 使用 XDG 配置目录或 `~/.config/OSXUtility/Android/adb-settings.json`。
- macOS/Linux 本机设置 JSON 使用严格 schema 与 64 KiB 上限，先写唯一临时文件再原子替换；配置目录限制为 0700、文件为 0600，并检查路径祖先符号链接。手动 ADB 路径不进入操作历史或日志。
- 页面沿用 egui + Material 外壳、系统/白天/黑夜主题和简体中文/繁体中文/英语；验证任务遵循页面离开取消和 Android 设备操作互斥。

## 验证

- 定向 rustfmt、差异空白检查和 20 个 ADB 设置引用键的三语审计通过。
- 锁定离线 `cargo check --jobs 6 -p app-unified` 在 macOS 通过；保留既有 Android recovery 辅助 dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、GUI、ADB 命令、Windows/Linux 目标构建或 release 打包。

## 限制

- Windows 继续使用既有设置存储适配器，但本机没有 Windows Rust 目标，未验证该 cfg 路由的本轮编译。
- 真实 ADB 可执行文件、GUI 操作及 Windows/Linux 文件权限和路径行为未在相应设备上运行验证。旧 app-ui Android 页面继续保留，整体迁移仍在进行。
