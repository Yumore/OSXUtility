# pi-rust 接入进度记录

日期：2026-11-20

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

## 会话历史树浏览与定位续片

- 对话页显式加载 pi-rust `AgentHarness::find_entries` 会话树，按 entry kind、序号、保存标签和短 ID 展示历史定位项；可筛选并调用 `AgentLane::navigate_tree(Some(entry_id), ...)` 从所选历史位置继续。后续 entry 不删除，之后发送的消息以所选 tip 为 parent 创建分支。
- 导航期间禁用发送、模型/会话切换、压缩、重试与重连；成功后从当前 tip parent 链刷新转录和 usage。失败保留界面所选目标以便重试，并显示通用本地化错误。
- 重试按钮仅在活动分支最近一条 user entry 与全局最近 user entry 相同的情况下开放，避免上游 `AgentSession::retry()` 跨分支取错消息。发送新消息后会重新检查该条件。
- API 复核发现固定版本 `AgentSession::fork(label)` 实际调用 `navigate_tree(None, ...)`，而其 JSONL `move_lane(None)` 会将活动 tip 设为空；同一实现也忽略 label 参数。界面因此不调用该 helper，改用上游 TUI 的明确 entry-ID 导航；独立 session fork 仍待接入。
- 简中、繁中、英语文案覆盖历史树按钮、筛选、当前位置、导航进度、错误和保留后续历史的说明。导航错误文案不推断操作失败前后的存储状态。

## 会话导出续片

- 对话页使用系统保存对话框选择 Markdown、HTML 或 JSONL 格式与目标路径，并通过上游 `AgentSession::export` 导出当前 session。导出在会话工作线程串行执行，进行中禁用发送、模型/会话切换、压缩、重试和重连。
- 导出器读取当前 session 的会话条目和上游保留的未保存恢复消息；它不会读取或写出 provider `auth.json`、settings 或 API 凭据。JSONL 是上游的 entry 流格式，不是凭据或完整应用设置备份。导出仍含用户/assistant 内容和条目元数据，界面提醒分享前检查敏感信息。
- 文件扩展名按所选格式补齐，完成后显示保存路径；操作失败只显示通用本地化错误。简中、繁中、英语覆盖格式、保存过滤器、提示、忙碌、成功和错误文案。

## 会话导出验证

- `rustfmt --edition 2021 --check` 覆盖本次修改的 Rust 文件；`git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过；仅有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。
- 未运行测试或实际导出 UI 流程；Windows/Linux 构建及运行未验证。

## 独立会话 fork 续片

- 会话选择器新增“复制为新会话”，通过上游 CLI `Args::fork` 与 `cli::session::build` 从当前 session 创建独立 JSONL session。上游 repo fork 会为新 session 生成 ID 并记录 parent session ID，按默认 `ForkOptions` 复制活动 main lane；原 session 保持可选。
- 没有调用存在缺陷的 `AgentSession::fork(label)`。新 session 构建成功后替换 worker 当前会话、事件流和 reload context，刷新模型、转录、usage 与会话列表；fork 期间禁用发送和其他会话操作，失败保留原活动会话并显示通用错误。
- 简中、繁中、英语覆盖操作、范围说明、进行中与失败文案。

## 独立会话 fork 验证

- `rustfmt --edition 2021 --check` 覆盖本次修改的 Rust 文件；`git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过；仅有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。
- 未运行测试或 fork UI 流程；Windows/Linux 构建及运行未验证。

## Thinking level 控制续片

- 对话页新增 thinking level 选择器，只呈现当前模型 `supported_thinking_levels()` 返回的值；调用上游 `AgentSession::set_thinking_level` 保存到当前 session，切换模型或 session 后读取对应状态。请求处理中及设置写入期间禁用冲突操作。
- 当前实际模型从 `AgentSession::model()` 读取，避免恢复的 session 显示成全局默认模型。更高 thinking level 的响应时间和 API 成本提示通过控件 tooltip 展示。
- 简中、繁中、英语覆盖各级别、变更中和失败文案。

## Thinking level 验证

- `rustfmt --edition 2021 --check` 覆盖本次修改的 Rust 文件；`git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过；仅有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。
- 未运行测试或 thinking level UI/API 请求；Windows/Linux 构建及运行未验证。

## 本续片验证

- `rustfmt --edition 2021 --check runtimes/app-agent/src/chat.rs runtimes/app-unified/src/features/agent/agent_chat_ui.rs` 与 `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；保留既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。
- 未运行测试、真实模型请求或 GUI；Windows/Linux 构建与运行仍未验证。

## Steering 与 follow-up 队列续片

- 对话生成期间新增“引导当前回复”与“排队为后续消息”动作，分别调用固定版本 `AgentSession::steer` / `follow_up`；命令也在 prompt 刚结束的 worker 空闲分支处理，避免 UI 与 worker 状态交界时丢弃提交。
- UI 从上游 `AgentLane::queued_messages` 展示 steering/follow-up 文本，并显示已排队图片条目的附件数量；调用 `clear_queue` 清空队列。文本草稿仅在上游确认写入队列后清除，队列 API 失败时保留草稿和当前生成状态。
- worker 在上游用户消息开始、prompt 完成、队列提交及清空后刷新快照。简中、繁中、英语覆盖操作、队列类别、附件计数、忙碌与错误提示。
- 本队列续片最初仅处理文本；后续图片输入续片已补充图片队列提交。待处理消息仍不支持单条删除或排序；工具与 hooks 未接入。

## Steering 与 follow-up 队列验证

- `rustfmt --edition 2021 --check` 覆盖 `app-agent/src/chat.rs`、`app-agent/src/lib.rs`、统一聊天 UI 与语言表；`git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过。仅有既存 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、真实模型请求或 GUI；Windows/Linux 构建与运行未验证。

## 图片输入续片

- 对话 composer 可选取多个本地图片文件，按固定上游 `rpi-tools` 的 MIME 签名函数校验并使用上游 Base64 编码；读取限制为最多 4 张、单张 5 MiB、总计 16 MiB。界面只显示 basename、MIME、大小，不显示完整本地路径。
- 只有当前模型 catalog 声明包含 `InputModality::Image` 时才开放图片选择/发送；会话 prompt 与 steer/follow-up 都将图片作为 `UserContent::Blocks` 传给 `AgentSession`。投影 JSONL 历史时保留图片内容，图片消息会显示附件数量。
- 只支持上游已识别的 JPEG、非动画 PNG、GIF、WebP、BMP；当前不显示内联缩略图。确认发送/排队后，图片按上游会话行为存入 JSONL 并纳入上游导出器内容。

## 图片输入验证

- `rustfmt --edition 2021 --check` 覆盖本续片修改的 Rust 源；`git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过；有既存 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、真实图片模型请求或 GUI；Windows/Linux 构建与运行未验证。

## 复核与验证

- `cargo check --locked --offline --jobs 6 -p app-unified`：macOS 主机通过；仅有既存 Android recovery dead-code 警告和 `block 0.1.6` future-incompat 提示。
- 本次新增 Rust 源 `rustfmt --check` 通过；`git diff --check` 通过；模型目录、provider 设置和对话 UI 文案键覆盖简中/繁中/英语。
- 上游 MIT 与 NOTICE 文件 SHA-256 与原始克隆文件一致。
- 未运行测试；无实际模型请求、设备/GUI 运行验证，也没有 Windows/Linux 构建验证。

## 用户级技能与提示模板续片

- `rpi-cli` session build 开启上游用户级 skills 和 prompt templates discovery；通过 `project_trusted=false` 限制为 pi-rust 全局用户目录，仍关闭项目上下文、工具和扩展。会话 fork 使用同一组 flags。
- 聊天页新增折叠资源列表，显示资源名称和说明。用户点击后，worker 串行调用上游 `AgentLane::skill` 或 `prompt_from_template`；模板参数以空白分隔，技能可附加一段说明。调用以正常 user entry 写入当前 JSONL 会话并计入模型请求。
- 三种界面语言均补齐说明，明确资源内容会发送给当前模型且项目资源未加载。资源列表不展示本地绝对路径。
- 项目级 `AGENTS.md`/`CLAUDE.md`、SYSTEM/APPEND_SYSTEM 文件、项目 skills/templates、工具和扩展仍未接入；资源页面也不提供模板参数的引号分词。

## 用户级技能与提示模板验证

- `rustfmt --edition 2021 --check`、`git diff --check` 通过；`cargo check --locked --offline --jobs 6 -p app-unified` 通过。构建输出包含既有 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。
- 未运行测试、真实模型请求或 GUI；Windows/Linux 构建与运行未验证。

## 工作区内 read 工具与逐项批准续片

- 聊天会话现在由用户选择工作区根目录（初始为应用进程工作目录），并通过上游 `Args.tools=[read]` 注册 `read`，再经 harness API 添加上游 `ls`、`grep`、`find`。工作区选择只保存在当前应用面板生命周期，重启后回到进程工作目录。写入、编辑、shell、扩展、项目上下文以及其它文件工具均保持关闭；系统提示同步列出可用只读工具。
- `app-agent` 将上游 `read` 包装为 `ApprovalTool`。执行前解析目标的规范路径，拒绝 `~`、`file://`、工作区外路径及最终指向工作区外的符号链接；显示工具名、规范目标和完整 JSON 参数，用户逐次批准后才委托上游读取。等待期间可以拒绝/停止；批准后再次规范化并比对目标，目标变化即拒绝。
- 聊天页展示当前工作区，可选新目录并重连；只读能力对该工作区的每次操作都重新请求授权。未对真实文件、符号链接竞态、provider 工具调用或 UI 操作做运行验证。

## 工作区 read 工具验证

- `rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；构建输出有既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。
- 未运行测试；macOS GUI 交互、真实 provider 工具调用及 Windows/Linux 构建/运行未验证。

## Material Markdown 聊天转录续片

- 聊天转录不再以纯文本显示消息，用户和 assistant 消息均使用固定 pi-rust revision 的 `rpi-tui::Markdown` 解析和渲染。保留标题、列表、引用、表格、代码块语法高亮、链接标签/URL，以及上游支持的 Mermaid 流程图/时序图文本化展示。
- 将 renderer ANSI SGR 前景色、背景色、斜体、下划线和删除线转换为 egui `LayoutJob`，使用当前 Material 浅色/深色调色板；egui 没有原生粗体字段，粗体标记改用轻微字号与字距强调。每条聊天消息持有 renderer 缓存，流式文本变更时更新对应 renderer；复用上游 `RenderedDocument` 行块，避免每帧复制完整行列表。
- Markdown 链接现在在消息下方显示可点击的 Material 链接项；使用已锁定的 `pulldown-cmark` 0.12.2 提取 CommonMark Link 事件，只打开有主机且不含凭据的 HTTP(S) URL。每条消息最多 32 个去重链接，源消息最多 2 MiB，地址最多 2,048 字符、显示标签最多 120 字符；消息流式更新期间暂不解析，完成后再生成链接项。原有上游 Markdown/ANSI 渲染保持不变。终端编辑器、键盘操作及其它 TUI 专属组件仍待迁移；没有改动会话存储、provider 或工具授权流程。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；`markdown_view.rs`、`agent_chat_ui.rs`、`agent_remote_ui.rs` 和 `language.rs` 的 rustfmt 检查、三语链接标签核对与 `git diff --check` 通过。构建保留既有 Android recovery/Homebrew dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、真实模型请求或 GUI；Windows/Linux 构建与运行未验证。

## 工作区 write/edit 工具续片

- 将 pi-rust `write` 和 `edit` 加入 workspace 工具集，使用 `OsExecutionEnv` 的只读/可变 trait view，并沿用逐次审批包装。用户批准前不执行写入；卡片显示工具名、规范化目标、写入/覆盖或精确替换影响说明和完整 JSON 参数，单次参数上限 256 KiB，超限则 fail closed。批准按钮和提示已覆盖简中、繁中、英语。
- `write` 允许目标文件及父目录尚不存在，先规范化 `.`/`..`，再解析最近的存在路径，并拒绝解析到工作区外、符号链接不可安全解析或最终目标为目录的请求；`edit` 及读取/搜索工具要求路径存在。批准后再次解析目标并要求规范路径一致，随后仅将规范绝对路径交给上游工具。
- 更新模型系统提示，说明写入/编辑会修改文件、write 可创建父目录、每个调用都要单独批准；Bash、PowerShell 和其他命令执行仍关闭。工作区外拒绝、批准等待取消和目录重选流程继续复用既有实现。
- 安全边界仍存在本地并发文件系统变动的 TOCTOU 可能；审批后重新解析缩小窗口，但 pi-rust 工具接口不提供基于目录句柄的原子边界。尚未对真实写入、符号链接竞态、模型工具调用或 UI 做运行验证。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified`、本续片 Rust 文件 rustfmt 检查及 `git diff --check` 通过；输出包含 `block 0.1.6` future-incompatibility 提示。未运行测试、真实 provider 工具调用或 GUI；Windows/Linux 构建与运行未验证。

## 逐次批准的 Bash 与 PowerShell 命令续片

- 在 pi-rust workspace harness 中显式注册上游 Bash 工具，默认超时 120 秒；Windows 构建另注册上游 PowerShell 工具。会话 fork 与正常会话采用相同工具集。PowerShell 由上游按 Windows 条件执行，并解析 `pwsh.exe`/`powershell.exe`；其他平台不向模型公开 PowerShell。
- Bash/PowerShell 每次执行前均进入现有审批队列，审批卡展示命令 JSON、当前工作目录和超时。缺省/空超时会在审批前规范为 120 秒，执行值与审批值一致；批准后沿用取消 token。PowerShell 使用固定上游实现，在系统临时目录暂存获准的脚本。
- 命令以用户选定工作区作为当前目录，但并未被系统级沙箱限制在该目录，批准后仍可访问其他文件、启动进程和使用网络。审批卡明确提示此范围；审批只授权该次命令。命令不接受模型指定的 cwd，防止审批显示目录与实际执行目录不一致。
- Bash / PowerShell 不通过文件路径解析器（它们可能操作非工作区目标）；只对命令字符串、超时和工作目录做逐次授权。PowerShell 在非 Windows 构建不注册；缺失时上游进程启动会失败，不尝试静默切换到其他 shell。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified`、本续片 Rust 文件 rustfmt 检查及 `git diff --check` 通过。未运行测试或真实命令；本次仅验证 macOS 主机构建，Windows/Linux 构建及运行未验证。上游 Bash shell 检测仍在每次命令执行时进行；Windows PowerShell 不可用时由上游进程启动返回错误。

## 用量缓存明细续片

- 聊天用量摘要可展开显示上游已有的 cached/uncached token 数及缓存命中率；分母为两类输入 token 之和，无输入 token 时显示不可用，不展示虚假的 0%。所有文案覆盖简中、繁中、英语。
- 仅复用现有 usage 快照，不增加 session I/O。上游 TUI `/usage` 还显示累计输入/输出和 lane 元数据；这些字段尚未加入 app-agent 门面，留待后续 detail-fetch 续片。
- `rustfmt --edition 2021 --check`（聊天 UI 与语言表）、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 提示。未运行测试、真实模型请求或 GUI；Windows/Linux 未验证。

## 工作区技能与模板显式选择续片

- 对话页新增“添加工作区技能文件/提示模板”，使用文件选择器逐个选择 Markdown 文件，界面展示规范化绝对路径并可移除。用户选择的路径经 app-agent 和启动会话前两次校验，只接受工作区内 regular `.md` 文件；每个最多 1 MiB、总计最多 8 MiB、最多 32 个。
- 普通会话与 session fork 均将所选路径作为 `Args.skill` / `Args.prompt_template` 交给上游 loader。`project_trusted` 仍为 false，项目设置、自动上下文、项目配置中的外部路径和扩展保持关闭；全局用户资源继续加载。技能完整内容和模板内容仍须在资源面板显式调用后才进入当前对话。
- 简中、繁中、英语覆盖范围说明、添加/移除控件和路径/大小校验错误。所选路径仅保存在当前应用运行期间；服务启动前会再次 canonicalize 和校验，但上游 loader 仍按路径读取，存在本机并发文件替换的窄 TOCTOU 窗口。验证：`cargo check --locked --offline --jobs 6 -p app-unified`、目标 Rust 文件 rustfmt 检查及 `git diff --check` 通过；没有运行测试、模型调用或 GUI。

## 工作区项目上下文显式选择续片

- 聊天页增加上下文 Markdown 文件选择、规范路径展示与移除；上下文和已有工作区技能/模板共用路径校验和资源限额。切换工作区清空选择，选择不写入磁盘。
- app-agent 在会话 worker 中再次规范路径并有界读取所选 UTF-8 文件，将上下文路径转换为工作区相对路径（不把本地绝对路径发给模型），再调用固定上游 `rpi_harness::context_files::format_project_context` 格式化 `<project_context>`，追加至 harness system prompt。普通恢复/新建入口与 fork 会话都使用这条流程；上下文在会话建立后加入，不会改变 JSONL 历史内容。
- 继续保持 `project_trusted=false`、`no_context_files=true`、`no_extensions=true`。三语界面明确说明上下文正文会进入系统提示并随模型请求发送；没有自动发现项目说明文件，也没有启用 `.rpi/settings.json` 或扩展。
- 限额为 skill/template/context 合计 32 个文件、每文件最多 1 MiB、总计最多 8 MiB。读取时限制实际字节数并拒绝非 UTF-8；会话启动前还会复核路径。路径校验与文件打开之间仍有本机并发替换的窄 TOCTOU 窗口。
- `cargo check --locked --offline --jobs 6 -p app-unified`、目标文件 `rustfmt --check`、`git diff --check` 在 macOS 通过；仅有既存 app-integration Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、provider 请求、Windows/Linux 构建或运行。


## 自定义 provider/model 设置续片
- 新增 `app-agent` secret-free provider 摘要 API 与设置页表单，可新建、编辑自定义 provider，移除前二次确认，支持 Anthropic Messages、OpenAI Chat Completions、OpenAI Responses；配置 URL、首个模型、上下文/输出 token 限制、图片/推理能力和 Bearer 鉴权。编辑保留同 provider 的其他模型与高级字段；不覆盖凭据面板写入的 `auth.json`。
- 移除 provider 时清除匹配的全局默认 provider/model，保留独立凭据；成功保存/移除后刷新目录，并提示运行中的 session 重连。
- 审查 upstream `rpi-runtime` 凭据解析后确认 `auth.json` 凭据优先于 `models.json` 内联 key。为避免复制密钥和扩大备份暴露面，取消“自动迁移 inline key”的做法：编辑时保留该字段，三语界面提示其仍在 `models.json`，另存凭据优先使用。
- 配置保存调用 upstream `save_models_config`，会先做时间戳备份，并可能丢失注释和未建模 JSON 字段；该行为已写入设置说明。高级 provider/model headers、compat、cost 仍需手工编辑配置文件。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified`、本次 Rust 文件 rustfmt 检查、`git diff --check` 均通过。未运行测试、UI/真实 provider 调用；只验证 macOS 主机构建，Windows/Linux 尚未验证。


## 工作区项目信任与资源发现续片

- `app-agent` 增加 trust store 门面，未知 workspace 默认 false；聊天页通过按工作区 trust 开关将显式决定持久化至 pi-rust `trust.json`，修改后重启当前会话。
- `run_chat` 根据这项决定调用 `resolve_for_cwd` 和 `session::build`，并通过 `Args.trust_override` 固定同一信任快照供 reload 使用；信任开启时启用 pi-rust 项目默认模型/支持的项目 settings、SYSTEM.md/APPEND_SYSTEM.md、技能、模板及自动 context discovery。Windows/Unix 等配置读取都经上游 API。
- `no_extensions=true` 在信任状态下仍保持；工具 allowlist 仍由 app 设置，所有文件和命令工具继续逐调用审批。界面说明项目设置可引用其他本地路径，内容会影响模型请求和 token 用量。
- 自动 context 与用户显式选中文件若指向同一规范路径，则只使用上游已加载版本，避免重复写入 system prompt。
- 验证待本续片完成后补录；未运行测试。

## Durable 工作流与队列续片

- 普通与 fork 会话均设置 `Args.native_durable`，并将上游 `durable` 工具放入活动工具集；启动时复用 pi-rust 的 JSONL 会话后端。模型可请求上游原型支持的工作流状态/检查点/状态转换、手动队列、显式 run 观察与恢复意图。
- 扩展现有 `ApprovalTool`，使 durable 混合读写调用也必须逐次批准。卡片标明具体 pi-rust 会话 ID 的 durable 日志范围并显示完整参数；未对参数注入文件路径。审批包装器绑定到创建它的 harness；拒绝、取消和其他文件工具保持原行为。
- Material 界面以简中、繁中、英语持续披露工作流和队列中的名称、步骤、备注或文本可能随模型请求发送；审批卡说明变更保存在会话历史中，但工具不调度、执行、委托或自动重放任务，恢复请求也不证明外部操作完成。
- 上游该工具仍为实验性原型；SQLite backend 和独立 durable 历史/诊断页未启用。目标 Rust 文件 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；仍有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 提示。未运行测试、模型请求或 GUI；Windows/Linux 构建和运行未验证。

## 内嵌 pi-rust 文档查询续片

- 正常与 fork 对话将上游 `docs` 工具加入活动工具集，使用上游编译时嵌入的六类 pi-rust 指南，支持主题列表、主题查询和关键词检索；不扫描工程或用户文件，不联网。
- 所有查询逐项经过审批包装器。卡片显示主题/查询完整 JSON 和固定的“内嵌 pi-rust 文档”范围；工具参数不当作工作区路径。三语影响说明披露返回文档会进入模型对话上下文。
- 目标 Rust 文件 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 提示仍在。未运行测试、模型请求或 GUI；Windows/Linux 构建和运行未验证。

## Provider 连通性诊断续片

- 凭据设置页增加显式“测试连接”操作，复用固定 pi-rust 版本的 provider probe；仅支持 Anthropic Messages、OpenAI Chat Completions 和 OpenAI Responses。它在后台线程中 GET 模型列表 endpoint，不发送 prompt 或生成请求，并展示目标 URL、HTTP 状态、延迟和可解析的模型数量。
- 探测只使用用户当前输入框中的 masked API key，不从 auth.json 读取密钥；输入副本用 `Zeroizing` 管理。界面点击前披露 URL 与密钥发送行为；明文 HTTP 会显示 API key 不加密的警告。失败信息通用化，不把底层 provider 错误或凭据写入页面/日志。只接受带 host 的 HTTP(S) URL，拒绝 userinfo、query 和 fragment；自定义模型 URL 覆盖优先于 provider 基础 URL。切换 provider 后会丢弃迟到结果。
- 验证：`rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过。保留既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实连接请求或 GUI；Windows/Linux 构建与运行未验证。

## 原生扩展审批与工具接入续片

- `app-agent` 读取 pi-rust 原生包 registry 后，按当前 OS 动态库后缀筛选已安装产物；规范化路径并验证目录 containment、常规文件类型和 512 MiB 上限，随后以有界内存流式计算 SHA-256。registry/文件异常都会阻止加载，界面仅显示本地化通用状态。
- 设置面板显示扩展名、版本、规范绝对路径和 SHA-256；“审核并启用”后再次显示风险及完整指纹，第二次点击才写入审批。`set_native_extension_approval` 在持久化前重新枚举并校验当前 SHA-256。审批 JSON 只存精确路径与指纹；读取有 256 KiB 上限，跨进程变更用独占锁串行化。Unix 通过同目录 rename 原子替换且文件权限为 0600；Windows 替换时先移除旧文件，若进程中断则审批 fail-closed。禁用立即撤销持久审批，生效时间为下一次会话连接。
- 会话只有在项目 trust 为 true 时才读取当前已批准记录。`dev_local_only` 配合显式 `Args.extension` 防止 pi-rust 隐式扫描其他插件目录；将全局 skills 和 prompt templates 显式加入 args，维持 local-only 模式下的全局资源发现。启动后校验上游实际加载路径必须与批准列表完全一致，并再次校验文件指纹。
- 扩展注册的工具经过 app 的 `ApprovalTool` 包装，每次单独显示插件路径/指纹和完整参数。保留 read/durable/docs，使用 app 原有受控 write/edit/bash/PowerShell 适配；工具名冲突会拒绝启动。声明接管标准输入的扩展会被拒绝，因为 Material 桌面界面没有终端生命周期。普通与 fork 会话使用相同校验。扩展事件/provider/resource/renderer/action callbacks 仍是加载该原生库时一并获得权限，不受工具逐次审批包装。
- UI 的简中/繁中/英语文案说明原生插件没有沙箱，能以应用权限访问文件/网络和启动进程；session trust 与逐文件 hash 审批缺一不可。approval 不是发布者签名，也不保证代码可信；路径哈希校验与 OS 动态加载之间仍有本机并发替换的窄 TOCTOU 窗口。源码构建及扩展命令/selector/editor/input UI 已接入；撤销后即时卸载仍未接入。
- 验证：macOS `cargo check --offline --jobs 6 -p app-unified` 成功，并已更新锁文件；将再次以 `--locked` 检查最终提交状态。未运行测试、真实插件、UI 或其他平台构建。

## 原生扩展包管理续片

- 设置页新增预编译原生扩展包管理：输入包名、可选版本和可选 GitHub 仓库；确认摘要后调用固定 pi-rust revision 的 `prebuilt_extensions::install`。继续由上游验证平台清单、归档大小和 SHA-256，并写入 pi-rust 原生包注册表。
- 已安装的预编译包可在用户点击后查询最新兼容版本；查询使用上游 `latest_compatible_version`，不在启动或列表刷新时联网。明确确认后安装查到的精确版本，未启用强制降级。新增或变化的当前二进制会清除该路径的遗留批准；原样重复安装不会更改其批准。新二进制仍须在列表中单独核对路径和 SHA-256 并批准。
- 已登记包可二次确认卸载；调用上游卸载前撤销当前已批准文件。只有预编译来源显示更新检查；本地构建包仍能卸载。若注册表损坏则管理操作禁用。上游 `uninstall` 只返回退出码且将详细错误写入 stderr，Material 页只显示状态码，无法呈现具体诊断。
- 使用 app-agent 暴露窄 API，并在后台线程创建 Tokio current-thread runtime；为更新查询新增 reqwest 直接依赖，功能仍沿用固定上游实现。三语 UI 披露联网时点、哈希校验、二次确认及新二进制需单独批准。
- 另有“使用 Cargo 从 crates.io 源码构建”选项，支持可选版本，不与 GitHub 仓库覆盖同时启用。确认前展示构建脚本以当前用户权限运行、可访问文件/网络和启动进程的警告；构建成功后对新/变化文件清除路径审批，要求用户重新核对 SHA-256 并批准。
- 源码构建调用上游 `install::run_async`，在后台 worker 中经 Tokio `spawn_blocking` 调用 Cargo；失败状态只返回退出码，详细 stderr 没有结构化传到 Material，构建暂不提供取消和超时。自定义 CDN、签名校验和发布者签名验证仍未接入。预编译归档摘要不验证发布者签名；原生库仍无沙箱。
- 验证：`rustfmt --edition 2021`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）；保留既存 app-integration Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实下载、GUI 或插件加载；Windows/Linux 构建和运行未验证。

## 原生扩展 CDN 覆盖续片

- 预编译包安装表单增加可选 CDN base URL，并在安装/更新确认卡显示 CDN 覆盖值。留空使用 pi-rust 的 `cdnBaseUrl` 设置或 `RPI_CDN_BASE_URL` 环境变量。只在用户确认后联网。
- 安装与更新继续调用固定 revision 的 `prebuilt_extensions::install`，app-agent 对照上游私有 CDN resolver 实现 URL/path 校验及明确参数 > 环境变量 > pi-rust 设置的优先级，然后将规范化 URL 交给上游安装 API。manifest 仍从 GitHub 获取，归档下载先尝试受限大小/哈希校验的 CDN 传输，失败后回退 GitHub；安装 API 的详细错误仍返回 UI。上游 CDN 仅为官方 pi-rust 与 rpi-package 仓库映射归档路径，自定义 GitHub 仓库仍直接下载。Cargo `--build` 和本地 `--path` 不接受 GitHub override，CDN 不作用于源码构建。
- 安装 worker 仍先记录旧包身份，成功后撤销新身份的既有加载批准，避免新二进制自动加载。上游只返回状态码的失败诊断维持为有限错误提示；publisher signature verification、真实网络下载及取消/超时仍未接入。
- 更新需求矩阵与三语 Material 文案。定向 rustfmt、`git diff --check` 和 macOS 锁定离线 app-unified cargo check 通过；未运行测试、真实下载、GUI、插件加载或 Windows/Linux 构建与运行。

## 本地原生扩展 Cargo 项目安装续片

- 设置页可选择本地 Cargo 项目目录；选定后显示规范化路径、清空并禁用 registry version，允许包名留空让上游从 `Cargo.toml` 推导，也支持按上游参数传入包名覆盖。用户可清除目录选择并回到 crates.io 源码构建。
- 确认卡展示本地路径和单独警告，说明 Cargo 可能在该目录创建/更新 `Cargo.lock` 与 `target`，build.rs 及依赖构建脚本能以应用用户权限访问文件、网络和进程。`app-agent` 在选取和执行前重新规范化并检查目录及 `Cargo.toml`；随后通过上游 `install::run_async --path` 构建。
- 安装前后比较已安装原生扩展身份，撤销新出现/改变扩展的当前路径审批，要求用户重新查看 SHA-256 后批准。该本地目录构建自身不具备隔离或取消/超时，上游只向 UI 返回退出码，stderr 尚未结构化展示。
- 验证：目标文件 `rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；保留既存 app-integration Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实本地 Cargo 项目构建、GUI、插件加载或 Windows/Linux 构建与运行。

## 原生扩展 ask-user 对话框续片

- app-agent 从当前 `ReloadContext.action_bridge` 取得会话 `UiDialogMailbox`，以 `try_attach_with_generation` 建立唯一宿主；聊天 worker 每 100 ms 轮询，不消费 reserved request 或 external-takeover 请求。对话完成、取消、fork 切换和 worker 关闭会分别处理本地请求或 detach 当前 generation；旧 generation 不能关闭新会话的 mailbox。
- Material 聊天卡片映射上游 ask-user 确认、单选、多选和自由输入响应字段，允许取消。界面说明回答会返回给已批准且以应用权限运行的原生扩展；标题、问题、选项和描述有长度/数量边界，超出 100 项会禁用提交并要求取消。fork 与 abort 清理 UI 状态。
- 验证：目标文件 `rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；既存 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 提示保留。未运行测试、真实原生扩展、GUI、Windows/Linux 构建或运行。provider/resource/renderer metadata、扩展计划面板和终端专属组件仍未接入。

## 原生扩展命令续片

- 聊天 `Ready`/fork 事件携带当前扩展 session 的注册命令名称及说明。Material 聊天页展示参数输入、逐命令运行按钮和无沙箱权限说明。命令仅来自当前 session 的 registry snapshot，因此仍受工作区 trust 与逐文件扩展批准控制。
- `ChatClient` 将初始调用和 `selector`/`input`/`editor` 的继续或取消 payload 送至 app-agent。app-agent 按 pi-rust `CommandHandlerFn` ABI 生成 JSON 输入、回收扩展输出字符串并解析 JSON；调用在线程上运行，聊天 worker 继续轮询 ask-user mailbox。session `Arc` 与 `RegistrySnapshot` 在回调期间保持存活，不保存指针到会话之外。
- selector 支持字符串及 `{value,label,description}` 项目，最多 10,000 项并每页展示 100 项；超过上限提示截断。回调输入和输出均限制 1 MiB。文本和 markdown 消息可显示；扩展命令返回的计划面板以及 TUI 专属组件暂时只作为普通文本/JSON回退显示。
- 插件 C ABI 回调不可强制取消；关闭 chat worker 会取消本地挂起的 ask-user 请求并放弃结果接收器，仍运行的插件线程会保留其扩展 session/snapshot，直到回调返回。插件自身若无限运行，线程仍可能持续到应用进程退出。
- 独立审查未发现会阻塞集成的遗漏；明确保留上述回调不可取消及终端专属展示差异。验证：`rustfmt --edition 2021 --check`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）。既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示保留；未运行测试、真实扩展、GUI 或 Windows/Linux 验证。

## 原生扩展 provider 解析续片

- `run_chat` 现在在 provider 解析前调用 pi-rust `session::prepare_extensions`；先比对加载路径与已批准清单并重新核验审批指纹，再以相同的 extension session 调用 `provider::resolve_with_extensions`，最后把同一 prepared state 传给 `session::build_prepared`。扩展初始化不会重复执行。
- 扩展 provider manifest 对应的已认证模型进入 `AgentSession` catalog，因此聊天模型选择器可选 package/legacy plugin provider，harness 使用上游解析出的 credential-bound runtime。fork 读取当前模型 provider/id 后重新准备扩展、解析和构建，维持 fork 的模型选择并绑定自己的 extension session。
- 验证：`rustfmt --edition 2021 --check`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）；保留既存 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 提示。未运行测试、OAuth 登录、扩展 provider API 请求、GUI 或 Windows/Linux 验证。Material OAuth 账号登录/管理 UI 仍待接入。

## 原生扩展 OAuth 账号续片

- 聊天 Ready/fork 暴露当前已加载的扩展 OAuth provider 元数据和凭据存在状态；UI 只接收 provider/plugin/name/description/connected，不接收 token。Material 卡片支持连接、输入多轮授权响应、手动刷新、撤销二次确认、运行中取消和状态反馈；外部授权 URL 经过 HTTP(S) 校验并由用户点击打开。
- app-agent 在后台线程调用上游 `request_oauth_with_cancel`，session 与 registry snapshot 在回调期间保持存活。UI 取消后取消 token、丢弃结果接收器；晚到响应不会进入凭据保存路径。legacy callback 不响应 cancellation 时线程可能继续到回调结束。插件错误文本和原始 OAuth JSON 不透传到 Material。
- `credential` envelope 使用 pi-rust `config::upsert_oauth_token` 原子保存；刷新请求带上原 access/refresh/expiry，按 `replace_oauth_token_if_unchanged` 防止覆盖期间被另一个操作更新的凭据。若 provider 未轮换 refresh token，沿用原值；expiry/refresh 字段类型与上游 auth refresh 校验一致。revoke 只有收到标准 `success` 后才调用 `delete_credential`。状态页仅显示凭据是否存在，授权输入为 password field。
- 独立复核范围：普通与 fork Ready provider 清单、登录 interaction/exchange、登录/refresh credential 写入、refresh 原 token 对比、revoke success/error、本地密钥不进入事件、插件原始错误不展示、取消/关闭会话与 UI busy 状态。未发现阻塞遗漏；保留上游 legacy callback 无法强制取消的限制，以及登录后当前 provider factory 需新建/重连会话的限制。
- 验证：`rustfmt --edition 2021`（新增/修改 app-agent 和 Material UI 文件）、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）。编译先后发现并修复 `rpi-extensions` API 门面路径及内部凭据类型重导出可见性；最终检查通过。保留既存 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实 OAuth provider、GUI、Windows/Linux 构建或运行。

## 原生扩展 Material renderer 续片

- app-agent 将上游 registered Markdown、Message、Entry renderer 接到 Material 转录。Assistant Markdown 按注册顺序串联；自定义 AgentMessage 和 session custom entry 分别走 Message/Entry renderer；`text`、`lines` 结果显示为 Material 内容，缺少有效 renderer 时保留文本或 custom type 回退。
- 回调在线程上执行，session handle 在调用期间持有；最多两个批次并行，达到并发上限时安全回退到普通内容显示。逐项输入/输出最多 1 MiB，每批最多 512 项、16 MiB 请求和 16 MiB 结果。UI 通过 batch id 丢弃旧会话/旧转录结果；Markdown 处理在消息完成后进行，长历史只渲染最近 512 个可渲染项。
- 审计确认 startup/reload 的 resources_discover、skills/template loader 和 lifecycle dispatch 已由 pi-rust session 管线执行，不重复派发。`themePaths` 目前只用于上游 TUI theme registry，pi-rust 没有一般 theme ABI；Material 主题扩展仍待设计。计划/其他 TUI 专属 component 也未迁移。
- 独立复核覆盖 renderer ABI 输入输出、plugin-owned string 回收、panic/error fallback、Markdown chain、Message/Entry 回退、会话切换的 stale batch 丢弃与上限。验证：`rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）；既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 警告保留。未运行测试、真实插件、GUI 或 Windows/Linux 验证。

## TCP 远程会话客户端续片

- AI 助手页增加独立远程会话视图，基于 `RemoteDriver` 显示 assistant/thinking/tool 活动和远端扩展 ask-user 表单；可发送 prompt、abort，并设置模型、thinking level 和活动工具名。对话渲染使用上游 Material Markdown theme；远程图片当前仅显示字节数占位。
- 地址与 token 只保留在面板内存；遮蔽表单中的 token 在认证成功、断开或离开远程页后清除，握手副本使用 `Zeroizing`，仅认证失败时为便于重试继续留在遮蔽表单中。连接设置不持久化，命令和连接使用有界超时，断开会请求上游 stop_session。远端错误只映射为本地化通用消息；上游 JSONL 行解析没有帧大小上限。
- 远程令牌跟随上游 `--connect` 优先级：面板输入（非空白）优先，留空时读取 `RPI_SERVER_TOKEN` 并 trim，空白值视为未提供；两个来源均以 `Zeroizing` 进入握手，界面只显示“留空时使用环境变量”的三语提示，不展示、不持久化令牌。
- 地址为 `host:port`；本地 TCP JSON-RPC 不加密。界面始终提示令牌和会话明文传输。服务端是上游独立 `rpi-package` 的 `rpi-server` 扩展，不随本工程安装或自动启动；该扩展必须兼容本工程固定的 pi-rust revision。
- telemetry 审计记录：固定 revision 的 telemetry 只有本地 span/JSON writer、默认 no-op，未发现生产调用点、遥测端点、远程 exporter 或隐私设置；本轮不制造空操作开关。
- 独立复核范围：连接失败/超时和取消、token 清理、prompt/abort/模型/thinking/tool commands、远程扩展单选/多选/输入与取消、session 关闭、事件和文本上限、明文传输披露；未运行真实服务端或 UI，因此互操作和视觉行为尚未验证。
- 验证：macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 app-integration Android recovery dead-code 警告与 `block 0.1.6` future-incompatibility 提示。未运行测试、RPC 端点、GUI、Windows/Linux 构建或运行。

## 队列处理策略设置续片

- `agent_settings_ui.rs` 增加 steering 与 follow-up 独立下拉框，支持逐条处理和一次全部处理。读取/保存复用固定版本 `rpi-cli::settings`，写入全局 `settings.json` 的 `steeringMode` 与 `followUpMode`，并由既有设置变更通知提示聊天重连。
- `save_settings` 保留未建模的 pi 设置字段；没有修改进行中的会话策略，设置只影响之后重连或新建的会话。
- 上游能力审计：固定 revision 的 `rpi-ai::InputModality` 仅含 `Text` 与 `Image`，因此当前聊天 UI 的文本/图片输入已覆盖上游定义；不把不存在的音视频 API 记作集成遗漏。
- 独立复核覆盖设置缺省值回退、两类 queue mode、保存回读路径、错误反馈和现有会话重连提醒；未发现阻塞遗漏。
- 验证：macOS `rustfmt --edition 2021 --check runtimes/app-unified/src/features/agent/agent_settings_ui.rs runtimes/app-unified/src/features/platform/language.rs`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 通过。既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示仍存在。未运行测试、UI、Windows/Linux 构建或运行。

## 持久会话命名续片

- app-agent 适配器将 `ChatClient::set_session_name` 接到上游 `AgentHarness::set_name`，名称读取使用 `get_name`；Ready 与 fork 事件携带当前名称。统一聊天页在 session selector 下提供编辑/保存，空值用于清除。
- 名称限制为最多 128 个 Unicode 字符并拒绝控制字符。扩展对话、工具审批、会话运行和 OAuth 等忙碌状态会禁用会话选择器，因此不会在这些状态下提交改名。存储失败映射为现有本地 runtime 错误提示。
- 独立复核覆盖新建/恢复/fork 名称回读、清除名称、异步保存、失败和忙碌状态；未改动消息内容、session ID 或 history。
- 验证：macOS `rustfmt --edition 2021 --check runtimes/app-agent/src/chat.rs runtimes/app-unified/src/features/agent/agent_chat_ui.rs runtimes/app-unified/src/features/platform/language.rs`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过。保留既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、Windows/Linux 构建或运行。

## 会话树条目标签续片

- app-agent 将 `ChatClient::set_entry_label` 接到上游 `AgentSession::set_label`，并从 history snapshot 读取已有标签；条目目标同时保留原始标签用于编辑，树选择器继续显示带标签的短文本。
- Material 历史树提供标签编辑/保存。空白输入映射为移除标签；非空最多 128 个 Unicode 字符并拒绝控制字符。保存后重新加载树并保留仍存在的选择；初次加载、保存返回和历史导航都会同步对应条目的标签草稿。保存期间锁定树选择与输入，切换会话时清除状态。
- 独立复核覆盖初始加载、树选择变化、创建/清除标签、重载选择保留、导航、存储错误和会话切换；未更改消息、分支定位或其他条目。
- 验证：macOS `rustfmt --edition 2021 --check runtimes/app-agent/src/chat.rs runtimes/app-unified/src/features/agent/agent_chat_ui.rs runtimes/app-unified/src/features/platform/language.rs`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过。保留既有 app-integration Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、Windows/Linux 构建或运行。

## 系统提示资源来源续片

- app-agent 保留上游 `AgentHarnessResources.context_files`，并在资源事件投影中附加用户显式选择且加入系统提示的工作区 Markdown 路径；不改写 harness 资源集合，避免触发上游 exact-resources 模式的 restart-required 限制。
- Material 资源面板展示自动/手动加载到系统提示的文件来源，最多渲染 128 条并标明未显示数量；同时修正旧文案，准确描述当前会话资源和显式调用行为。
- 独立复核覆盖无资源时的空态、仅上下文来源、技能/模板与上下文并存、用户手选上下文去重、fork 投影，以及 exact-resources 模式下不调用 `set_resources`；不重复读取或注入上下文正文。
- 验证：macOS `rustfmt --edition 2021 --check runtimes/app-agent/src/chat.rs runtimes/app-unified/src/features/agent/agent_chat_ui.rs runtimes/app-unified/src/features/platform/language.rs`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、Windows/Linux 构建或运行。

## 全局技能与提示模板路径续片

- 设置页允许用户逐目录添加/移除额外全局技能目录和提示模板目录，并选择单个 `.md` 提示模板文件；所选目录规范化为绝对路径。保存值写入 pi-rust `settings.json` 的 `skillDirs` / `promptDirs`，清空列表会移除对应键，操作完成后触发既有重连提示。
- 固定版本的 `Settings` 能反序列化这两个字段，但上游 `save_settings` 没有写回它们。本工程新增 app-agent JSONC 更新器，只修改这两个键、兼容上游支持的 `//` 行注释、保留其他字段，并用同目录临时文件原子替换；旧 `skills` / `prompts` 别名在保存时规范化为标准字段。
- 设置解释路径读取和模型发送边界：启动会扫描所选路径来列出资源；技能说明用于模型选择，技能/模板正文仅在用户显式调用后进入会话。目录可在任意本地位置，受信任项目资源仍遵循原有 pi-rust 搜索规则。
- 独立复核覆盖添加/移除/清空路径、目录与 Markdown 文件类型、注释解析、非对象/损坏配置拒绝写入、未知字段保留、别名规范化、临时文件失败清理和重连状态；没有自动读取资源正文或发送模型请求。
- 验证：macOS `rustfmt --edition 2021 --check runtimes/app-agent/src/resource_settings.rs runtimes/app-agent/src/lib.rs runtimes/app-unified/src/features/agent/agent_settings_ui.rs runtimes/app-unified/src/features/platform/language.rs`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告保留。未运行测试、真实 JSONC 写入、GUI、Windows/Linux 构建或运行。


## 会话内资源与扩展重载续片

- 资源面板增加显式“重载技能、模板和扩展”操作，调用固定版本 `rpi_cli::session::reload_extension_resources`，仅在空闲会话执行。重载完成后 Material 列表刷新技能、模板、系统提示来源、扩展命令、OAuth provider 和模型目录。
- 重载前复核当前已加载路径、逐文件批准状态及 SHA-256 指纹；会话启动参数使用经批准的显式扩展路径及 `dev_local_only`，重载不自动扫描新的全局/项目扩展目录。项目资源信任策略沿用启动时捕获的 override。文件仍可能在预检后、上游加载前被本机其他进程替换。
- 上游重载会替换 harness 工具和 system prompt；成功后重新安装 app-agent 的逐次审批包装，并重新应用用户选择的工作区 context 文件。若恢复审批包装或 context 失败，则停止 worker，防止以未包装工具继续接收提示。
- UI 显示成功/警告/失败状态和有限诊断；无资源时仍可重载。busy 会话拒绝 reload 并清除 loading 状态。
- 独立复核覆盖空资源重载、活动 prompt/OAuth/扩展命令期间的拒绝反馈、指纹预检、旧资源保留、reload 后工具审批包装与手选 context 恢复、provider/command/resource 状态更新；未发现阻塞遗漏。残留影响限于本机进程可在指纹预检后、上游原生插件加载前替换文件的短暂竞态。
- 首次 `cargo check` 发现 Ready 事件移动了后续仍需使用的 context 路径与 extension command 列表，修正为启动事件投影时克隆；最终 macOS `cargo check --locked --offline --jobs 6 -p app-unified`、定向 `rustfmt --edition 2021` 与 `git diff --check` 通过。保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告；未运行测试、GUI、真实扩展、Windows/Linux 构建或运行。

## 全局默认思考级别设置续片

- Material 设置页新增 pi-rust 全局默认思考级别选择，覆盖 `off`、`minimal`、`low`、`medium`、`high`、`xhigh`、`max`，并提供“使用 provider 默认”以删除 `defaultThinkingLevel`。能在目录中找到默认模型时，选项按该模型的上游支持级别过滤。
- 读取/保存使用固定版本 `rpi-cli::settings`；保存经上游 JSON 合并逻辑保留其他未知字段。大小写不敏感识别已存在值；未知值会显示原值，直到用户手动选择，避免加载设置时覆盖它。
- 默认值按上游规则应用于保存的默认模型；受信任项目设置可覆盖它。设置仅在重连或新建会话后生效，既有会话仍由聊天页的会话内思考级别控制。三种语言的描述、保存反馈和重连提示已更新。
- 独立复核覆盖模型支持级别筛选、provider 默认清除、未知历史值保留、设置保存/回读、项目覆盖与活动会话边界。验证：定向 `rustfmt --check`、`git diff --check` 和 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI 或 Windows/Linux 构建与运行。

## Harness 自动重试策略续片

- Material 设置页提供自动重试开关和三个整数参数：最大重试次数、指数退避基础延迟、累计 agent 延迟上限。重试次数限制在 0–64 以保证上游 `1u64 << attempt` 位移安全，延迟单位为毫秒且要求非负整数；保存后重连或新建会话生效。
- 独立复核发现固定版本的上游 `save_settings` 没有序列化 `retry`。app-agent 复用已有 JSONC 解析及同目录原子替换，仅更新 `retry.enabled`、`retry.maxRetries`、`retry.baseDelayMs`、`retry.maxAgentDelayMs`，原有 `retry.provider` 子字段会保留。上游 `RetrySettings::retry_policy()` 已将这些设置接入 `AgentHarnessOptions.retry`，自动重试只针对上游判定为 retryable 的 assistant 错误。
- 独立复核覆盖默认值读取、非对象/损坏配置拒绝写入、数值解析失败、64 次位移上限、provider 子字段保留、禁用重试及新旧 session 生效边界。JSONC 注释会在局部更新时标准化移除，其余配置字段值保留。
- 定向 rustfmt、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 警告仍在。未运行测试、UI 或 Windows/Linux 构建与运行。

## Harness 自动上下文压缩策略续片

- Material 设置页加入自动 compaction 开关、`reserveTokens` 和 `keepRecentTokens` 两个非负整数项；描述区分自动压缩与聊天页现有手动压缩。
- 固定版本 `save_settings` 不会写回 `compaction`，app-agent 复用 JSONC 局部原子更新器写入三项字段，保留 `modelOverrides` 等现有值。上游 session builder 将 settings accessor 的结果传入 AgentHarness，后者在 token 估算达到模型窗口减去 reserve 的阈值时自动压缩；设置保存后重连或新建会话生效。
- 独立复核覆盖默认策略、非负输入、预算超过模型窗口、关闭自动压缩、保留其他 compaction 字段与手动压缩入口。定向 rustfmt、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；既有 Android recovery dead-code 和 `block 0.1.6` future-incompatibility 警告仍在。未运行测试、UI 或 Windows/Linux 构建与运行。

## 流式响应静默超时续片

- Material 设置支持使用 pi-rust 默认值 300 秒，或保存自定义非负秒数；0 表示禁用流式字节静默检测。说明明确这是连续无数据时长，而非整次请求总时长。
- 固定版本 `settings::save_settings` 会写入 `streamIdleTimeout`，因此无需应用侧 JSONC 更新器。`build_prepared` 的显式参数优先于设置文件；未配置时由上游采用 300 秒。保存值对重连或新建会话生效。
- 独立复核覆盖缺省/自定义/禁用值、无效及溢出输入、参数优先级、设置读取回显和保存后重连提示，未发现阻塞问题。定向 `rustfmt --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、UI 或 Windows/Linux 构建与运行。已提交并推送为 `7bed4667`。

## Thinking token 预算设置续片

- 设置页为 `minimal`、`low`、`medium`、`high`、`xhigh` 和 `max` 增加独立 token 预算项。留空采用 pinned pi-rust 的默认预算；xhigh/max 只有在模型支持对应 thinking level 时才会用到。
- pinned `build_prepared` 将设置传给 provider；Anthropic budget-based reasoning 会依思考级别调整请求 token ceiling，provider 也可忽略不适用的预算。已核对 upstream `save_settings` 未写 `thinkingBudgets`，应用侧将只改六个已建模字段并保留同一对象中的未知字段。
- 独立复核覆盖六字段读回/保存、空白默认、0 和溢出输入、同对象未知字段保留、非对象配置拒绝写入及重连提示，未发现阻塞问题。定向 rustfmt、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、GUI 或 Windows/Linux 构建与运行。JSONC 注释在写入时会被标准化移除。

## HTTP 连接池空闲超时设置续片

- Material 设置支持恢复 pi-rust 默认 300000 毫秒、输入自定义非负毫秒数或输入 0 禁用连接池空闲回收；说明将它与流式响应静默超时及整次请求超时区分。
- 上游 `save_settings` 会写入 `httpIdleTimeout`，`Settings::http_idle_timeout_ms()` 将非负整数或 `disabled` 解析成毫秒/0，provider HTTP builder 在 client 构造时应用该值。保存后需重建 provider/client 才会影响请求。
- 无法解析的历史值保留在输入文本中；保存时拒绝写入，用户可以纠正值或选择恢复默认。独立复核覆盖缺省/自定义/禁用、无效历史值、负数/溢出输入、保存与 provider 重建生效边界，未发现阻塞问题。定向 rustfmt、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、GUI 或 Windows/Linux 构建与运行。

## 2026-11-15 pi-rust global CDN default
- Added the global `cdnBaseUrl` Material setting alongside the per-operation install/update override. Precedence is per-operation value, then `RPI_CDN_BASE_URL`, then saved setting; blank clears only the saved setting.
- The Material form uses the app-agent URL validator aligned with the pinned resolver and shows localized validation feedback in simplified Chinese, traditional Chinese, and English. CDN scope and GitHub manifest/archive fallback behavior are documented. The setting save itself performs no network request.
- Independent review confirmed the pinned settings serializer persists/removes `cdnBaseUrl`, and invalid URLs cannot enter the install/update confirmation flow. Targeted `rustfmt --check`, `git diff --check`, and macOS `cargo check --locked --offline --jobs 6 -p app-unified` passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, or Windows/Linux builds were run.

## 2026-11-15 pi-rust local resource management
- Added a Material local snapshot manager for project/global package, skill, and extension scopes. It maps list, inspect, install, update, reinstall, remove, and recover to the pinned `resource_management::run` JSON v1 protocol through a hidden mode in the app executable, isolating stdout from the UI process.
- Mutations show scope, identity, source and destination and require a per-operation confirmation. The panel discloses that upstream has no file-diff preview; operations are bounded local snapshots with no network, build, native loading, or hot apply. Existing upstream leases and bounds remain in force; a live pi-rust host lease rejects mutations so users can close the session and retry.
- Independent review covered argument construction, scope/path confirmation, stale selection reset, active-host lease conflicts, bounded JSON parsing, and the separation between snapshots and native extension approval; no blocking issue remained.
- Targeted rustfmt, `git diff --check`, and locked offline macOS app-unified binary cargo check passed. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, actual resource writes, or Windows/Linux builds were run.

## 2026-11-15 pi-rust durable status and queue view
- Added a Material current-session workflow/queue panel. It invokes the registered app-agent approval-wrapped `durable` tool with fixed read-only `{"action":"status"}` arguments, so the existing one-call approval flow remains in force. The view renders workflow name/status/reason, steps, queue item text/status, lane, and revision; labels and statuses are available in Simplified Chinese, Traditional Chinese, and English.
- The view invalidates cached results on session reconnect, fork, compaction, history navigation, and unrelated durable approvals. A request generation discards late snapshots from an earlier branch. It uses a bounded-height scroll area and exposes no mutation controls. Paginated execution history/diagnostics and optional SQLite storage remain outstanding.
- Targeted rustfmt, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, or Windows/Linux builds were run.

## 2026-11-15 pi-rust extension capability inventory
- Added a collapsed Material view of the active session's loaded native extension filenames and aggregate registered tools, commands, CLI flags, shortcuts, event handlers, resource/prompt/result hooks, providers, OAuth providers, and renderers. The snapshot is refreshed on session start, fork, and `/reload`; filenames are capped and stripped of control characters.
- The inventory is observational and invokes no plugin callback. The pinned merged registry does not associate every registration with an owning file, so the UI intentionally reports aggregate counts rather than claiming per-extension attribution. Loader warnings, invocation history, theme resources, and current-session live unload remain outstanding.
- Targeted `rustfmt --edition 2021 --check`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS. Existing Android recovery dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, real plugin, or Windows/Linux builds were run.

## 2026-11-15 pi-rust durable execution history
- Added a Material execution-history pager over the pinned public `DurableService::execution_page` API. Each page has a separate approval card containing the exact operation and cursor; the history read path does not widen the model-facing `durable` tool schema. Cursors deserialize to the upstream scope-bound type, and upstream validates that the captured lane/history/control scope still matches.
- The view displays proven run summaries, sequence positions, records scanned, and the count of candidate runs that cannot be proven on the current branch. It does not infer a total or latest run. A per-view generation discards late pages after reconnect, fork, compaction, navigation, or durable mutation approvals. Each upstream page scans at most 64 records; optional SQLite and a separate diagnostics surface remain open.
- Targeted rustfmt, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI, or Windows/Linux builds were run.

## 2026-11-15 pi-rust Material chat themes
- Reused the pinned upstream theme registry for global, trusted-workspace, and extension `themePaths` resources. The Material chat page lets users select a theme for pi-rust Markdown output; the app-level System/Light/Dark preference remains independent. Theme discovery refreshes on session start, fork, and `/reload`.
- Theme names and JSON are bounded to 32 entries and 128 KiB per file. Only regular non-symlink files are read; file paths are not exposed to the UI. Invalid JSON is selectable and reports a localized fallback to the Material chat palette.
- The selected Markdown theme is saved in the existing cross-platform UI preferences and restored when it is discovered on a later chat session. The Material selection remains independent from the app's System/Light/Dark appearance; an unavailable saved theme is retained and reported while rendering falls back to Material.
- Targeted `rustfmt --check`, a three-locale key audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed for the persistence follow-up. No tests, GUI, file-theme runtime, or Windows/Linux builds were run. Theme discovery diagnostics remain open.

## 2026-11-15 pi-rust HTTP proxy setting
- Added the saved `httpProxy` setting to Material Agent Settings. Validation uses the pinned pi-rust HTTP client-builder API without making a request; protocol-specific proxy environment variables keep upstream precedence.
- The URL field hides credentials by default. The UI notes that credentials are stored in the pi-rust settings file and that the app must restart because upstream applies this setting through process environment variables. Blank input clears the saved value.
- Validation: targeted `rustfmt --check`, a seven-key three-language audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, proxy connection, or Windows/Linux builds were run.

## 2026-11-15 pi-rust Bash command prefix setting

- Added the saved `shellCommandPrefix` setting to Material Agent Settings. The pinned `rpi-cli` passes it to `BashToolOptions.command_prefix`, and the Bash tool prepends it to each command. Changes apply to a reconnected or new session.
- The multiline field can be cleared and allows upstream-supported content; it rejects NUL because process arguments cannot contain it. The UI warns that the value executes with each individually approved Bash call. It does not enable Bash or change the existing approval gate.
- Added Simplified Chinese, Traditional Chinese, and English labels, impact notice, saved status, and validation error.
- Validation: targeted `rustfmt --check`, `git diff --check`, a six-key three-language audit, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android recovery dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI interaction, Bash execution, or Windows/Linux builds were run.

## 2026-11-15 pi-rust theme discovery diagnostics

- Retained directory diagnostics from upstream `ThemeRegistry::discover` and added app-agent diagnostics for theme files skipped because they are non-regular, too large, or cannot be inspected, opened, or decoded as UTF-8. Diagnostics travel with Ready, resource-reload, and fork events.
- The Material theme panel displays the current session's bounded discovery diagnostics. Entries remove control characters and are capped at eight entries of at most 512 characters. Failed theme JSON parsing/conversion now returns the pinned upstream reason to the panel, bounded to 512 characters, before falling back to Material.
- Validation: targeted `rustfmt --check`, `git diff --check`, a three-language localization audit, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android recovery dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, filesystem failure injection, GUI, or Windows/Linux builds were run.

## 2026-11-15 macOS pinned screenshot Spaces behavior

- The unified screenshot page already opened the preview in a cross-platform always-on-top egui viewport. Added a macOS AppKit adapter that configures its native window to join all Spaces and full-screen Spaces, remain stationary, and stay visible when the main application deactivates, preserving the former `OSXSnapPinWindowManager` behavior.
- The adapter matches the localized viewport title, retries until the native window appears, and resets its configured state when the pinned viewport closes. Other platforms retain the egui always-on-top behavior.
- Validation: targeted Rust formatting, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No GUI or live Spaces/focus behavior was exercised; Windows/Linux builds and runtime behavior were not verified.

## 2026-11-15 pi-rust native extension tool activity diagnostics

- Added a bounded Material history for native extension tool calls in the active chat session. Each record moves through approval-pending, running, denied/cancelled, or completed/failed states and reports execution duration after approval. The approval wait is excluded from the duration.
- The view retains at most 64 recent records and displays only the sanitized tool name, state, and duration. It does not copy arguments, tool output, credentials, file paths, or extension fingerprints. History resets when a new session is ready or a fork replaces the active session; resource reload keeps the current session history.
- Only tool calls routed through the app's explicit approval wrapper are recorded. Direct extension commands, OAuth interactions, renderer callbacks, lifecycle/event hooks, and loader warnings remain outside this activity view. The history is in-memory UI state and is not a persistent diagnostics store.
- Independent review covered extension-only observer wiring, approval rejection, cancellation, execution success/failure, session/fork reset, resource reload retention, bounded entry count, and secret-free fields. `rustfmt --edition 2021 --config skip_children=true`, `git diff --check`, a three-language key audit, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed on macOS. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, real extension calls, GUI, or Windows/Linux builds were run.

## 2026-11-15 pi-rust per-request timeout

- Added an optional positive seconds setting in Material Agent Settings. Empty input clears the preference and keeps pi-rust's 600-second default. The setting is stored in the existing cross-platform UI preferences because the pinned pi-rust `settings.json` has no request-timeout field.
- Passed the saved value as `Args.timeout` to both ordinary and fork session builders. Saving marks the running chat as needing reconnect; a new or reconnected session receives the new value. Existing active session requests keep their captured timeout.
- Added Simplified Chinese, Traditional Chinese, and English labels, explanation, validation, save result, and persistence error state. The UI distinguishes total request time from stream-idle and HTTP-pool-idle timeouts.


## 2026-11-15 pi-rust app-level system prompt

- Added a Material Agent Settings field persisted in OSXUtility's cross-platform UI preferences because the pinned pi-rust settings schema has no app-level prompt key. Blank clears it; inputs over 4096 UTF-8 bytes or containing NUL are rejected.
- The prompt is appended after upstream prompt composition and explicitly selected workspace context, preserving upstream `APPEND_SYSTEM.md` discovery. Normal startup, successful `/reload`, and fork startup apply it. Re-appending the exact configured suffix is idempotent across reload. Saving a changed value requests reconnect; new/reconnected sessions use it.
- The three-language UI explains that the text is sent with model requests. Validation: targeted Rust formatting, three-language key audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds were run. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.


## 2026-11-15 pi-rust defaultTools

- Added a Material Agent Settings selector backed by upstream `Settings.default_tools`. The upstream default keeps every available built-in tool enabled; a custom list filters the upstream built-ins in ordinary and fork sessions. PowerShell appears only on Windows.
- The app preserves per-call tool approvals. Native extension tools remain governed by explicit extension approval, and OSXUtility's extra `ls`/`grep`/`find` helpers remain available because they are not part of upstream `defaultTools`. Unknown names in an imported list are retained when the user edits the known built-in selection.
- Targeted formatting, a three-language key audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds were run. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.


## 2026-11-15 pi-rust defaultTools and Bash prefix runtime wiring

- The approved app-owned Bash tool now receives the saved `shellCommandPrefix`. The settings UI had persisted this upstream field already, but the custom app tool constructor bypassed upstream `bash_options()`; this closes that runtime gap without changing the per-call approval gate.
- `defaultTools` now selects the pinned upstream built-in tool set for ordinary and fork sessions. Verification confirmed OSXUtility's extra `ls`/`grep`/`find` helpers and explicitly approved native extension tools remain on their separate policies.


## 2026-11-15 pi-rust base system prompt override

- Added a 4096-byte app-level base-prompt override in Material Agent Settings and cross-platform UI preferences. It maps to `Args.system_prompt`; blank restores upstream prompt selection. The shared preferences file limit is 64 KiB to accommodate JSON escaping for both app prompt fields.
- Startup and fork pass the override to pi-rust; `/reload` uses the captured args. Upstream `APPEND_SYSTEM.md` discovery remains active because `append_system_prompt` stays unset, and selected workspace context plus the app-level additional prompt are appended afterward. Tool approvals are unchanged.
- Targeted formatting, an eight-key three-language audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds were run.


## 2026-11-15 pi-rust usage detail fetch

- The chat usage expander now has an explicit load action for the upstream `/usage` details: cumulative input/output tokens, the active lane, history leaf, and current operation/run ID.
- `app-agent` exposes this through a request-ID-tagged event and reads `AgentSession::total_usage` plus `snapshot` only after the user asks. The UI shows loading/failure states, drops stale responses after session or usage changes, and localizes all labels in simplified Chinese, traditional Chinese, and English.
- The scan does not run for every usage refresh, which avoids adding a full-history scan to normal chat completion. The run ID comes from pi-rust's session snapshot; no provider credentials or prompt content are included.
- Targeted formatting, three-language key audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds were run. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.


## 2026-11-15 pi-rust `@file` text attachments

- The Material composer now accepts explicitly selected UTF-8 text files alongside the existing image flow. It shows each file name and size, allows removal, and includes the file contents in the user message before the typed prompt for both direct sends and steering/follow-up queue submissions.
- The UI caps text attachments at 32 files, 1 MiB per file, and 8 MiB total; it rejects non-regular files, invalid UTF-8, and NUL. File contents remain in memory only until send/queue acceptance or session switch. The localized disclosure says the content is sent to the selected model.
- Reads are size-bounded even if the file grows after its initial metadata check. These UI caps are stricter than the pinned CLI `@file` reader, which has no corresponding size bound.
- Targeted formatting, a four-key three-language audit, `git diff --check`, and locked offline macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, or Windows/Linux builds were run; existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.


## 2026-11-15 pi-rust resource discovery switches

- Added persisted three-language Material settings for `no_skills`, `no_prompt_templates`, `no_context_files`, and `no_themes`; ordinary and fork sessions pass all four settings to the pinned pi-rust Args. Changed settings request chat reconnect; failed saves restore the previous preferences.
- The existing workspace trust gate still disables project context files for untrusted workspaces. `no_context_files` controls upstream automatic context discovery; user-selected workspace context remains a separate explicit app flow. Disabling custom themes leaves built-in themes available.
- `rustfmt`, `git diff --check`, and `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. A targeted three-language key audit passed. No tests, GUI, or Windows/Linux builds were run. Existing Android recovery dead-code and `block 0.1.6` future-incompatibility warnings remain.

## 2026-11-15 pi-rust 临时会话

- 会话选择器新增临时会话入口，映射固定版本 `rpi-cli::Args.no_session`。上游在该标志下优先选择内存 `InMemorySessionStorage`，会话 ID 为固定字符串 `ephemeral`，不写入 pi-rust JSONL 会话历史。
- Material 界面保留已保存会话切换及显式导出；临时会话显示内存保存提示，并隐藏重命名、fork、累计历史用量及 durable 工作流/历史入口。普通工具仍按原有逐项授权规则运行，授权后仍可修改文件。该模式关闭本工程的 native durable 扩展，避免将固定会话 ID 绑定到持久化工作流记录。
- 临时目标在 Ready 和设置重连后保持为临时模式；后端拒绝临时会话 fork。会话列表操作可切回已保存会话。
- 验证：定向 `rustfmt --check`、三语键存在性核对、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、模型请求或 Windows/Linux 构建与运行。

## 2026-11-15 pi-rust extension SetStatus

- Material 聊天现在显示当前已批准扩展通过 upstream `SetStatus` 写入的状态文本。app-agent 复用现有 100 ms 扩展对话轮询，以 mailbox revision 检测更新；内容去除控制字符并限制为 1,024 字符，不保存扩展 key 或状态文本。状态事件发送成功后，app-agent 调用宿主提供的通用唤醒回调；Material 宿主绑定 egui `request_repaint`，因此空闲界面也会及时刷新，app-agent 不依赖 egui。
- 状态只在当前运行时显示；新会话、重连和 fork 会清除旧状态。插件更新会覆盖或清除同一 key；状态值为空时从显示中移除。新增标签支持简中、繁中和英语。
- `UiComponent`、扩展 loader/callback 的完整 diagnostics 仍待接入。增加唤醒回调后，定向 Rust 格式检查、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；无新增错误。检查仍有既存 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、扩展回调或 Windows/Linux 构建。

## 2026-11-15 pi-rust extension SetEditorText

- Material 输入框现在消费当前扩展会话的 `SetEditorText` mailbox，按上游 FIFO 顺序应用 replace/append；追加时按上游规则去除旧草稿末尾空白并插入一个分隔空格。新草稿会请求输入框焦点。
- `autoSendMs` 创建倒计时，倒计时期间显示剩余秒数和取消按钮；文本变化或键盘输入会取消自动发送，保留草稿。切离聊天子视图或 Agent 页面也会取消倒计时，并在返回聊天时提示草稿仍保留。只有聊天可见、会话空闲且普通发送路径可用时才自动提交，并沿用现有消息/附件发送通路。会话停止、切换或 fork 时清除倒计时，避免旧会话草稿被发送到新会话。
- 每个 100 ms 轮询最多向 UI 转发 16 项，单条及合并草稿最多 65,536 个字符；超限条目被拒绝并显示三语提示。超过平台可表示范围的自动发送延时会保留草稿但要求手动发送。草稿仅暂存内存，用户提交后使用正常聊天路径并进入会话历史。
- 定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；构建保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、实际扩展回调或 Windows/Linux 构建。


## 2026-11-16 pi-rust `UiComponent`

- app-agent 现在在既有 100 ms 扩展轮询中读取 `ExtensionStatusMailbox::panels()`，按 revision 变化发送快照并唤醒 Material 宿主。每个快照最多展示 128 个面板、累计内容不超过 1 MiB；重新验证上游 spec、过滤控制字符，超限或无效面板会被省略并显示三语提示。
- Material 聊天按上游槽位绘制 footer 卡片、占用左右栏位的 sidebar 和锚定于聊天内容区的被动 overlay。保留排序、九点锚定、边框、宽高、`minScreenWidth`、偏移、显隐及 warning/error 文本高亮；侧栏收起时确保正文至少保留 48 个字符列宽。扩展提供的标题和内容作为纯文本，不执行标记或命令。
- 定向 rustfmt、`git diff --check` 与锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。构建保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、实际扩展回调或 Windows/Linux 构建。

## 2026-11-18 Material 聊天键盘输入

- 聊天输入框获得焦点且发送按钮可用时，Cmd/Ctrl+Enter 会提交当前文本和受支持附件；普通 Enter 保留多行编辑。空输入时 Up/Down 浏览当前加载会话最近 100 条用户消息，单条最多 256 KiB、合计最多 2 MiB，超限消息略过；Down 回到原草稿。文本编辑、会话切换、fork 和发送会重置历史游标。
- 追加 Material composer 的 pi-rust 编辑器操作：Ctrl+A/E 跳至当前行首/尾，Alt+Left/Right 按词移动，Ctrl+D 删除光标后的字符或选区，Ctrl+J 插入换行；Ctrl+K 删除至行尾，Ctrl+U 删除至行首，Ctrl+W/Alt+Backspace 删除前一单词，Alt+D/Alt+Delete 删除后一单词；Ctrl+Y 恢复最近一次删除，紧接着 Alt+Y 可轮换到下一条并替换前次 yank。连续 kill 会按方向合并。Ctrl+] 后输入字符可跳到下一处匹配，Ctrl+Alt+] 跳到上一处匹配。最多 64 条、总计 1 MiB、单条 256 KiB；超过单条上限的删除会保留原文。暂存区不写入系统剪贴板或会话记录；kill ring 为空时 Ctrl+Y 仍交给 egui 原生撤销/重做处理。快捷键仅在 composer 获得焦点且可编辑时处理，三种语言都有提示。
- Ctrl+D 精确映射为 egui 原生 Delete，Ctrl+J 映射为 Enter，保留多行 TextEdit 的选区、跨行连接和撤销行为；Ctrl+- 与 Ctrl+R 映射为 egui 原生撤销和重做；Ctrl+PageUp/Down 按 10 个逻辑行移动并夹紧目标列；所有事件映射都会移除紧随其后的关联文本事件，避免重复插入。
- 验证：定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、Windows/Linux 构建或运行。自定义键位配置及其余 TUI 编辑器组件仍待迁移。

## 2026-11-19 durable SQLite contract review
- Inspected the pinned pi-rust checkout at 668d7d7b570954715f7781bf22e005ad83d51b2e. rpi-harness exposes durable-sqlite as opt-in; the app does not enable it.
- Session::set_durable_writer installs a capability but does not replace standard SessionStorage writes. Explicit append_*_to_durable calls do not update default in-memory/session storage, so attachment alone is not JSONL dual-write or recovery integration.
- Keep SQLite open until canonical history, JSONL compatibility, replay/recovery, session switch/fork behavior, existing-session migration, and retention are designed together. No upstream session-storage source was modified in this batch.

## 2026-11-19 pi-rust Double-Esc Material 设置

- Agent Settings 按上游设置 API 保存 `doubleEscapeAction`：`tree`、`fork`、`none`，缺省 `tree`；保存提示要求重连聊天生效。简中、繁中、英语均有文案。
- Material composer 仅在会话空闲可操作、输入框聚焦且无文本/附件、无审批或扩展/OAuth 对话时处理无修饰键 Esc；沿用现有会话树/分叉动作和上游 500 ms 窗口。按上游行为计入重复按下事件，并按顺序处理同一帧内多次 Esc。egui 没有逐事件时间戳，因此 UI 停顿超过窗口后合并输入帧时可能与上游逐事件计时不同。
- 独立源码复核发现并修正逻辑修饰键匹配会把 Shift/Alt 误当成 Esc，以及同帧按键只用布尔值丢失第二次的问题。一次 `app-unified` locked/offline macOS-target Cargo check 初次暴露面板加载模型 `String` 被当成 `Option<String>` 的类型错误；修正后重跑通过。定向 Rust 2021 `rustfmt --check` 和 `git diff --check` 通过。未运行测试、Windows/Linux target 编译或桌面按键验证。

## 2026-11-19 pi-rust `rpi.pet` Material 状态卡

- Material 聊天识别当前已批准扩展通过 `SetStatus` 发布的 `rpi.pet` v1 JSON。原始值限制为 16 KiB；严格核对版本、字段和字段类型，并限制名称、caption、hint、meter 字符数。无效、未知版本或未知字段继续显示既有通用状态文本，合法 pet 数据则由状态卡呈现，其他 key（包括 `voice`）仍保留在通用状态行。
- 卡片使用应用 Material surface，显示动物、名称、用户/宠物发言者、caption、hint、连续语音/暂停状态及情绪；聆听/回答表情以 320 ms 节拍更新，思考 meter 动画。状态只在当前会话内存中保留，并在 Ready、fork 和停止客户端时清除；没有写入会话历史或导出。
- 新增简中、繁中、英语文案。`layout=work` 在宽度不低于 760 egui 点时将转录与宠物卡并排显示；窄窗口继续堆叠显示。卡片仍作为聊天内容中的独立状态区呈现。
- 含布局改动的定向 `rustfmt --check`、`git diff --check` 和锁定离线 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、插件、真实语音、Windows/Linux 构建或运行。

## 2026-11-19 扩展 loader 诊断接入审计

- 当前 Material 已显示加载扩展名称/能力数量，并渲染固定版本 `ExtensionStatusMailbox` 的 `UiComponent`。这些能力没有替代 loader 诊断：ABI 不匹配、跳过插件及未接入注册槽位的 warning 无法从当前 app API 取回。
- 固定 `rpi-cli` checkout `668d7d7b570954715f7781bf22e005ad83d51b2e` 的 `session::prepare_extensions` / extension loader 使用 `NullDiagnostics`；OSXUtility 调用 upstream `prepare_extensions`，没有注入 diagnostics sink 的参数。修改 loader 或替换其加载责任之前，需要明确审批、resource lease 和 session 生命周期的兼容边界。
- 本轮只审计，没有改代码或运行测试。loader diagnostics 仍为未迁移项；需上游增加可注入/可取回的有界诊断接口，或设计并审查应用自有 loader 接缝。

## 2026-11-19 pi-rust `EditorChange` Material 桥接

- 固定上游 `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e`（MIT）的 TUI 按编辑器变化分发 `EditorChange`，payload 为 Unicode 字符数、是否为空和来源 `user`/`extension`；无订阅者时跳过 dispatch。本次将同一事件接入 egui + Material composer，且只向已注册监听器发送，不传草稿内容。
- UI 对用户输入发送 `source: user`；扩展设置草稿和主机发送后/队列接受后的清空发送 `source: extension`。编辑器基线在 session Ready 与目标切换时复位，避免旧会话内容被新 session 收到。UI 只向 app-agent 命令队列投递事件，回调在 session worker 上分发。
- 验证：定向 Rust 2021 rustfmt、`git diff --check` 与 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；未运行测试、扩展回调、GUI 或 Windows/Linux target 构建与运行。

## 2026-11-19 durable history 与 loader 续审

- Batch 18 复核确认 durable SQLite 仍只提供 journal-frame 能力，没有与应用 canonical JSONL 对齐的会话身份、parent/fork lineage、迁移/replay/export、rebind 和 retention/deletion 契约；本批未启用 sidecar，避免建立平行历史。
- 固定 pi-rust `prepare_extensions` 仍使用 `NullDiagnostics`，返回的 `PreparedExtensions` 隐藏 lifecycle 字段。直接调用低层 loader 会绕开 resource preflight、扩展审批及 lease 管理；本批未绕过该边界。待上游可注入的有界诊断接口或经过设计的维护 loader seam。

## 2026-11-19 slash command autocomplete 续审

- 固定 pi-rust TUI 的 `/` 自动补全涵盖内建命令、扩展命令与资源命令。本工程普通 prompt 的 `send_prompt` 与扩展命令的 `invoke_extension_command` 使用不同派发通道；只加 autocomplete 建议会把 slash command 当普通 prompt 发送，因此没有单独移植建议列表。需要设计并复核建议来源、命令派发与普通 prompt 分流后再迁移。

## 2026-11-19 原生扩展命令运行记录

- Material activity 卡现显示直接 extension command callback 的名称、成功/失败和耗时；命令名剔除控制字符并限长，命令记录最多 64 条，不存 callback 参数、输出、凭据或文件路径。保留原 approval、dispatch、keepalive 与 extension session 行为。
- Loader diagnostics 仍未迁移：固定 pi-rust `prepare_extensions` 使用 `NullDiagnostics` 且隐藏 resource lease/lifecycle 状态；绕过它调用低层 loader 会跳过预检或重复注册。安全接入仍需要上游 diagnostic sink/read seam。
- 实现提交 `597ee458`；本批 app-unified macOS host Cargo check、定向 Rustfmt 与 `git diff --check` 通过，未运行测试或扩展运行时 UI 验收。

## 2026-11-19 Batch 21 slash extension-command autocomplete

- Material Agent composer now shows prefix suggestions from the current registered native extension-command list, capped at 50. Up/Down selects and Tab inserts the canonical `/name` and a separating space. Sending an exact registered `/name args` uses the existing `invoke_extension_command` callback with the same JSON `{command,args}` shape as the extension-command card. Unknown slash input and drafts with image/text attachments remain on the normal model prompt path; extension editor auto-send explicitly bypasses slash dispatch.
- This slice does not cover pi-rust built-in `/help`, `/clear`, `/exit`, `/model`, `/context`, or discovered skill/template commands; their Material action mapping remains open. The app already uses canonical upstream JSONL session storage, so no duplicate session history was added.
- The new labels are available in Simplified Chinese, Traditional Chinese, and English. Targeted Rust 2021 `rustfmt --check`, `git diff --check`, and locked/offline macOS host `cargo check` passed. No tests, GUI, extension runtime, or Windows/Linux target validation was run.

## 2026-11-19 Batch 22 slash dispatch continuation

- Material Agent now maps `/clear`/`/new`, `/exit`/`/quit`, `/model`, `/context`, and `/session` to existing session/model/resource/window UI routes; registered extensions, prompt templates, and skills use their existing dispatch methods. Model lookup only switches a unique exact model ID; unmatched input opens the existing selector without query prefill.
- Exact `/help`/`/?` and other unimplemented pinned built-ins show a three-language notice rather than being sent to the model. Pinned built-in names/aliases are reserved before extension and resource matching. The complete help catalog and remaining `/history`, `/provider`, `/thinking`, `/tools`, `/reload`, export/share/fork/tree and other actions remain open.
- This is a bounded slice, not complete pi-rust UI feature parity. Rust 2021 formatting and whitespace checks passed; locked/offline macOS host `app-unified` check is documented in Batch 22 planning. No tests, GUI, extension callback runtime, or Windows/Linux target validation was run.

## 2026-11-19 Batch 33 Material `/help`

- Pi Material `/help` 和 `/?` 现在列出已接入的本地命令以及当前会话中的扩展、提示模板和技能；支持简中、繁中、英语。动态命令名限制为白名单字符、80 字符，单类最多 32 项；只显示名称，不渲染插件描述。未接入 Material 的 pi-rust 命令不列为可用项。
- 锁定离线 macOS host Cargo check、定向 Rustfmt、8 键三语静态检查、差异及 planning 校验通过；未运行测试或 GUI。

## 2026-11-19 Batch 34 Material `/reload`

- Pi Material `/reload` 接入既有 `reload_resources` 请求并展开 Resources 状态面板；空闲条件复用 `can_manage_turn`，忙碌时显示现有 idle-only 提示，已有重载时只显示 spinner。Resources 按钮和 slash 命令共用启动函数。
- 定向 rustfmt、本地化静态检查、差异及 planning 校验通过；锁定离线 macOS host Cargo check 通过并保留既有警告。未运行测试、GUI 或实际扩展重载。

## 2026-11-19 Batch 38 Pi Material 图片预览

- 本地聊天附件和远程 assistant 图片块现在使用共享异步预览解码器，在转录中展示缩略图；加载、解码失败、格式不支持和超限状态使用三语本地化文案。流式 assistant 图片在消息结束后才开始解码。
- 仅请求当前可见图片；单图输入不超过 8 MiB，远程转录最多保留 16 MiB 图片源数据；宽高不超过 4096、缩略图不超过 512×384，worker 请求队列最多 2 项，单缓存最多 64 条、16 个纹理。流式期间只保留远程图片大小，assistant 消息结束后才保留原图。GIF 使用首帧；保留已有 5 MiB 单附件、16 MiB 总附件限制和 PNG/JPEG/GIF/WebP/BMP 格式支持。
- 复用已锁定的 image 0.25.10 `image_capture` alias 及其已统一的五种格式特性；workspace 其余 image 0.24.9 依赖不变。
- 验证范围、构建结果与平台限制见本批 planning 记录。未运行测试、GUI 或 Windows/Linux 构建与运行。

## 2026-11-19 Batch 39 Material `/provider`

- 聊天新增 `/provider` 斜杠路由、帮助目录和自动补全。无参数打开活动模型选择器；若模型目录为空，则打开 Provider 设置。
- `/provider <id>` 仅从当前会话模型目录解析 ID，并依次偏好当前模型、保存的 Provider 默认模型和首个已加载模型。模型切换事件成功后才保存全局默认 Provider/模型；保存失败会报告当前会话仍已切换。
- `/provider add|new` 与 `/provider remove <id>` 转到现有 Provider 设置页，继续沿用设置页的变更和移除确认流程，不从聊天命令直接修改配置。
- 限制：不识别显示名/别名；remove 目标没有预选。三语文案和设置页导航均已接入。
- 验证：定向 Rust 2021 rustfmt、三语文案键静态检查、`git diff --check`、planning validator 及锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、真实 Provider 切换或 Windows/Linux target 构建。

## 2026-11-19 Batch 40 Material `/settings` 与 `/images`

- `/settings` 路由到现有 Agent Settings 页，不直接改配置；`/images` 提供默认可见、当前聊天面板级的缩略图显示开关。取消不改变状态，应用后显示当前可见/隐藏结果。
- 隐藏预览时保留 transcript 图片数量及原始附件，不调用 `ImagePreviewCache::show`，因此不会新排队缩略图解码。新增帮助、自动补全和三语界面文案。
- 验证：定向 Rustfmt、9 键三语静态检查、差异与 planning 检查、锁定离线 macOS host `app-unified` Cargo check 通过，保留既有 dead-code 与 `block 0.1.6` 警告。未运行测试、GUI、Windows/Linux 构建或交互验证。

## 2026-11-19 Batch 41 Material `/tools`

- `/tools` 在当前会话中提供 `read`、`bash`、`edit`、`write`、`docs` 五项上游内置工具的 Material 批量选择、应用与取消；后端保留 selector 之外所有当前活动工具及既有审批包装。
- 运行期间通过“转向”或“后续”提交纯 `/tools` 会打开选择器，不进入模型队列；带附件时仍按原逻辑排队。
- 已接入 `/help`、自动补全与简中、繁中、英语状态文案。Exact-resource setter 错误作为本地化保存失败显示；当前 Material 会话不 seal exact resources。
- 验证：定向 Rust 2021 `rustfmt --check`、11 个新增三语键唯一性检查、`git diff --check`、planning 校验及锁定离线 macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android recovery dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI 或交互验证；Windows/Linux target 与运行时未验证。

## 2026-11-19 Batch 42 Material `/hotkeys`

- `/hotkeys` 以 Material Markdown 卡显示当前实际支持的发送、编辑器和命令/工作区文件补全快捷键，内容复用现有简中、繁中、英语说明；加入 `/help` 和自动补全。
- 会话运行中，纯 `/tools`、`/images`、`/help`、`/hotkeys` 经“转向”或“后续”按钮处理，不进入模型队列。`/tools` 只更新当前活动工具集合并保留现有审批包装，其他三项打开本地 UI。带附件时保留原排队流程；模型、Provider、会话和设置命令仍不绕过原 busy 限制。
- 验证：定向 Rust 2021 `rustfmt --check`、新 key 三语静态审计、`git diff --check`、planning 校验及锁定离线 macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI 或交互验证；Windows/Linux target 与运行时未验证。

## 2026-11-19 Batch 43 Material `/scoped-models`

- `/scoped-models` 打开 Material 多选器并读写 pinned pi-rust `settings.scoped_models`。选择项保存为 provider-qualified `provider/model`，可区分跨 Provider 的同名模型；旧的裸 model id 会按当前目录展开，未匹配的历史项会保留到用户明确清理范围。
- Ctrl+P 仅在聊天输入框聚焦且会话可切换模型时消费；按当前已认证模型目录顺序循环配置范围。当前模型若在范围外会追加到循环序列，确保下一次按键进入范围。切换沿用会话 `set_model`，不改写默认模型；空范围循环完整目录。
- 纯 `/scoped-models` 在运行期间从“转向/后续”按钮进入本地选择器；带附件时不改变原有排队行为。帮助、自动补全、选择器与快捷键说明提供三语；读取/保存失败时保留原配置。
- 验证：定向 Rust 2021 rustfmt、三语键静态审计、`git diff --check` 和锁定离线 macOS host Cargo check 通过；保留既有 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、Windows/Linux target 或交互验收。

## 2026-11-19 Batch 44 Material `/history`

- 新增 `/history [older|newer|latest]`：基于当前已加载分支移动转录视口；不修改消息列表、会话或树分支。运行中纯命令可本地执行，带附件仍沿用队列路径。加入帮助、自动补全和三语用法/描述。
- 独立复核确认 egui 滚动偏移会按内容范围夹取；older/newer 请求暂时关闭 stick-to-bottom，用户离开底部后后续帧保持当前位置。会话/分支加载、新消息及清空会话仍请求跳到最新位置。
- 定向 rustfmt、三语 key 检查、`git diff --check`、planning validator 和锁定离线 macOS `app-unified` host Cargo check 通过；无测试、GUI 或 Windows/Linux 验证。

## 2026-11-19 Batch 46 Material model picker search

- Added a filter field to the existing Material model popup. It matches the display label (`name · provider/id`) and has localized hint/no-result text. Slash help now shows `/model [provider/model|search query]`.
- `/model` clears the filter and opens the popup; an unmatched or ambiguous query prefills it and focuses search. Unique exact model IDs retain the direct switch behavior. Provider picker entry clears stale search. Selecting any model uses the existing session setter and does not persist a new default.
- Locked offline macOS host Cargo check, focused Rustfmt, three-language key audit, planning validation and diff check passed. No tests, GUI or Windows/Linux target verification were run.

## 2026-11-19 Batch 53 Material `/login [provider]`

- `/login` opens Agent Settings' existing API credential interface. `/login <provider-id>` reuses the current session's OAuth Begin/interaction flow for a loaded OAuth provider, or preselects a known API provider in the masked credential field. URL opening, authorization input, and credential saving remain explicit user actions in Material.
- API keys are not accepted as slash arguments or written to command detail/session content. Multiword arguments show a safety message; unknown single-token provider values are not echoed. Bare `/login` opens Settings even before a model session is ready; provider-specific actions require an idle, ready session. Attachment-bearing queue submission does not enqueue `/login` as a model prompt.
- Upstream: pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Focused Rust 2021 formatting, seven three-language localization/placeholder checks, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android integration/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain.
- No tests, desktop GUI, actual OAuth authorization, or Windows/Linux target/runtime validation were run. The terminal's hidden `/login <api-key>` shortcut remains intentionally unavailable; API keys use the masked Settings field.

## 2026-11-19 Batch 54 Material `/logout [provider]`

- Bare `/logout` opens Agent Settings' existing credential selector and removes nothing by itself. A one-provider argument is matched case-insensitively. A connected OAuth provider opens the current revoke confirmation; a matching saved API credential uses the existing asynchronous credential-removal action after settings have loaded.
- Unknown or unsaved provider targets are not echoed and receive a three-language warning. Multiword arguments show usage. Slash commands with attachments are handled locally and never enter the prompt queue.
- Added three-language help and autocomplete. Upstream: pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Validation is recorded in Batch 54 planning. Tests, GUI, OAuth network behavior, and Windows/Linux validation were not performed.

## 2026-11-20 Batch 55 Material `/import [session.jsonl]`

- Material chat now imports a Pi JSONL session through a native picker or typed path. app-agent stages the source, locks and validates recovery pairs, checks for a stable history snapshot, preserves session identity/lineage/metadata, rejects duplicate IDs, publishes through the canonical `JsonlSessionRepo`, then returns the imported ID. The UI restarts through its normal session-resume path so runtime resources and extensions are rebuilt together.
- The action is idle-only, including during OAuth, tool approval, and extension dialogs; it rejects attachment-bearing invocations so a session switch cannot silently discard them. Errors are generic/localized and do not reveal the selected path. Help and command autocomplete include `/import`.
- Adapted from pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (0.24.0, MIT); retained upstream license and notice are under `LICENSES/third-party/`. Validation and platform limits are recorded in Batch 55 planning.
- Tracked source-family inventory after this Rust module: 741 Rust, 553 JavaScript/TypeScript, 229 PowerShell, 3 Python, 4 shell, 1 CMD/BAT, and no Swift/C# files. These include upstream and support sources, not a migration percentage; full parity and legacy cleanup remain open.

## 2026-11-20 Batch 56 Material `/share`

- Added `/share` to Material slash dispatch, built-in help, autocomplete, and three-language UI text. It prepares Markdown from the persisted current entry chain in app-agent, matching the upstream user/assistant formatting and excluding recovery-copy messages, tool output, and unsent composer attachments.
- The disclosure states that saved assistant thinking content and tool-call names are included. Persisted user/assistant text is prepared locally; neither the slash command nor opening the dialog sends it. GitHub upload requires a separate button click.
- The dialog offers local clipboard copy and a distinct “Upload GitHub Gist” action. The user must click the upload action before `gh gist create --filename session.md -` runs. The disclosure says GitHub's default Secret Gist is not private and anyone with the URL can view it. This behavior is confirmed by the [GitHub CLI manual](https://cli.github.com/manual/gh_gist_create) and [GitHub Docs](https://docs.github.com/en/get-started/writing-on-github/editing-and-sharing-content-with-gists/creating-gists).
- The feature-local worker uses fixed arguments, a 90-second timeout, bounded stdout capture, URL-host validation, suppressed stderr, a hidden Windows console, and automatic clipboard fallback on failure. The transcript is not written to diagnostics. `gh` is absent on this host, so actual gist creation/fallback could not be exercised.
- Validation: focused Rust 2021 formatting and `git diff --check` passed. The first Cargo command rejected Gradle-only `--no-parallel`; the corrected locked offline macOS host check is recorded in Batch 56 planning. No tests, GUI, network upload, Windows/Linux target build, or runtime verification were performed.
- Current source-family inventory: 742 Rust, 553 JavaScript/TypeScript, 229 PowerShell, 3 Python, 4 shell, and 1 CMD/BAT source; Swift and C# are at zero. Counts include upstream and support code and are not a migration percentage; legacy parity and cleanup remain open.

## 2026-11-20 Batch 59 Material thinking visibility

- Reconciled an outdated command-gap note: Material already maps `/thinking` and `/think` to the supported-level selector/direct level setter. The missing parity was pi-rust's persisted `hide-thinking` display setting.
- app-agent now keeps typed Thinking content when projecting JSONL history and live assistant updates. Material renders it in a separate labeled block and shows/hides it without changing assistant answer text or deleting session content; thinking-only assistant history is retained.
- The localized checkbox reads trusted `.rpi/settings.json` before global Pi settings and defaults to visible when unset. Changes update an existing trusted project override; otherwise they save globally and do not create project settings just for this display preference.
- Validation: focused Rust 2021 `rustfmt --check`, `git diff --check`, exact three-language key audit, constructor/event reference audit, and locked offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android recovery/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain.
- No tests, desktop GUI/runtime, Windows/Linux target build, or cross-platform behavior verification were performed.

## 2026-11-20 Batch 72 Material pi-rust model-cycle keybindings

- Material now reads the pinned pi-rust `settings.keybindings` entries for `app.model.cycleForward` and `app.model.cycleBackward`, supporting string, string-array, and null/empty-array semantics. Default bindings match the upstream platform defaults; malformed non-empty values preserve defaults.
- Added previous-model cycling over the existing scoped authenticated model list. Existing focus/idle/popup gating and active-session model switching remain in place. `/hotkeys` renders the resolved forward/backward bindings in Simplified Chinese, Traditional Chinese, and English, including disabled state; fixed Ctrl+P claims were removed from scope text.
- Keybindings load once at the Material chat panel's first display. Egui does not expose a non-macOS Super modifier; such overrides fall back to the default. External keybinding edits made after load take effect after app restart.
- Focused formatter, plan validation, `git diff --check`, and locked offline macOS host Cargo check passed after a first compile caught and then fixed `E0716`. No tests, GUI/runtime, or Windows/Linux target validation was performed.
- Current tracked source-family inventory: Rust 757, JS/TS 553 (including `.mjs`), PowerShell-family 228, Python 3, shell 4, CMD/BAT 1, Swift/C# 0. Counts include upstream/support files and are not a migration percentage; broader feature parity and legacy cleanup remain open.


## 2026-11-20 Batch 76 Material pi-rust model selector keybinding

- Material chat reads `app.model.select` from the pinned pi-rust `settings.keybindings`; upstream default Ctrl+L opens the existing searchable model picker. Valid shortcut strings and arrays override the default. Explicit null or an empty array disables it; malformed non-empty values preserve the default.
- Selection runs only while the composer is focused, the session can change models, a model is available, and no blocking selector/dialog is open. The shortcut is consumed before model cycling when both settings conflict. `/hotkeys` displays selection and cycle bindings in all three UI languages.
- Corrected an existing parser edge case: a non-empty array with no string entries no longer acts like an explicit unbinding.
- Upstream: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in `LICENSES/third-party/`. Focused Rust formatting, planning validation, `git diff --check`, and locked offline macOS host Cargo check passed with existing Android/Homebrew dead-code and `block 0.1.6` future-compatibility warnings. No tests or runtime/UI verification were performed.


## 2026-11-20 Batch 77 Material pi-rust thinking-level cycle keybinding

- Added `app.thinking.cycle` support to the chat keybinding loader, using upstream Shift+Tab by default and honoring configured string/array/null/empty behavior. The shortcut runs only in a focused, idle chat with blocking selectors closed.
- Cycling follows the current model's supported thinking-level order, wraps to the first after the last, and selects the first when the current value is absent. Empty lists and unchanged single-level cycles do not issue a setter request. Successful requests use the existing pending indicator; failures use the current chat runtime error.
- `/hotkeys` reports the selected thinking-cycle binding in all three UI languages. Shortcut conflicts resolve in the order model selection, model cycle, thinking cycle.
- The upstream `app.thinking.toggle` action separately writes per-session `display.hide_thinking`; Material currently has global/project `hide_thinking_block`, so it remains open for session metadata migration. Upstream revision is the already recorded `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Focused Rust formatting, planning validation, `git diff --check`, and locked offline macOS host Cargo check passed with existing Android/Homebrew dead-code and `block 0.1.6` future-compatibility warnings. No tests or runtime/UI verification were performed.

## 2026-11-20 Batch 78 Material pi-rust thinking visibility toggle

- Added pinned upstream `app.thinking.toggle` with Ctrl+T default and the existing configurable string/array/null/empty keybinding semantics. The shortcut toggles the effective thinking visibility only while the composer is focused and blocking overlays/OAuth are closed; it remains usable during streamed responses.
- app-agent loads `display.hide_thinking` into Ready and forked-session events, stores changes through the pi-rust AgentSession value API, and deletes overrides through `SessionValueWriter` tombstones. This preserves JSONL append-only storage and resume behavior.
- Material applies session override > trusted project default > global default > visible. The existing preference checkbox remains the default editor; the UI identifies active overrides and offers reset-to-default. `/hotkeys` includes the resolved binding in all three languages; shortcut conflict priority is model select, model cycle, thinking cycle, then thinking toggle.
- Focused Rust formatting, `git diff --check`, plan validation, independent review, and locked/offline macOS host `app-unified` `cargo check` passed. Existing Android/Homebrew dead-code warnings and `block 0.1.6` future-incompatibility notice remain. No tests, GUI/runtime, or Windows/Linux target verification were performed. Details: `documents/planning/2026-11-20-rust-migration-batch-78-pi-thinking-toggle/`.

## 2026-11-20 Batch 79 Material clipboard image paste

- Added configurable pinned pi-rust `app.clipboard.pasteImage` bindings (Ctrl+V; Windows also Alt+V), localized `/hotkeys` help, and background bitmap-to-PNG conversion using the existing clipboard image reader. Valid images stage in the current draft; text fallback is inserted at the editor selection and never triggers sending.
- Clipboard image staging reuses the existing 4-image / 5 MiB each / 16 MiB aggregate attachment limits. Send and queue actions wait for the asynchronous clipboard read. Finder alias and Explorer CF_HDROP clipboard file lists, and pasted image paths, remain unsupported by this Material path.
- Upstream is `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in `LICENSES/third-party/`.
- Focused Rust 2021 rustfmt, planning validation, `git diff --check`, independent review, and locked offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed. The check retained pre-existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings. No tests, GUI/runtime, or Windows/Linux target build or runtime validation was performed. Details: `documents/planning/2026-11-20-rust-migration-batch-79-pi-clipboard-image/`.
- Implementation commit `e07561e5` was pushed to `origin/main` and confirmed present after a fresh fetch.

## 2026-11-20 Batch 80 Material clipboard file images

- Added bounded native macOS Finder alias and Windows CF_HDROP readers to the Batch 79 worker. Text clipboard paths follow the pinned pi-rust parser behavior for a single path, quoted/escaped multiple paths, and newline-separated paths; mixed or unsupported path lists are preserved as prompt text.
- File-picker and clipboard image paths now use the same bounded reader. Whole image lists are attached only when every path is a supported image and the complete batch fits the current count/byte limits; otherwise the source paths remain text with the existing attachment warning. No new crate was added; app-unified enables the existing `windows` crate's `Win32_System_DataExchange` feature.
- Focused Rust 2021 formatting, `git diff --check`, planning validation, and locked offline macOS host Cargo check passed. The Windows CF_HDROP call signatures/features passed an offline compile probe with the pinned `windows` 0.48 crate. Full Windows Cargo check could not run because `x86_64-pc-windows-msvc` std is not installed; Linux std is also absent. No tests, runtime clipboard access, or GUI validation were performed.
- Implementation commit `60da6965` was pushed to `origin/main` and confirmed after a fresh fetch.

## 2026-11-20 Batch 81 Material external editor

- Added configurable pi-rust `app.editor.external` (Ctrl+G default) to the Material composer and `/hotkeys`. It uses `RPI_EXTERNAL_EDITOR` > `VISUAL` > `EDITOR`, launches the executable directly without a shell, and uses platform fallbacks: Notepad on Windows, a new waiting TextEdit instance on macOS, and `nano` on Linux.
- Draft editing runs in a worker with a secure temporary Markdown file and a 16 MiB input/output cap. The Material UI remains active; results return only to an unchanged draft in the same session. Attachments remain untouched, and nothing is sent automatically. A changed session or draft discards the result.
- Review confirmed the settings override forms follow the existing parser, the configured executable is not interpreted as shell syntax, failure/nonzero exit leaves the draft intact, temporary data is removed when the worker exits, edited output must be valid UTF-8, and editor callbacks are marked as ordinary editor changes rather than extension edits. Linux without a terminal and non-blocking GUI editor commands require a configured waiting editor wrapper.
- Focused Rust formatting, `git diff --check`, planning validation, and locked offline macOS host `cargo check --jobs 6 -p app-unified --bin osxutility-unified` passed with existing Android/Homebrew dead-code and `block 0.1.6` future-compatibility warnings. No tests, GUI, actual external editor launch, or Windows/Linux target/runtime checks were run.
- Upstream reference: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in `LICENSES/third-party/`.

## 2026-11-20 Batch 83 Material follow-up keybinding

- Material now honors pinned pi-rust `app.message.followUp` overrides and defaults (Alt+Enter; Windows also Ctrl+Q). It sends while idle and queues a follow-up while a response is running, using existing Material submission paths and guards.
- `/hotkeys` reports the effective binding in Simplified Chinese, Traditional Chinese, and English. Shortcut events are consumed before multiline editing so Alt+Enter does not insert a newline.
- Focused Rust formatting, `git diff --check`, independent review, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI/runtime, or Windows/Linux target/runtime validation were performed.
- Upstream reference: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in `LICENSES/third-party/`. Details: `documents/planning/2026-11-20-rust-migration-batch-83-pi-followup-keybinding/`.

## 2026-11-20 Batch 84 Material dequeue action

- Material now honors pinned pi-rust app.message.dequeue (Alt+Up; Windows Alt+Q), including settings.keybindings overrides, a queue-card Restore to draft action, and localized /hotkeys help in all three UI languages.
- Drained steering then follow-up messages are prepended to the current draft in upstream order, and all queued image payloads are restored. Restored images are never truncated; if their count or bytes exceed the ordinary composer limits, send and queue stay disabled until the user removes enough images.
- app-agent now returns the complete queued text and image payload only for explicit dequeue; ordinary queue refreshes remain count-only. Empty and failed queue restores have separate UI outcomes.
- Focused Rust formatting, git diff --check, independent review, and locked offline macOS host cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified passed. Existing Android/Homebrew dead-code and block 0.1.6 future-incompatibility warnings remain. No tests, GUI/keyboard interaction, or Windows/Linux target/runtime validation were performed.
- Upstream reference: bigfish1913/pi-rust commit 668d7d7b570954715f7781bf22e005ad83d51b2e (MIT), already recorded in LICENSES/third-party/. Details: documents/planning/2026-11-20-rust-migration-batch-84-pi-dequeue/.
- Batch 84 commit 8468655bbe0db6f2d51348f5270ef2c894af132c is pushed and verified on origin/main.

## 2026-11-20 Batch 87 Material tool output panels

- app-agent now preserves persisted ToolResult entries, tool identity, arguments, sanitized text/images, Markdown opt-in, and success/error status. It forwards live start/update/end events so results appear during execution.
- The Material transcript shows a compact preview by default; configurable `app.tools.expand` (Ctrl+O) toggles all tool outputs and saves `display.tool_outputs_expanded` per session. Labels and help text cover Simplified Chinese, Traditional Chinese, and English.
- Ordinary tools replace partial output snapshots. Bash updates also carry the complete output captured so far, so each update replaces the prior snapshot; completion keeps the streamed display when present and otherwise uses the final result. Historical arguments are recovered by matching tool-call IDs. ANSI sequences and control characters are removed before display.
- Independent review covered ordering around streamed assistant text, multiple tool IDs, persisted-history refresh, per-session restore/fork, failed preference writes, shortcut conflicts, and Bash-vs-ordinary update semantics. Focused rustfmt, `git diff --check`, planning validation, and locked offline macOS host Cargo check passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI/runtime, or Windows/Linux target validation were run.
- Specialized Bash terminal rendering, edit diff panels, plan/todo aggregators, and other remaining TUI-only tool components are still open parity work. Upstream remains `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), with license/notice recorded in `LICENSES/third-party/`. Detailed plan: `documents/planning/2026-11-20-rust-migration-batch-87-pi-tool-output/`.
- Post-push source audit corrected the Bash merge rule: pinned `rpi-tui::BashExecutionComponent` explicitly documents full snapshots and replaces displayed output on every update. Corrective commit `4b510438` changes Material to replace snapshots and retain streamed output on completion; both commits were fetched and verified on `origin/main` without rewriting the earlier commit.


## 2026-11-20 Batch 88 Material Bash execution metadata

- Bash tool cards now retain structured exit code, failure kind, nested output-truncation flag, and full-output path from live updates, completion events, and persisted session history. Command failure, cancellation, timeout, and shell/tool failure labels are localized in all three UI languages.
- Nonzero exit codes are shown; the output path is shown only when the upstream truncation flag is true and is sanitized before display. The UI never opens or reads the temporary output file. Missing or unknown detail fields leave the generic tool status intact.
- Locked offline macOS host app-unified Cargo check, focused rustfmt, planning validation, and `git diff --check` passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings remain. No tests, GUI/runtime, or Windows/Linux target validation were run.
- Specialized Bash terminal controls, elapsed-time display, and output-file availability remain open parity work. Details: `documents/planning/2026-11-20-rust-migration-batch-88-bash-panel/`.
- Batch 88 implementation commit `d12358f3d46aece2b9036c74fb8f1c5ad3289c70` is pushed and verified on `origin/main`.


## 2026-11-20 Batch 89 Material Bash command summary

- Collapsed Bash tool cards now show a selectable monospace command preview derived from the existing arguments. ANSI/control characters are removed, whitespace is collapsed to one line, argument JSON over 64 KiB is skipped, and the preview is capped at 240 Unicode characters. Expanded cards continue to show the full original argument JSON.
- The command label is localized in Simplified Chinese, Traditional Chinese, and English. Live updates preserve a previously parsed preview if a later argument snapshot is incomplete.
- Focused rustfmt, planning validation, `git diff --check`, and locked offline macOS host app-unified Cargo check passed with existing Android/Homebrew dead-code and `block 0.1.6` future-incompatibility warnings. No tests, GUI/runtime, or Windows/Linux target validation were run.
- Details: `documents/planning/2026-11-20-rust-migration-batch-89-bash-command-sum/`.
- Batch 89 implementation commit `16fbcd04729b66354d7df613f4a84d4e9fbc4706` is pushed and verified on `origin/main`.

## 2026-11-20 Batch 94 Material plan/todo summary

- Added one current Material panel for plan and todo summaries. Successful `plan_mode_start`, `plan_mode_complete`, and `todo` results update it in place; failed or malformed tool results remain ordinary tool cards. Valid `/plan` extension messages update the same panel and suppress their duplicate command output.
- Session startup, compaction, tree navigation, and fork restore the latest `plan-mode`, `todo`, and legacy `todo-state` records from the active tip ancestry, replayed by sequence. Successful plan/todo tool-result history is folded into the summary instead of rendering duplicate cards.
- Plan text is limited to 32 KiB and 256 lines; todo lists are limited to 200 rows, 2 KiB per label, 32 bytes per status, and 64 KiB aggregate text. Plan details and todo rows scroll within capped Material areas. Labels are localized for Simplified Chinese, Traditional Chinese, and English.
- Focused formatting, `git diff --check`, and locked offline macOS host `cargo check -p app-agent -p app-unified --locked --offline` passed. Existing Android/Homebrew dead-code and `block 0.1.6` future-compatibility warnings remain. No tests, GUI interaction, or Windows/Linux target/runtime validation were performed. No commit or push was created.
- Upstream reference: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Details: `documents/planning/2026-11-20-rust-migration-batch-94-pi-plan-todo/`.

## 2026-11-21 Batch 132 Provider aliases and loader diagnostics status

- Material `/provider` resolves exact IDs first, then unique case-insensitive IDs, then exact/unique case-insensitive built-in display names and configured `models.json` provider names. Multiword names are accepted. Ambiguous IDs or aliases show candidate IDs and do not switch models or persist defaults. Model preference still follows current session, saved default, configured default, then first available model; exact provider IDs take precedence when IDs differ only by case.
- The pinned extension `ProviderManifest` contains no provider display-name field; extension providers remain addressable by ID. No package-name alias is inferred because the upstream manifest does not define a provider-to-package display label.
- Revalidated the loader path: app startup, fork, and reload use `prepare_extensions_with_diagnostics`; `ExtensionDiagnosticBuffer` limits history to 32 entries of 512 characters, and Material chat renders warning/unsupported details in a dismissible diagnostics card. This is distinct from SQLite durable journaling and broader per-extension/callback diagnostics, which remain open.
- Validation: `rustfmt --edition 2021 --config skip_children=true --check` on the changed Rust modules, `git diff --check`, a static check for the help syntax and all three ambiguity translations, and locked/offline macOS `cargo check --jobs 6 --target x86_64-apple-darwin -p app-unified -p app-agent` passed. Existing Android recovery/Homebrew dead-code warnings and the `block 0.1.6` future-incompatibility notice remain. No tests, GUI, actual provider switch, or Windows/Linux target/runtime checks were run.
