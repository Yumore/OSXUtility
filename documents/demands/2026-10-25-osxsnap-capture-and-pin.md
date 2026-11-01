# 2026-10-25 OSXSnap 截图与贴图工作区

## 目标

在 OSXClear 下方新增独立的 OSXSnap 侧栏入口，参考 [SnapPin README](https://github.com/lrylnx/SnapPin) 的原生截图、区域选择、标注、剪贴板、贴图和 OCR 工作流。保留项目 macOS 14+ 部署目标，不将截图/OCR处理放在主线程。

## 接入范围

- 使用 ScreenCaptureKit 列出并捕获用户选定的显示器；过滤 OSXUtility 自身窗口，首用由 macOS 请求屏幕录制权限。
- 在截图预览中拖动选择区域，提供画笔、矩形、椭圆、直线和箭头标注，支持 8 种颜色、撤销/重做与清除。
- 对整张图或选区复制 PNG、保存 PNG、创建跨 Spaces 置顶浮窗，或通过 Vision 在设备端执行 OCR 并复制识别文本。
- 提供剪贴板 PNG/TIFF 图片载入；图片裁剪、合成、编码、文件写入和 OCR 在后台执行，耗时操作展示 loading 并写入操作日志。
- 捕获屏幕、剪贴板图片读取、保存、复制、贴图、OCR 和显示器枚举均记录到文件日志及应用控制台；控制台继续沿用每秒增量刷新。

## 许可边界与限制

- SnapPin GitHub README 公开了功能和源码结构，但仓库页面未提供 LICENSE 文件或 SPDX 许可声明。本次不复制、链接或作为依赖引入其源码，仅按公开 README 自行实现兼容的工作流。
- 当前实现不包含 SnapPin 的窗口自动吸附检测、全局 Carbon 快捷键配置、文字/马赛克标注、截图历史或偏好设置 UI；OSXSnap 以主应用内的按钮工作流提供核心截图、标注、贴图及 OCR 操作。
- 屏幕采集依赖系统 Screen Recording 权限。未授权、显示器拔出或屏幕锁定时显示错误，不尝试绕过 TCC。
