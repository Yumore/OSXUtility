# 全局 UI 样式：内容区顶栏与控件高度

## 日期

2026-11-23

## 需求来源

用户提供的标注截图：[全局 UI 样式参考图](images/2026-11-23-global-ui-style-annotated.png)

红色标注要求移除内容区顶部的品牌/工作区横栏，并修正模型目录筛选区内控件高度不一致的问题。截图中的模型名称和页面内容仅用于说明布局。

## 设计决策

- 移除内容区 `OSXUtility | Material 工作区 | 偏好设置` 横栏；保留 macOS/Windows/Linux 原生窗口标题栏。
- 保留左侧导航中的“偏好设置”入口，避免移除顶部按钮后设置页面失去入口。
- 偏好设置或系统托盘错误继续全局可见；将原横栏上的提示移入左侧导航，以小号本地化警告文案显示，悬停仍可查看底层错误。
- 在共享 `app-material` 主题中把互动控件最小高度统一为 40 点。egui 的单行 `TextEdit` 与按钮都会采用该最小高度，模型目录筛选框及刷新按钮无需单独适配。
- 保留现有 Material 紫色系、系统/白天/黑夜主题设置、语言选择、窗口行为和多行编辑器的内容高度。

## 布局原则

- 内容区顶部直接显示当前页面，让页面标题和功能内容获得空间。
- 侧栏负责页面切换；页面内的筛选标签、输入框和操作按钮按同一水平中线排列，并共享外框高度。
- 不重做已存在的颜色和字体系统；本次只处理截图标出的重复 chrome 和控件节奏。

## 实现位置

- `runtimes/app-unified/src/main.rs`：统一应用窗口壳层与全局设置/托盘错误提示。
- `runtimes/app-material/src/lib.rs`：双主题共享互动控件高度。

## 验证

- `cargo check --locked --offline --jobs 6 -p app-unified -p app-material` 通过。
- `rustfmt --edition 2021 --check runtimes/app-material/src/lib.rs`、`git diff --check` 与 planning 格式校验通过。
- `app-unified/src/main.rs` 全文件 rustfmt 检查包含与本次改动无关的既有格式差异；未格式化无关文件。
- 未启动 GUI 或检查运行时截图；本次未生成新的 release `.app`。
