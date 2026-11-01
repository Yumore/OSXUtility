# 2026-10-20 WhiteSur 风格 UI 更新

## 范围

在现有 MacPortsUtility SwiftUI 界面上统一 WhiteSur 风格视觉语言，覆盖主窗口、侧边栏底部、搜索输入、端口行、详情卡片和操作按钮。沿用原生 `NavigationSplitView`、列表和系统控件，不引入 GTK 资源。

## 统一规则

- 主色改为 macOS 蓝（`#007AFF`），更新/警告使用随外观调整明度的暖橙色；浅色背景调整为冷调近白，深色背景保持中性深灰。
- 标签颜色交由 AppKit 系统语义色适配外观，状态色使用系统绿、橙、红、蓝。
- 面板标题、状态栏及外观切换区域使用原生 SwiftUI material；卡片、搜索框和按钮使用连续圆角、轻分隔线和低对比阴影。
- 列表端口图标使用低饱和色块承托类别色图标，减少大面积渐变色；详情图标和更新标识沿用主色系统。
- 保留已有 `PanelHeaderStyle`、`ThemedSearchField`、`UpdateBadgeView` 和 `EmptySelectionView`，让搜索、已安装、应用、更新页面继续共用统一样式。
- README 更新为 WhiteSur 风格说明，并注明 WhiteSur GTK 是 Linux 主题，本项目仅采用视觉参考、不打包其主题资源。

## 验证与边界

本次仅调整呈现层，不改变端口搜索、安装、卸载、更新或应用关联逻辑。Debug 编译通过，未运行测试。仍需启动最新 `.app`，人工检查窄窗口、深浅色模式、材料层叠和实际列表数据的视觉效果。
