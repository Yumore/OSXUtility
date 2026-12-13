# 全平台应用升级逻辑优化与 Android CleanAD 设备更新

更新日期：2026-12-13

## 需求与范围

梳理工程中的产品更新、第三方应用更新、系统包更新和 Android 设备应用更新入口；减少重复检查操作，同时保留各更新来源现有的下载、签名、授权和替换责任。新增功能仅更新用户明确选中的 ADB 设备上已安装的官方 Android CleanAD（`com.ahuamiao.adcleaner`）。不提供任意 APK 侧载、未安装应用的新装或 Android 应用商店目录。

## 升级业务边界

| 更新对象 | 现有责任方 | 本次处理 |
|---|---|---|
| macOS 第三方应用 | Sparkle 签名更新、Homebrew Cask、App Store/MAS | Applications 页新增“检查所有应用更新”入口，同时触发当前可用来源的检查；来源结果和安装方式仍分开呈现。单来源检查入口保留。 |
| Windows/Linux/macOS 包管理器 | Windows 包管理器更新队列；Linux/Unix apt、dnf、pacman、MacPorts、Homebrew 等来源专属路径 | 保留原有批量检查/升级与管理器执行器，不把不同管理器合并为通用安装器。 |
| OSXUtility 自身 | 产品自更新器及签名/替换流程 | 继续由产品 updater 管理；不并入第三方应用更新或 ADB 更新。 |
| Repo Store、Android 工具、定义库/安全数据 | 各自模块与来源 | 仍由所属功能管理；它们不是第三方桌面应用升级包。 |
| Android CleanAD | 官方 Android 发布清单与用户选定的 ADB 设备 | 新增从设备版本检查、官方包下载校验到指定设备安装和版本回读的闭环。 |

统一的是入口编排与状态反馈，不统一安装器。代码签名、自更新替换、包管理器提权和 Android Package Manager 的行为保持由各自 owner 执行。

## macOS 多来源检查

- Applications 页新增一个入口，并按本机可用来源并行启动 Sparkle、Homebrew Cask 和 App Store 检查。
- 每个来源继续写入自己的报告、活动记录与更新卡片；更新动作仍走原来的来源专属安装器。
- 本轮检查不适用的来源会清除旧报告，避免界面把上次结果误显示成本次结果。
- 原来的三个单来源检查入口仍可单独使用。

## Android CleanAD 更新流程

1. 用户选择可用 ADB 候选和一台处于 `device` 状态的设备；查询只检查这个 serial，不上传设备序列号。
2. 通过 `pm path` 确认设备已安装固定包名，并从 `dumpsys package` 读取当前版本。未安装、未授权或断连时停止，不会安装成新应用。
3. 请求固定 HTTPS 官方清单 `https://ahuamiao.com/sites/other/android-ad-cleaner-latest.json`，校验 schema、版本、Android ARM64 固定文件名、字节数、SHA-256 和固定的 Gitee/GitHub 版本地址。
4. 用户选择 Gitee 或 GitHub，并确认设备、当前版本和目标版本后，才开始下载。下载写入临时 APK，限制 256 MiB，拒绝不安全 HTTPS 跳转、大小不符或哈希不符的文件。
5. 安装前读取 APK 的二进制 `AndroidManifest.xml`，确认 package 与 `versionName` 均匹配目标。然后在同一设备会话锁内重新确认已安装状态和版本，拒绝并发变化及降级。
6. 通过 `adb -s <serial> install -r <apk>` 原位更新；Android Package Manager 负责签名兼容性校验。完成后重新读取版本，只有与清单目标相同才回报成功。

ADB 的 `-s` 用来指定设备；`install -r` 用于重装已有应用并保留数据，见 [Android Debug Bridge 官方文档](https://developer.android.com/tools/adb)。APK 的包名和版本号由桌面端在安装前预检；本实现不读取或自行验证 APK 签名证书，兼容签名仍由 Android 系统判定。

取消和下载失败不会发起安装。ADB 安装被取消或超时时，设备最终状态可能未知，界面要求重新检查设备版本后再重试。

## 变更位置

- `runtimes/app-unified/src/features/applications/applications_ui.rs`：增加 macOS 多来源检查入口。
- `runtimes/app-unified/src/main.rs`：复用单来源检查启动逻辑，并处理多来源报告与 Android 更新历史。
- `runtimes/app-core/src/features/android/android_app_update.rs`：固定 CleanAD 包标识。
- `runtimes/app-integration/Cargo.toml`、`Cargo.lock` 与 `runtimes/app-integration/src/features/android/`：加入 APK manifest 身份读取、官方清单下载校验、指定设备版本读取和 ADB 更新；通用 APK 安装原语限制在 crate 内，避免扩展成任意侧载 API。
- `runtimes/app-unified/src/features/android/android_device_panel.rs`：增加设备端检查、来源选择、确认、进度、取消和结果反馈。
- `runtimes/app-unified/src/features/platform/language.rs`：新增当前设备更新文案，同时保留旧 `app-ui` 迁移基线检查文案。

## 验证与限制

- 对本次 Rust 文件运行了定向 `rustfmt`。
- 未运行 Cargo 编译、测试、APK 打包、ADB 安装或真实设备 UI；本机静态格式结果不能证明跨平台编译、APK 解析运行或设备安装行为。
- Android 当前仅支持官方 ARM64 CleanAD，设备需要开启并授权 ADB；Android Package Manager 可能因签名不兼容拒绝安装。
- Windows/Linux、各包管理器以及 OSXUtility 自更新未更换各自安装器；本次保留其来源职责，并新增 macOS 检查编排和 Android 指定设备更新。
