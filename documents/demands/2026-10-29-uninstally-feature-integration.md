# Uninstally 能力集成与卸载流程收敛（2026-11-16 更新）

## 目标

将应用卸载能力直接接入 OSXUtility 的 Applications 软件列表，沿用现有应用目录、MacPorts/Homebrew Cask、后台操作日志和移入废纸篓机制，避免在 OSXClear 中重复提供应用清单或建立第二套应用扫描与安装引擎。OSXClear 只保留清理、存储和手动残留扫描功能。

参考仓库：<https://github.com/gostonx/uninstally>，检查版本 `26ac1a0e967c0effac390122ef4f1ab8f61409a1`，许可证为 MIT。实现以本项目数据模型和安全规则为准。

## 能力映射

| 参考能力 | OSXUtility 集成位置 | 约束 |
| --- | --- | --- |
| 应用与残留项卸载 | Applications 已安装软件行 | 从真实软件列表发起；先审阅匹配原因和路径，选择后确认移入废纸篓 |
| Finder 右键卸载 | Finder Sync 扩展 | 将选中 `.app` 路径交给主程序，复用同一审阅/确认流程 |
| Homebrew Cask / Formulae | Applications 软件工具菜单 | 通过已发现的 Homebrew 可执行文件执行并记录完整输出 |
| 应用批量卸载 | Applications 列表勾选项 | 仅收集由应用卸载服务处理的本地应用，批量时仍逐项校验 |
| 自定义集合 | Applications 列表筛选与行菜单 | 复用本地 Bundle ID 集合关系 |
| Finder 多选卸载 | Applications 卸载审阅弹窗 | 每个目标继续独立校验，逐项记录失败 |
| 最近卸载与恢复 | Applications 软件工具菜单 | 仅恢复本应用记录且仍在废纸篓中的项目；目标路径被占用时拒绝覆盖 |
| 手动删除后的残留扫描 | OSXClear > Leftover Scanner | 只扫描当前用户 Library 的已知目录，所有候选必须人工审阅 |
| OSXUtility 自更新 | Settings | Sparkle 稳定版、Beta、Nightly 通道；只有有效 EdDSA 签名的更新可安装 |
| 原生界面、快速筛选、辅助功能 | Applications 软件列表 | 使用现有来源筛选和安装状态，并通过统一审阅弹窗完成普通应用卸载 |
| 十种语言 | 应用语言偏好 | 英、意、西、法、德、葡、日、韩、简中、繁中；缺少翻译的现有通用页面回退英文 |
| 本地隐私 | 全部卸载功能 | 不加入分析、账号或遥测；历史及集合仅保存在本机 |

## 发布配置边界

- Finder 右键使用独立 Finder Sync 扩展；用户需要在“系统设置 > 通用 > 登录项与扩展 > Finder”启用 OSXUtility 扩展。扩展只将标准 Applications 目录下选中的 `.app` 交给主程序审阅，不直接删除。
- 主程序 Info.plist 注册 `osxutility://uninstall`，接收扩展传递的选中路径；主窗口切换到 Applications，再由当前应用卸载审阅流程重新发现与验证。
- Sparkle appcast 地址为本项目 GitHub Release 的 `appcast.xml`。构建配置 `OSXUTILITY_SPARKLE_PUBLIC_ED_KEY` 默认留空；缺少有效的 32 字节 EdDSA 公钥时 updater 不会启动。发布者需要生成本项目自己的 Sparkle 密钥、将公钥配置到发布构建，并将签名安装包与 appcast 发布到该地址。上游密钥不会复用，也不把私钥写入仓库。
- Sparkle 稳定、Beta、Nightly 通道在设置中可选；Beta/Nightly appcast 项通过 Sparkle channel 元数据发布。

## 开源残留扫描策略

- 参考 [AppList](https://github.com/ura14h/AppList) 的 MIT 许可残留清单思路：检查 Bundle ID、应用名称、Team ID、App Group，以及缓存、日志、支持数据、容器、偏好设置和启动代理等常见位置。本工程独立实现，不复制上游脚本。
- 已安装应用页扫描当前用户 Library 中的精确 Bundle ID 路径、ByHost 偏好设置、唯一应用名路径和应用/扩展签名声明的 App Group；当 App Group 被多个已发现应用声明时，不把它列为单应用卸载残留。
- Team ID 仅作为低置信度候选证据，且只在该 Team ID 对应一个已发现应用时列出。名称、Team ID 和 App Group 候选都需要逐项审阅。
- 不采用宽泛的厂商前缀匹配，避免把同一厂商其他应用的数据归到当前应用。
- 手动残留扫描增加 Application Scripts、HTTPStorages、Cookies、WebKit、LaunchAgents 和 Group Containers。Group Container 只有在当前扫描到的应用签名均未声明该组、且没有同 Team 的应用时才会显示；卸载前和移入废纸篓前复核组归属。
- 扫描和签名读取在后台任务执行；候选只覆盖当前用户 `~/Library`。系统级 `/Library` 与特权 helper 不进入移动流程，所有清理仍须用户选择并移入废纸篓。

## Leftover Scanner 集成 AppCleaner 与包管理器（2026-10-31）

- 在现有 OSXClear > Leftover Scanner 页面汇总可卸载的普通应用、Homebrew Cask/Formula、MacPorts Port，以及手动删除应用留下的孤儿文件；不新增 OSXClear 分段或侧边栏入口。
- 普通应用由 Rust `macos_app_uninstall.rs` 执行 Bundle ID、应用名、签名 Team ID/App Group 匹配和路径复核，并通过统一 Applications 审阅界面逐项确认移入废纸篓和历史记录。
- Homebrew 清单从已安装 Cask 与 Formula 读取；MacPorts 清单从已安装 Port 登记读取。执行卸载时分别调用 `PortsManager` 中的原生包管理器流程，不直接删除其管理的安装目录。
- Homebrew Cask 的包格式与卸载步骤由其 Cask 配方管理；上游配方包含 app、pkg、zip/tar、binary 等 artifact 类型。这里复用 Homebrew 已登记的 Cask/Formula 清单和卸载流程，不自行解析或执行安装包。
- 能从已安装来源信息确认由 Homebrew Cask 或 MacPorts 拥有的应用从普通应用清单排除，避免重复目标。Homebrew Cask 与应用包的关联需依赖 Cask 元数据；元数据不可用时写入日志，关联不确定的应用仍需谨慎选择。
- [AppCleaner](https://github.com/feherk/AppCleaner) 仅作为应用与关联残留先审阅再移除的行为参考；没有复制其源代码。Homebrew Cask/Formula 与 MacPorts 能管理的是各自登记的包；未通过这两个管理器执行的任意命令行安装、自解压脚本不具备通用的安装文件清单，仍不纳入包管理器卸载清单。Homebrew Cask 格式说明见 [Cask Cookbook](https://github.com/Homebrew/brew/blob/main/docs/Cask-Cookbook.md)。

## 2026-11-16 Rust 卸载流程与旧 Swift 源码清理

- macOS 普通应用发现、卸载审阅、残留复核、移入废纸篓、历史恢复及忘记记录已由统一 Rust Applications 页面承接，相关实现位于 `runtimes/app-unified/src/features/applications/`。
- Rust 兼容读取原 `~/Library/Application Support/OSXUtility/uninstall-history.json`，包括 Swift `Date` 使用的参考时钟格式。旧 `BeagleXApplicationService`、`BeagleXManagedApp`、`ApplicationUninstallRecord` 和 `ApplicationUninstallHistoryStore` 已删除，不再作为实现入口。
- 验证限于静态代码/调用点和数据格式兼容复核；未运行构建、测试、GUI 或真实文件卸载/恢复操作。

## 验收与验证

- Applications 行/批量卸载、Finder 多选审阅、Homebrew 套件管理、集合、历史恢复和孤儿扫描保持各自已有的校验与日志边界。
- 所有扫描/目录遍历/命令执行在后台任务运行；UI 只接收不可变结果并显示进度。
- 每次变更文件系统前再次验证目标类型、路径包含关系、符号链接、修改时间及大小；删除目标只允许移入废纸篓。
- 本轮 Debug macOS 构建、Swift 语法解析、工程与十种语言资源 `plutil -lint`、`git diff --check` 及本地化键重复检查通过；未运行测试、未重新构建 Release，且未在运行中的应用中验证 UI 或真实包卸载。
- 本次残留扫描扩展完成 Debug macOS 编译和工程/本地化资源静态检查；Release 构建未在本次变更后重跑。Finder 扩展实际启用、自更新发布服务和真实应用卸载演练仍需单独验证。
