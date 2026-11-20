# Rust 迁移 Batch 86：pi-rust 聊天复制快捷键

**日期：2026-11-20**

## 目标

为共享 egui Material 聊天接入 pi-rust `app.message.copy` 快捷键，支持聊天记录选区、草稿选区及最近助手回复，并保持按键可配置和三语快捷键说明。

## 上游依据

- 仓库：https://github.com/bigfish1913/pi-rust
- 固定提交：`668d7d7b570954715f7781bf22e005ad83d51b2e`，MIT；第三方许可证及声明已在工程中保留。
- 上游默认 Ctrl+X，复制优先级为终端鼠标选区、编辑器选区、最近助手回复。

## 实施与验证

- `ChatKeyBindings` 新增 `app.message.copy` 配置读取、消费和快捷键显示，默认 Ctrl+X。
- 聊天记录 Markdown 和扩展文本支持鼠标选择；复制快捷键遵循聊天记录选区、草稿选区、最近助手回复的顺序。草稿选区按 Unicode 字符范围校验后复制，不触发剪切；无助手回复时显示本地化空状态。
- `/hotkeys` 加入复制快捷键说明，覆盖简中、繁中和英语。存在记录选区时，在绘制前检查并消费快捷键，先排入草稿/助手回复回退，再注入一次 egui Copy 事件，并在绘制草稿框前移除。若 egui 将单击光标也报告为选区，回退仍提供草稿或最近回复；实际非空记录选区最后复制并覆盖回退。
- 若没有记录选区，则在其他快捷键之后处理复制，保留已有快捷键冲突优先级。
- `rustfmt --check --edition 2021 --config skip_children=true` 和 `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS 通过；保留既有 Android/Homebrew dead-code 警告和 `block 0.1.6` future-compatibility 提示。
- 未运行测试或 GUI/设备交互；Windows/Linux target 未安装，因此没有跨平台编译证据。egui 剪贴板 API 不返回系统写入失败状态，无法复刻上游“复制失败后提示重试”的反馈。

## 迁移状态

本批只补 pi-rust 聊天复制快捷键，不代表 pi-rust 完成功能对齐或整个工程已迁移为 Rust。尚需继续处理 Android CleanAD recipe 可执行覆盖、Cleaner Plus 工作流、Windows/Linux 验证及全工程 legacy 可达性审查。

详细计划和复核：`documents/planning/2026-11-20-rust-migration-batch-86-pi-message-copy/`。
