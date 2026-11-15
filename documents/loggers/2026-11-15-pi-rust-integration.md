# pi-rust 接入进度记录

日期：2026-11-15

## 本次改动

- 来源固定为 `https://github.com/bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e`（0.24.0，MIT）。复制并校验上游 `LICENSE`、`NOTICE` 到 `LICENSES/third-party/`。
- 新增 `app-agent` facade，公开上游 11 个 Rust crate；`app-unified` 增加 AI 助手导航页。
- 模型目录在后台线程调用上游 `rpi_cli::provider::catalog_all()`，支持模型 ID、名称、provider、API 筛选，展示 API、上下文、最大输出、推理和输入模态。加载失败仅显示本地化通用错误，避免将配置诊断意外回显到 UI。
- 模型请求仅在用户进入对话并点击发送后启动；不显示凭据，也不运行 agent 工具。其余功能按 `documents/demands/2026-11-15-pi-rust-full-integration.md` 继续迁入。
- 因上游固定 `globset 0.4.15` 与当前 lock 中 `ignore 0.4.34` 的约束冲突，将 `ignore` 收敛到 pi-rust 上游 lock 使用的 `0.4.23`；后续依赖更新须复核此兼容 pin。

## provider 设置续片

- 增加默认 provider/model 保存，以及 provider 凭据添加和移除。配置经 pi-rust API 写入全局 `settings.json` 与 `auth.json`，与其 CLI 共用。
- 凭据输入使用 password 字段；不读取或显示密钥值，只显示存储状态。UI 字符串和已读取凭据缓冲会清除，页面/Provider 切换时也会移除对应 egui 编辑器状态。凭据文件是未加密 JSON；上游仅在 Unix 设置 0600 权限，Windows 没有相同保证。
- 自定义 provider 编辑和凭据连通性检查仍未迁入。

## 持久会话与流式聊天续片

- 新增 Material 对话页，使用上游 provider resolver、`rpi_cli::session::build`、`AgentSession` 和 broadcast 事件流。session 恢复/保存目录位于 pi-rust 全局配置目录下的 `osxutility-sessions`，会在启动时恢复最近一次会话。
- 对话运行在独立 Tokio runtime 线程；UI 发送按钮提交 prompt，事件流更新 assistant 文本，取消按钮调用上游 abort。JSONL 历史按当前 tip 的 parent 链恢复，避免把其他分支混入转录。网络请求只在用户发送后开始；配置与请求错误均映射为本地化通用提示，不回显上游原始诊断。
- 当前阶段显式关闭工具、插件、上下文文件、技能和模板；尚未接入文件/命令审批、分支操作、图片附件、导出或 usage 明细。

## 会话内模型切换续片

- 对话页通过 pi-rust authenticated catalog 显示当前 session 可用模型，并以 `AgentSession::set_model` 切换当前对话模型；不覆盖设置页保存的全局默认模型。
- 切换期间只接收当前 session 已认证的模型项；切换失败不回显上游错误原文，显示本地化提示。
- 复核发现上游 broadcast 事件可能在 prompt future 完成后仍留在接收队列。现由会话 worker 在活动 prompt 期间独占消费流事件，并在完成时清空旧事件，再接受下一条 prompt，避免上一轮尾部文本串入下一轮。

## 多会话和用量续片

- 使用 pi-rust `JsonlSessionRepo::list_typed` 枚举全局 session 目录，提供会话 ID 选择、新建、指定 ID 恢复。首次没有历史时自动创建首个会话；当前 JSONL tip parent 链投影为转录，不把其他分支混入。
- session 切换和重连只在请求空闲时开放，先关闭并 join 原 worker，确保原 session writer lease 释放后再建立目标会话。
- 使用 `AgentSession::usage_stats` 显示累计消息数、总 token 与费用；每轮完成后刷新。费用格式按上游累计值显示四位小数。

## 重试与会话压缩续片

- 重试调用上游 `AgentSession::retry()`，重复发送会话最后一条 user 消息；UI 不重复插入 user 消息，并为重试回复显示独立 assistant 气泡。每轮完成后从 JSONL tip parent 链刷新转录，因此界面反映上游实际追加的回复。恢复历史时若存在 user 轮次也可重试。
- 压缩调用 `AgentSession::compact(None)`；操作明确由用户触发，并提示可能产生 API 费用。执行中锁住发送、会话切换、模型切换和重连；完成后沿当前 tip parent 链刷新转录、session 列表与 usage。usage 读取失败时保留上一次显示值。
- 两项操作共用通用错误映射，不回显上游请求或 provider 原文。压缩失败会退出 busy 状态，可继续操作；重试失败保留最后一轮并再次开放重试。
- 简中、繁中、英语文案已覆盖按钮、费用提示、忙碌状态与压缩错误。

## 当前会话分叉续片

- 添加可选分支标签和显式分叉按钮，调用 `AgentSession::fork(label)` 在当前 tip 分叉并切换同一 JSONL session 的活动分支；这不会创建新的 session ID。UI 提示明确说明其作用范围。
- 分叉期间禁用发送、模型/会话切换、压缩、重试与重连。成功后从当前 tip parent 链刷新转录与 usage；失败保留标签并展示通用本地化错误。
- 简中、繁中、英语文案覆盖分支标签、按钮、范围说明、忙碌状态和错误。

## 本续片验证

- `rustfmt --edition 2021 --check runtimes/app-agent/src/chat.rs runtimes/app-unified/src/features/agent/agent_chat_ui.rs` 与 `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；保留既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。
- 未运行测试、真实模型请求或 GUI；Windows/Linux 构建与运行仍未验证。

## 复核与验证

- `cargo check --locked --offline --jobs 6 -p app-unified`：macOS 主机通过；仅有既存 Android recovery dead-code 警告和 `block 0.1.6` future-incompat 提示。
- 本次新增 Rust 源 `rustfmt --check` 通过；`git diff --check` 通过；模型目录、provider 设置和对话 UI 文案键覆盖简中/繁中/英语。
- 上游 MIT 与 NOTICE 文件 SHA-256 与原始克隆文件一致。
- 未运行测试；无实际模型请求、设备/GUI 运行验证，也没有 Windows/Linux 构建验证。
