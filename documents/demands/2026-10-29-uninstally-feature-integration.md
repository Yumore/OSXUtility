# Uninstally 能力集成需求（2026-10-29）

## 目标

将 Uninstally 的卸载工作流能力接入 OSXUtility 现有 Applications 与 OSXClear 模块，沿用现有应用目录、MacPorts/Homebrew Cask、后台操作日志和移入废纸篓机制，避免建立第二套应用扫描与安装引擎。

参考仓库：<https://github.com/gostonx/uninstally>，检查版本 `26ac1a0e967c0effac390122ef4f1ab8f61409a1`，许可证为 MIT。实现以本项目数据模型和安全规则为准。

## 能力映射

| 参考能力 | OSXUtility 集成位置 | 约束 |
| --- | --- | --- |
| 应用与残留项卸载 | OSXClear > App Uninstaller | 先展示匹配原因和路径，逐项选择后送入废纸篓；不静默永久删除 |
| Finder 右键卸载 | Finder Sync 扩展 | 将选中 `.app` 路径交给主程序，复用同一审阅/确认流程 |
| Homebrew Cask / Formulae | App Uninstaller 的 Homebrew 页 | 通过已发现的 Homebrew 可执行文件执行并记录完整输出 |
| 批量卸载 | App Uninstaller | 批量应用仍逐项校验，单项失败不掩盖其他结果 |
| 自定义集合 | App Uninstaller 应用页 | 集合与 Bundle ID 成员关系保存在本机 |
| 最近卸载与恢复 | App Uninstaller 历史页 | 仅恢复本应用记录且仍在废纸篓中的项目；目标路径被占用时拒绝覆盖 |
| 手动删除后的残留扫描 | App Uninstaller 孤儿扫描页 | 只扫描当前用户 Library 的已知目录，所有候选必须人工审阅 |
| OSXUtility 自更新 | Settings | Sparkle 稳定版、Beta、Nightly 通道；只有有效 EdDSA 签名的更新可安装 |
| 原生界面、快速筛选、排序、辅助功能 | App Uninstaller | 使用 SwiftUI 控件、异步扫描、名称/大小/日期/开发者排序和 VoiceOver 标签 |
| 十种语言 | 应用语言偏好 | 英、意、西、法、德、葡、日、韩、简中、繁中；缺少翻译的现有通用页面回退英文 |
| 本地隐私 | 全部卸载功能 | 不加入分析、账号或遥测；历史及集合仅保存在本机 |

## 发布配置边界

- Finder 右键使用独立 Finder Sync 扩展；用户需要在“系统设置 > 通用 > 登录项与扩展 > Finder”启用 OSXUtility 扩展。扩展只将标准 Applications 目录下选中的 `.app` 交给主程序审阅，不直接删除。
- 主程序 Info.plist 注册 `osxutility://uninstall`，接收扩展传递的选中路径并通过当前应用卸载器重新发现与验证。
- Sparkle appcast 地址为本项目 GitHub Release 的 `appcast.xml`。构建配置 `OSXUTILITY_SPARKLE_PUBLIC_ED_KEY` 默认留空；缺少有效的 32 字节 EdDSA 公钥时 updater 不会启动。发布者需要生成本项目自己的 Sparkle 密钥、将公钥配置到发布构建，并将签名安装包与 appcast 发布到该地址。上游密钥不会复用，也不把私钥写入仓库。
- Sparkle 稳定、Beta、Nightly 通道在设置中可选；Beta/Nightly appcast 项通过 Sparkle channel 元数据发布。

## 验收与验证

- 应用卸载、批量卸载、Finder 入口、Homebrew 套件、集合、历史恢复和孤儿扫描共用校验与日志边界。
- 所有扫描/目录遍历/命令执行在后台任务运行；UI 只接收不可变结果并显示进度。
- 每次变更文件系统前再次验证目标类型、路径包含关系、符号链接、修改时间及大小；删除目标只允许移入废纸篓。
- Release 构建、工程/本地化资源静态检查通过；分别记录未覆盖的 Finder 扩展实际启用、自更新发布服务和真实应用卸载演练。
