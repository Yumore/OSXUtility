# 2026-11-01 OSXUtility 多模块交互一致性优化

## 2026-10-20 WhiteSur 风格 UI 更新

### 范围

在现有 MacPortsUtility SwiftUI 界面上统一 WhiteSur 风格视觉语言，覆盖主窗口、侧边栏底部、搜索输入、端口行、详情卡片和操作按钮。沿用原生 `NavigationSplitView`、列表和系统控件，不引入 GTK 资源。

### 统一规则

- 主色改为 macOS 蓝（`#007AFF`），更新/警告使用随外观调整明度的暖橙色；浅色背景调整为冷调近白，深色背景保持中性深灰。
- 标签颜色交由 AppKit 系统语义色适配外观，状态色使用系统绿、橙、红、蓝。
- 面板标题、状态栏及外观切换区域使用原生 SwiftUI material；卡片、搜索框和按钮使用连续圆角、轻分隔线和低对比阴影。
- 列表端口图标使用低饱和色块承托类别色图标，减少大面积渐变色；详情图标和更新标识沿用主色系统。
- 保留已有 `PanelHeaderStyle`、`ThemedSearchField`、`UpdateBadgeView` 和 `EmptySelectionView`，让搜索、已安装、应用、更新页面继续共用统一样式。
- README 更新为 WhiteSur 风格说明，并注明 WhiteSur GTK 是 Linux 主题，本项目仅采用视觉参考、不打包其主题资源。

### 验证与边界

本次仅调整呈现层，不改变端口搜索、安装、卸载、更新或应用关联逻辑。Debug 编译通过，未运行测试。仍需启动最新 `.app`，人工检查窄窗口、深浅色模式、材料层叠和实际列表数据的视觉效果。

## 2026-11-01 多模块交互优化

### 审查发现

- 切换主模块会销毁当前子视图，主导航、控制台开关、Applications 搜索来源/关键词/集合及 OSXClear 子页面均重置，往返操作需要重新定位。
- OSXUnzip 的归档选择接受任意数据文件，格式错误要等到点击解压才出现；解压和默认关联也没有进入全局操作活动/日志，完成后缺少打开结果目录的快捷动作。
- OSXMotrix 在引擎已运行时仍显示禁用的“Reconnect”，控件名称和可操作状态不一致。
- 菜单栏 Help 的 GitHub 链接仍指向旧仓库；⌘R 菜单项名称没有说明它只刷新 MacPorts 端口。

### 调整

- 用每个窗口的 SceneStorage 保存主模块与控制台状态；Applications 保存搜索词、来源和集合，OSXClear 保存 Cleaner / Storage / Leftover Scanner 页面选择。
- OSXUnzip 选择不支持的文件时立即给出错误并禁用解压；将解压、默认关联操作加入共享操作状态与日志，成功后提供“Show in Finder”。
- OSXMotrix 只在引擎离线时显示可用的“Start aria2”；在线状态下使用下载列表的刷新操作。
- 修正 Help 仓库地址，并把 ⌘R 的菜单名称改为“Refresh Installed Ports”；新增菜单文案和归档格式提示的十种语言翻译。

### 验证与限制

- 已运行 `git diff --check`、十种本地化 `.strings` 的 `plutil -lint` 与 macOS Release 编译。
- 未运行自动化测试或启动 GUI 做交互演练；SceneStorage 恢复、文件选择错误提示、Finder 展示和 aria2 重连仍需在实际窗口中确认。

## 2026-11-01 应用列表更新流程优化

### 调整

- 移除列表行内的批量卸载复选框和集合文件夹图标；通过应用行右键菜单保留批量卸载选择、集合归类和新建集合操作。
- Filter 增加 Update，只列出当前安装且检测到可用更新的应用；在该筛选下将刷新按钮替换为 Upgrade，按来源批量调用 Sparkle、Homebrew Cask、MacPorts 和 App Store 的升级流程。
- 删除软件更新扫描完成后自动安装的调度与执行逻辑。进入或手动刷新列表仍会检查更新，安装只在单项 Upgrade 或 Update 筛选下显式点击 Upgrade 后进行。
- 补齐新增筛选、升级和右键菜单文案的十种语言翻译。

### 验证与限制

- 已检查旧自动安装调用点，macOS Release 编译、项目文件校验、十种本地化文件校验和 `git diff --check` 均通过。
- 未运行自动化测试或启动 GUI 演练；实际 package manager 升级仍需用户在真实环境中点击确认并验证各来源行为。
