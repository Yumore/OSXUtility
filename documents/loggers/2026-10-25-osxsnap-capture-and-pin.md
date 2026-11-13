# OSXSnap 接入记录（更新于 2026-11-14）

## 实现

- 在 OSXClear 侧栏入口下方新增 OSXSnap，创建主应用内截图工作区。
- 通过 ScreenCaptureKit 选择显示器并捕获屏幕，排除 OSXUtility 自身窗口；支持拖动区域选取、画笔/矩形/椭圆/直线/箭头标注、8 色选择、撤销/重做/清除、剪贴板图片载入、PNG 复制与保存、浮动跨 Space 贴图和 Vision OCR。
- 图像裁剪/标注合成、PNG 编解码、文件写入和 OCR 运行在 detached utility/user-initiated task 中；界面状态通过异步状态更新，重操作展示 loading。
- 截图、显示器枚举、剪贴板、保存、贴图和 OCR 等操作通过 `PortsManager.withOperationLog` 记录开始、耗时和失败；选择区域、标注、撤销/重做及对话框取消也追加事件日志。日志同时进入文件和应用控制台，控制台沿用每秒增量刷新。
- 未导入 SnapPin 源码或增加第三方依赖。上游仓库 README 未展示 LICENSE 文件或 SPDX 声明；本地实现依赖公开功能文档，不复制其实现。

## Rust 统一截图页三语本地化（2026-11-14）

- Rust 截图页的显示器选择、捕获、剪贴板、图像区域、标注工具、撤销/重做、PNG 保存、置顶预览和 OCR 控件及状态现在跟随持久化语言偏好，支持简体中文、繁体中文和英语；保存对话框的 PNG 类型与默认文件名也已本地化。
- 应用生成的常见结果与错误使用当前语言；显示器名称、尺寸、文件路径、识别文本和底层系统/Tesseract 诊断详情保留来源文本。截图、裁剪、标注、保存、置顶与 OCR 执行流程未改变。
- 84 个截图页面语言引用键在三种语言中均有唯一对应项。定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；未运行测试、GUI、真实屏幕捕获、剪贴板、置顶或 OCR 操作。Windows/Linux 目标未编译或运行。
- 全工程 Rust 迁移与其余统一页面的三语本地化仍在进行。

## 审查与验证

- 审查左侧导航顺序、屏幕权限失败路径、截图显示器失效、图像裁剪尺寸、后台图像处理及置顶窗口释放路径。
- `git diff --check` 通过。
- `plutil -lint OSXUtility.xcodeproj/project.pbxproj` 通过。
- Debug 编译通过（`xcodebuild`，macOS generic destination，禁用代码签名）。
- 未运行自动化测试或实际屏幕录制、权限弹窗、OCR和多显示器 GUI 验收。
