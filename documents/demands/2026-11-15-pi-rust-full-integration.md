# pi-rust 全功能接入需求

日期：2026-11-29

## 来源与接入约束

- 上游：<https://github.com/bigfish1913/pi-rust>
- 当前固定版本为 `v0.33.0`（`77d6bc3a551bcc14506c7904e4f447ca357d797f`）。Rust edition 2021，上游最低 Rust 版本 1.88。
- 2026-11-29 更新了 11 个上游 crate 和本地 `rpi-cli`。Material 会话启动和分支沿用当前用户的 AgentHome。扩展诊断回调与新版清理跟踪同时保留。CLI 宿主登记和生命周期统计共用工作区的 `rusqlite 0.39.0`，读取计数时检查转换范围。macOS 进程枚举使用锁定的 `cc`。早期条目中的旧提交记录各次功能核对的基线。[版本与验证记录](../loggers/2026-11-23-upstream-update-sync.md)
- Material 快照管理继续复用上游 `rpi resource` 的 JSON v1 参数与结果。远程聊天可追加已保存的助手消息，沿用已完成消息的预览大小限制。
- 许可证：MIT。上游 `LICENSE` 与 `NOTICE` 随本工程保留于 `LICENSES/third-party/`。
- 允许更新上游 pin，但每次更新须核实 API、许可证、变更和三端构建影响。
- 依赖解析兼容项：pi-rust 精确固定 `globset 0.4.15`；本工程 YARA-X 路径原先解析到 `ignore 0.4.34`，其 globset 约束无法与该 pin 共存。当前将 `ignore` 收敛到 pi-rust 上游 lockfile 使用的 `0.4.23`，须随构建和安全更新复核。

## 总体目标

将 pi-rust 的库、会话运行时、工具、扩展和 CLI 用户能力接入 OSXUtility 的 Rust 应用。所有交互呈现在既有 egui + Material 风格界面内；TUI 的编辑器、Markdown、转录和组件行为改造成统一 UI，而不是另开一个终端主界面。Windows、macOS、Linux 的能力差异按编译目标和运行时探测展示；保持简体中文、繁体中文、英语三种界面语言。

执行命令、写入或编辑文件、加载外部扩展、连接远程服务等操作，接入时必须使用明确的目标范围、预览和逐项授权；不能因为模型要求就静默执行。API 凭据不得出现在界面日志、活动历史或导出内容中。

## 上游功能映射

| 上游 crate / 功能面 | 需要接入的能力 | OSXUtility 界面或服务 | 当前进度 |
|---|---|---|---|
| `rpi-ai` | Anthropic 和 OpenAI-compatible provider、流式响应、模型/API/输入模态与兼容设置、thinking token budgets、HTTP pool idle timeout、usage | 模型配置、对话流、模型能力及用量展示 | 模型目录、provider 请求解析、文本/图片输入对话、会话内模型切换和消息数/token/费用汇总已接入；缓存/未缓存 token 与缓存命中率明细可展开查看，六级全局 thinking token budgets 与 HTTP pool idle timeout 可在 Material 设置编辑。固定 revision 的 `InputModality` 仅有 text/image，当前没有音频、视频或其他输入模态 API |
| `rpi-runtime` | provider/model catalog、配置与凭据读取、provider 解析和绑定 | 设置页、凭据存储、provider 状态与模型选择 | 目录、默认模型、已保存凭据管理、会话 provider 解析及已认证模型切换已接入；自定义 provider/model 三协议表单和按工作区显式信任的项目模型设置已接入；设置页可显式测试受支持 provider 的模型列表 endpoint |
| `rpi-agent` | agent loop、工具调用、事件、hooks、queue/steer/follow-up、thinking level、取消 | 会话视图、事件流、思考级别、工具审批、取消与排队操作 | 持久聊天、assistant 文本流、图片输入、会话内模型和 thinking level 切换、取消、上一轮重试、含图片的 steer/follow-up、待处理队列显示与清空、逐项批准工具调用已接入；工具结果保留在历史并实时呈现，含错误状态、参数、文本/图片、按会话保存的展开状态和 `app.tools.expand` 快捷键；普通及 Bash 工具部分结果都按最新快照覆盖，Bash 完成时保留已显示的流式输出；Bash 卡片还显示结构化失败原因、非零退出码和截断状态，并仅在截断时显示上游完整输出路径；全局默认 thinking level、自动重试/压缩和 steering/follow-up 队列 drain 策略均可配置；其他 host hooks 尚未接入 |
| `rpi-tools` | `read`、`write`、`edit`、`bash`、`grep`、`find`、`ls`、Windows PowerShell、执行环境与输出边界 | 受授权工作区约束的工具面板、变更预览、命令确认及结果视图 | `read`、`ls`、`grep`、`find`、`write`、`edit`、`bash` 已接入；Windows 构建另提供 PowerShell。文件操作限制在用户选择的工作区并逐项批准，审批参数上限 256 KiB。命令在工作区目录启动且逐项批准，但不受工作区沙箱约束，可访问其他文件/网络；Bash 默认超时 120 秒 |
| `rpi-durable` | durable journal domain/storage，SQLite 可选后端 | 会话内可审查的手动工作流/队列工具与本地日志 | 上游实验性 durable 工具已加入普通及 fork 会话；每次调用（包括读取）先逐项批准，完整参数写入审批卡，日志随当前会话持久保存。支持工作流状态、步骤检查点、暂停/恢复/完成/失败、手动队列、显式 run 状态与恢复意图；不调度、不执行、不委托、不自动重放。Material 已提供逐次审批的当前状态/队列视图和当前分支的执行历史分页；SQLite 后端与独立诊断视图仍未接入 |
| `rpi-harness` | JSONL 会话持久化/恢复、branches/lanes、compaction、queue、resources、skills、templates、context | 会话列表、分支、压缩、待处理消息队列、资源/技能/模板与上下文管理 | 全局 JSONL 持久化、最近会话恢复、多会话列表/新建/切换、会话重命名、独立会话 fork、token/费用汇总、显式及自动压缩、历史树浏览/定位与条目标签编辑、对话导出、steer/follow-up 队列、技能/模板浏览与显式调用、额外全局资源路径管理、系统提示上下文文件来源展示、会话内实时重载已接入；用户可选择工作区内 Markdown 技能/模板/上下文文件，所选上下文加入系统提示；自动项目资源发现仅在工作区显式信任后启用；设置可分别关闭技能、提示模板、上下文文件和自定义主题加载，并应用于普通/fork 会话；设置页支持最多 4096 字节的应用级附加系统提示，保存在本工程跨平台 UI 偏好中，并在上游提示及选定工作区上下文之后加入；全局默认 thinking level、自动 retry policy/compaction policy、stream idle timeout 与队列 drain 策略可配置 |
| `rpi-extensions` | 本地 Rust 插件加载、工具/provider/event/resource/renderer/lifecycle 扩展 | 扩展清单、信任/启停、能力声明和诊断 | 设置页支持预编译、crates.io Cargo 源码和用户选定本地 `--path` 安装；按平台检查预编译更新、确认卸载，并按文件展示 SHA-256 后独立批准；仅在工作区已明确可信时加载批准文件，关闭自动目录扫描；插件工具逐次展示参数并审批；插件 ask-user mailbox 映射为 Material 确认/选择/输入卡片；命令支持 Material 参数调用及 selector/input/editor 续接；当前/fork 会话用扩展感知 resolver 注册已批准 provider；OAuth 支持多轮 begin/exchange 交互、刷新及二次确认后的服务端 revoke，token 仅由后台写入本机凭据库；Material 转录调用 Markdown、Message、Entry renderer 并显示文本/行输出；skills/template 资源发现及 lifecycle 钩子由上游 session 管线执行。renderer 回调在后台线程运行，单请求/响应上限 1 MiB、每批最多 512 项及 16 MiB，流式消息完成后映射，较早的长历史项和 TUI 专属组件仍有差异。原生插件无沙箱、能以应用权限运行，注册钩子及其他能力可能自动执行；pi-rust 全局、受信任工作区及 extension themePaths 主题文件已在聊天页选择并作用于 Markdown，解析失败会回退到 Material，且不覆盖应用级系统/浅色/深色偏好；Material 当前会话显示已加载扩展及注册能力数量，并保留最近 64 次原生扩展工具调用的审批状态和执行耗时；该诊断不保存参数、结果或凭据。loader warning/unsupported diagnostics 已在 app 启动、fork、reload 通过有界 sink 接入 Material；逐扩展归属及完整 callback 诊断仍缺少。撤销文件审批会通知当前进程内活跃 Material 会话；忙碌请求/扩展调用处理到安全边界后，先失效旧快照/ActionBridge，再按新审批集重载。已启动的原生回调可继续到返回并持有库句柄；撤销后的扩展集无法重载时会失效旧注册表与 ActionBridge 并结束该聊天会话 |
| `rpi-plugin-sdk` | 稳定 C ABI、插件开发协议与可选 provider helper | 扩展 ABI 兼容及管理 | 已通过上游加载器接入固定 ABI 的工具注册适配、会话级 ask-user mailbox、命令回调/Material 交互适配、provider/model 解析和 OAuth manifest/action；当前会话 `SetStatus` 状态文本在 Material 聊天中显示且仅保留于运行时；已将合法 `rpi.pet` v1 状态映射为 Material 卡片，支持三语状态/语音提示、动画表情和 mood meter，原始 JSON 上限 16 KiB，非法或未知字段回退为通用状态文本，其他状态如 `voice` 保持显示；`SetEditorText` 的 replace/append draft 在 Material 输入框呈现，`autoSendMs` 使用可编辑、按键取消的倒计时及显式取消按钮；每 100 ms 最多转发 16 条、单条及合并草稿限制 65,536 字符，超限条目拒绝且提示，过长倒计时保留草稿并要求手动发送。切离聊天视图时取消倒计时并保留草稿。扩展草稿仅临时保留在内存，用户提交后按正常聊天流程写入会话记录；状态值不持久化。token 与插件原始响应不进入 UI 事件。实际安全策略依赖对原生库文件的独立审批。SDK 作者文档、逐扩展归属与完整 callback 诊断界面仍待接入；`UiComponent` 已通过 mailbox 接入 Material 聊天 footer/sidebar/overlay，保留顺序、锚点、显隐、最小宽度、尺寸及 warning/error 文本高亮；上游面板经验证并清理控制字符后显示，最多 128 个面板及 1 MiB 内容，超限显示三语提示 |
| `rpi-tui` | 终端输入编辑器、Markdown、transcript 与基础组件 | 逐项迁移为 Material 输入、内容/代码块、转录及键盘操作 | 聊天转录支持上游 Markdown extension transformers 和 Material Markdown 样式，支持标题、列表、引用、表格、代码高亮和 Mermaid 文本化；Material 聊天可选择 pi-rust 全局、受信任工作区及扩展主题文件，仅应用于聊天 Markdown；Message/Entry renderer 的文本及行输出映射为 Material 内容；聊天输入已映射 Cmd/Ctrl+Enter、当前会话提示词历史、Ctrl+K/U/W 删除暂存和 Ctrl+Y/Alt+Y yank-pop；Ctrl+]/Ctrl+Alt+] Unicode 字符跳转已映射；Material Agent 聊天新增受信任工作区 `@`/`@name`/`@folder/name` 有界文件补全，方向键选择、Tab 插入，不跟随符号链接并过滤隐藏/敏感路径；Material 聊天在输入框聚焦且会话可切换模型时，按 pi-rust `settings.keybindings` 中的模型轮换配置循环当前筛选范围并支持正向/反向；默认快捷键按平台设置，当前模型在范围外时仍可轮换进入范围列表；`app.message.followUp` 按平台键位在 Material 中实现空闲发送/运行中排队；`app.message.dequeue` 支持将 steering/follow-up 队列按上游顺序恢复到可编辑草稿并恢复图片，超出 Material 图片总量限制时保留附件且禁止发送直到用户移除超限图片；`app.tools.expand` 在 Rust 转录中切换全部工具结果并按会话保存；折叠时 Bash Material 卡片显示清理并限长的命令摘要，展开后仍保留完整参数；`rpi.pet` 当前以独立 Material 状态卡呈现，含动画表情、情绪 meter、三语状态提示；上游 `work` 布局已在宽度不低于 760 egui 点时将转录与宠物卡并排显示，窄窗口保留堆叠布局；Bash 执行元数据已映射到 Material 卡片；plan/todo 当前汇总已迁入单一 Material 面板，成功的 `plan_mode_start`、`plan_mode_complete`、`todo` 和 `/plan` 结果会更新面板，打开/导航/fork 会按当前分支恢复 `plan-mode`、`todo`、`todo-state`；扩展文本、行数和字段长度均设上限，失败工具保留普通失败卡；专用终端控制、edit diff 及其他 TUI 专属组件仍待迁移；TUI 不作为主 UI |
| `rpi-cli` | 单次 prompt、text/json/RPC 模式、provider/model/auth/settings（含 `defaultTools` 内置工具选择）/system-prompt override/thinking level、resume/session、compact/retry/export/fork、扩展/资源/包管理、server/connect、文档/技能/模板、install/update | 将用户可见命令动作映射成 Material 页、对话操作、后台任务和远程连接设置 | 目录、默认模型与 `defaultThinkingLevel`、harness retry/compaction policy、`streamIdleTimeout`、`httpIdleTimeout` 和 `thinkingBudgets` 设置、凭据管理与 Material OAuth begin/exchange/refresh/revoke、compare-before-replace 刷新、自定义 provider/model 编辑、受用户点击触发的 provider 模型列表 GET 连通性诊断、会话列表/新建/恢复、独立会话 fork、compact、retry、thinking level、历史树定位、steer/follow-up 排队、Markdown/HTML/JSONL 对话导出、用户级 skill/template 浏览与显式调用、额外 `skillDirs` / `promptDirs` 路径管理、用户选择的工作区 Markdown 技能/模板、嵌入式只读 pi-rust 文档查询，以及逐项批准的 durable 原型和 `read`/`ls`/`grep`/`find`/`write`/`edit`/`bash` 已接入；Windows 构建另有 PowerShell；可持久化关闭技能、提示模板、上下文文件及自定义主题加载并应用于普通/fork 会话；项目上下文仍仅在工作区显式信任后自动发现；原生扩展包支持预编译、crates.io 源码和本地 `--path` 构建、自定义 GitHub 仓库、CDN 覆盖、更新检查、更新和卸载，CDN URL 解析由 app-agent 对齐上游，归档传输和校验回退使用上游实现；扩展 provider 已纳入普通/fork 会话模型解析；Material slash commands include `/provider`: no argument opens the active model selector; an active provider ID selects the current, saved-default, or first loaded model and saves the default only after the runtime confirms the switch. `/provider add|new` opens Provider Settings. `/provider remove <id>` selects an exact or uniquely case-insensitive configured Provider and opens the existing explicit confirmation flow. `/scoped-models` edits pi-rust `scoped_models` in the existing settings file using provider-qualified ids; Configured forward/backward shortcuts cycle the filtered authenticated catalog without changing the saved default. Direct switching accepts exact Provider IDs, unique case-insensitive IDs, pi-rust built-in display labels (`Anthropic`, `OpenAI`, `OpenAI Completions`, `OpenAI Responses`), and unique configured `models.json` Provider names, including multiword names; ambiguous matches list candidate IDs. The pinned extension `ProviderManifest` has no Provider display-name field, so extension Providers remain selectable by ID. 会话内 `/reload` 可重载已批准扩展、skills/templates、系统提示和工具，并刷新 Material 资源/provider/command/model 状态；RPC 远程客户端和 Material 会话控制已接入，远程令牌按上游优先级解析：面板输入优先，留空时使用经 trim 的非空 `RPI_SERVER_TOKEN` 环境变量，令牌不写入配置或日志；服务端依赖上游 `rpi-package` 的 `rpi-server` 扩展且协议为明文 TCP；本地 resource 的 list/inspect/install/update/reinstall/remove/recover 已接入 Material 快照管理器：隔离 helper 调用上游 JSON v1 API，显式选择 project/global 范围并逐次确认；SQLite durable journal 和独立历史/诊断视图仍未接入，其他 CLI 功能继续审计 |

| `rpi-telemetry` | runtime telemetry 和使用事件 | 隐私设置、诊断/用量视图与受控日志 | 上游仅提供本地 span 接口和 JSON writer；默认 no-op，固定版本的其他 crate 没有生产调用点，也没有远程 exporter、遥测端点或偏好设置。本工程未加无效开关 |

## 2026-11-15 临时会话

- 聊天页支持开始 pi-rust `--no-session` 等效的临时会话，固定版本上游使用纯内存 session storage，不生成 JSONL 历史。临时会话可切回会话列表中的已保存会话，也可由用户显式导出。
- 临时模式保留每次调用的工具授权，明确披露获准的工具仍可能修改文件；关闭本工程 native durable 工作流扩展，并隐藏 rename/fork、持久化用量明细和 durable 记录入口。fork 由 UI 和后端共同拒绝。

## 2026-11-15 请求超时设置

- 将固定版本 `rpi-cli::Args.timeout` 接入 Material Agent Settings。该值是每次模型 API 请求的总时限，与流式响应静默超时和 HTTP 连接池空闲超时分别配置。
- 空值沿用 pi-rust 默认值 600 秒；自定义值必须为正整数秒，写入本工程跨平台 UI 偏好，并同时传给普通及 fork 会话。保存后重新连接或新建会话生效。
- 请求超时设置没有伪装成上游 `settings.json` 字段。三语界面说明配置来源及生效边界。

## 2026-11-15 应用级附加系统提示

- Material Agent Settings 可保存应用级附加系统提示，内容写入 OSXUtility 跨平台 UI 偏好，不伪装成 pi-rust `settings.json` 字段；留空清除，最多 4096 字节并拒绝 NUL。
- 提示在上游系统提示和用户选定工作区上下文组装后追加，因此保留 `APPEND_SYSTEM.md` 的上游发现逻辑；普通会话、资源重载和 fork 会话都应用该设置，重载时避免重复追加。
- 设置页以简体中文、繁体中文、英语说明该文本会随模型请求发送。保存变化后重新连接或新建会话生效。

## 2026-11-15 pi-rust `defaultTools`

- Material Agent Settings 将 `defaultTools` 映射为内置工具可用性清单，沿用上游 settings API 持久化；恢复上游默认表示全部可用内置工具。Windows PowerShell 项只在 Windows 构建显示。
- 普通与 fork 会话按清单构建工具，并保留现有逐次审批。原生扩展工具仍单独受扩展批准状态控制；OSXUtility 的 `ls`/`grep`/`find` 搜索辅助工具不属于上游 `defaultTools`，保持可用。保存后重连或新建会话生效。

## 2026-11-15 Bash 前缀运行时接入

- pi-rust 的 `shellCommandPrefix` 设置继续通过上游 settings API 保存；OSXUtility 使用自建的审批包装版 Bash 工具，因此由应用会话装配器将该前缀传入 Bash 工具选项。
- 前缀仍随每次已批准的 Bash 调用执行；此设置不会跳过 Bash 的逐次审批。保存后重连或新建会话生效。

## 2026-11-15 系统提示覆盖

- Material Agent Settings 提供可清空的应用级基系统提示覆盖，写入 OSXUtility 跨平台 UI 偏好，不伪装成上游 `settings.json` 字段；内容上限 4096 字节并拒绝 NUL。
- 覆盖传入 `Args.system_prompt`，替换 pi-rust 默认提示和 `SYSTEM.md` 基提示；上游 `APPEND_SYSTEM.md` 发现、应用附加提示、用户选定工作区上下文及工具审批仍然生效。普通、重载和 fork 会话遵循该设置。
- 界面以三种语言说明覆盖可能改变助手行为以及文本随模型请求发送。保存变化后重连或新建会话生效。

- 资源面板现在会列出本会话系统提示实际使用的文件来源，包括上游发现的 system/context 文件和用户显式选择的工作区上下文；这只展示路径，不会再次读取或重复注入内容。最多显示 128 条，超出部分显示剩余数量。

- 设置页支持添加或移除全局额外技能目录、提示模板目录及单个 Markdown 模板文件，配置写入 pi-rust `settings.json` 的 `skillDirs` / `promptDirs`，与 CLI 共用；保存后重连或新建会话生效。

## 当前实现切片

- 新建 `runtimes/app-agent` 门面 crate，并将 11 个上游 crate 固定到同一 Git revision；`rpi-cli` 关闭终端 clipboard 默认特性，保留 provider 和 runtime API。
- 统一 UI 增加 AI 助手入口，异步读取 `rpi_cli::provider::catalog_all()`，支持按名称、模型 ID、provider 和 API 过滤，并显示模型能力摘要。
- 设置页可保存全局默认 provider/model，并管理目录 provider 的 API 凭据。设置经 pi-rust API 写入 `~/.rpi/agent/settings.json` 与 `auth.json`；Unix 凭据文件为 0600 权限但未加密，Windows 不提供相同 Unix 文件权限保证。界面只显示是否已保存；输入使用遮蔽控件，离开页面或释放面板时清除输入缓冲。
- 对话页通过上游 provider resolver、`session::build` 和 `AgentSession` 发起用户显式提交的请求，并读取 pi-rust 事件广播呈现 assistant 文本流；JSONL 会话存储在全局 pi-rust 配置目录下的 `osxutility-sessions` 并恢复最近会话。取消按钮调用上游 abort。
- 聊天页模型选择器来自上游 authenticated catalog，切换调用 `AgentSession::set_model`，只影响当前 session；思考强度选择器按当前模型的 supported levels 展示，并调用 `AgentSession::set_thinking_level`；全局默认仍由设置页管理。会话选择器使用上游 JSONL repo 列出全局 pi-rust 配置目录下的会话，支持新建和恢复指定 session；会话转录沿当前 tip 的 parent 链读取。
- 完成 prompt 后显示上游累积的消息数、token 和费用统计，并可展开查看缓存/未缓存 token 与缓存命中率；对话页支持通过上游 retry API 重试最后一轮，并在每轮完成后从 JSONL tip parent 链刷新转录以匹配持久历史。用户可显式调用 compaction，完成后也会刷新会话列表与 usage。会话树可浏览历史条目并从所选位置继续，后续记录仍保留；切换后仅当上游 retry 会选择当前分支的最后一条 user 消息时才开放重试。可将当前活动分支 fork 成具有独立 session ID 的新会话，原 session 保留。压缩入口提示可能产生 API 费用。对话可按上游导出器写为 Markdown、HTML 或 JSONL；导出包含会话内容/条目元数据，不导出 provider 凭据或设置，界面提醒分享前检查敏感信息。支持选择最多 4 张图片，总大小不超过 16 MiB；按上游 MIME 签名识别，单张上限 5 MiB，并仅对声明支持图片输入的模型开放。图片会随消息和排队消息保存到上游 JSONL；composer 显示附件文件名/大小，转录显示附件数量，并为本地附件和远程 assistant 图片提供异步缩略图预览；仅解码可见图片，单图源数据上限 8 MiB、远程转录保留的图片源数据总量上限 16 MiB、尺寸上限 4096×4096、预览上限 512×384，GIF 显示首帧，损坏/不支持/超限图片提供本地化占位提示。聊天默认发现 pi-rust 用户级技能与提示模板；用户也可用文件选择器逐个选取工作区内 Markdown 技能/模板，并查看规范路径、移除已选文件。每个文件不超过 1 MiB，选择总数不超过 32、总大小不超过 8 MiB；只接受规范路径仍位于工作区内的文件，选择仅保存在当前应用运行期间。技能名称/说明会进入模型可见列表，完整技能或模板内容仅在用户显式调用时提交。用户也可显式选择工作区内上下文 Markdown 文件，内容及工作区相对路径在普通会话与 fork 会话中以 `<project_context>` 系统提示块加入，并随模型请求发送；技能、模板、上下文共用最多 32 个文件、单文件 1 MiB、合计 8 MiB 限制。读取时再次规范路径并限制每个文件和累计字节数。不会自动读取项目设置、AGENTS.md/CLAUDE.md、外部配置路径或扩展。模板参数按空格拆分，不支持带空格引号参数。工具调用错误只呈现通用本地化信息。自动项目资源发现和项目设置仍未接入。累计输入/输出 token、lane、历史叶节点和活动操作详情已通过用户显式点击按需读取，扫描历史不会自动运行。
- 生成期间可将文本和图片作为 steering 消息注入当前轮，或排队为 follow-up；面板读取并显示 steering/follow-up 队列、保留图片条目的附件数量，并可清空整条队列。队列提交成功后才清除编辑器草稿；当前未提供单条删除或拖动排序。
- 只读文件工具的工作区路径目前只保存在聊天面板运行期间；应用重启后从进程工作目录开始，用户可重新选择工作区。
- 聊天用户与 assistant 消息现在均经固定版本的 `rpi-tui::Markdown` 渲染；ANSI 样式映射到当前 Material 浅色/深色调色板，并缓存每条消息的 renderer。上游 Markdown 支持标题、列表、引用、表格、代码块语法色、常见 Mermaid 流程/时序图的文本化表达，以及链接文本/URL 展示；链接目标另列为 Material 可点击项，只接受最多 32 个去重的 HTTP(S) 地址，单地址上限 2,048 字符、显示标签上限 120 字符。流式消息完成后才提取链接。自定义 TUI 编辑器、键盘操作和其它组件仍需迁移。
- 工作区工具现包含 `read`、`ls`、`grep`、`find`、`write`、`edit`、`bash`，Windows 构建另提供 PowerShell。文件操作逐调用批准并限制在所选工作区；写入可创建缺失文件/父目录或覆盖目标，编辑目标须存在；审批卡展示规范路径、完整 JSON 参数及写入/编辑影响说明，参数限制 256 KiB，超限时拒绝。批准后重新解析路径并要求目标不变。命令审批卡展示完整命令、工作目录和超时；命令从工作区启动但不受工作区沙箱约束，可访问其他文件及网络资源。Bash 默认 120 秒超时；Windows PowerShell 会在系统临时目录暂存脚本，PowerShell 未安装时工具执行失败。
- 其余功能仍按上表逐片实现，不能据此宣称全功能接入完成。

## 完成标准

1. 上表的每项用户能力都有可操作的 Material UI 或统一后台服务，不以依赖已加入、API 已暴露、旧 TUI/CLI 可运行作为“已接入”。
2. 三端按平台条件构建，平台不可用能力说明原因；系统权限、外部进程和网络功能使用真实可用的 Rust 实现。
3. 会话、工具、扩展、资源、远程与设置流程具备持久化、错误恢复、取消/超时和本地化反馈。
4. 对文件修改、命令执行和插件加载展示目标与影响并要求相应授权；敏感凭据保持在安全存储边界内。
5. 更新第三方声明及打包许可材料，完成独立改动复核，并逐平台记录实际构建/运行验证范围。

## 工作区项目上下文显式选择续片

- 聊天页可通过文件选择器选择工作区内 Markdown 上下文文件，展示规范路径并支持移除；切换工作区会清除技能、模板和上下文选择，应用关闭后选择不持久化。
- 所选上下文正文及工作区相对路径会加入正常会话及 fork 会话的上游系统提示，并随模型请求发送；系统提示不含本地绝对路径。UI 明确提示这一影响；不自动读取 AGENTS.md、CLAUDE.md 或其他上下文文件，`project_trusted=false`、`no_context_files=true`、`no_extensions=true` 保持不变。
- 技能、模板和上下文共享最多 32 个文件、每个不超过 1 MiB、合计不超过 8 MiB 的限制。上下文读取在会话 worker 上执行，使用有界读取并拒绝非 UTF-8 Markdown 内容；再次检查规范路径仍在工作区内。并发替换文件仍有很窄的本机 TOCTOU 风险。

## 自定义 provider/model 设置续片

- 设置页支持新建、编辑和移除自定义 provider，协议可选 Anthropic Messages、OpenAI Chat Completions、OpenAI Responses；可设置 provider/model URL、模型 ID/名称、上下文与输出 token 限制、图片/推理能力及 Bearer 鉴权。
- 表单仅编辑首个模型，保留其他模型、高级字段及现有 API key。凭据继续由独立凭据面板管理并写入 `auth.json`；上游运行时中单独凭据优先于 `models.json` 内联 key，界面会提示旧 inline key 仍留在 `models.json`。
- 保存使用 pi-rust 的 models config API，先创建时间戳备份；上游重写会丢弃 JSON 注释和未建模字段。用户二次确认后移除 provider；操作会清除其全局默认选择，但保留独立凭据供用户从凭据面板单独删除。保存后刷新模型目录，并提示当前 session 需重连应用设置。
- 高级 headers、兼容参数及价格仍需编辑配置文件；本续片已完成 macOS 主机构建检查，未运行 UI/模型调用，Windows/Linux 构建与运行仍待验证。


## 工作区项目信任与资源发现续片

- 聊天页新增按工作区保存的 trust 开关，读写 pi-rust 的 `trust.json`；未作出决定时由 OSXUtility 安全地按未信任处理。改变决定会重连当前会话。
- 受信任后，provider resolver 和 session builder 使用 pi-rust 的 project settings/resource discovery：支持 `.rpi/settings.json` 中当前 runtime 消费的项目模型默认项、项目 `SYSTEM.md`/`APPEND_SYSTEM.md`、目录链上的 `AGENTS`/`CLAUDE` 指令、项目技能/模板及自动上下文。原生 extensions 默认关闭；逐文件批准后，只通过 `Args.extension` 加载批准库并设置 `dev_local_only` 阻止全局/项目目录自动扫描。插件工具逐项审批，插件注册的其他生命周期/事件/provider 能力在库获批时获得执行权限。模型请求仍显式触发，文件和 shell 调用继续逐项审批。
- UI 说明信任效果：项目设置可能引用工作区以外的本地资源路径；被加载内容会进入模型请求并增加 token 用量。原先明确选择的上下文若已被上游自动加载，会跳过二次注入，避免重复进入系统提示。
- 该 trust 是本机配置目录下的按工作区决定，不等于沙箱；信任的项目提示与资源可影响模型行为。跨平台运行、错误配置及外部路径组合仍需验证。

## Durable 工作流与队列续片

- 普通会话和 fork 会话均启用固定版本 pi-rust 的实验性 `durable` 工具，并由 app-agent 的现有逐项审批包装器拦截。审批卡显示会话日志范围与完整 JSON 参数；拒绝、取消仍沿用相同审批和取消流程。
- 可显式观察/变更会话工作流、步骤检查点、暂停/恢复/完成/失败状态和手动队列，并查看指定 run、提交恢复意图或遗忘 run。变更落在当前会话 JSONL 的 durable 日志中；有记录时，上游会把有界状态视图及队列文本加入模型请求。界面持续披露名称、步骤、备注和队列文本可能发送给模型。
- 独立执行历史面板调用上游有界 `execution_page` 读取当前会话分支；每页扫描最多 64 条记录并逐页批准，显示可证明的 run 摘要、扫描记录数、未能证明属于当前分支的数量及上游游标。游标绑定当前 scope，导航、压缩、分叉或重连时作废；页面不推断总 run 数、最新 run 或自动恢复。
- 此上游接口仍标记为实验性原型。它不调度、执行、委托或自动重放任务；恢复只是意图，不证明外部副作用成功。每次读取也要求批准，便于用户审查完整请求参数。Material 的只读状态/队列面板通过现有工具包装器发起固定 `status` 请求，并继续显示逐次审批卡；可选 SQLite backend 和独立诊断页面仍未接入。
- 验证：目标 Rust 文件 `rustfmt --check`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）。未运行测试、模型请求或 GUI；Windows/Linux 构建及运行未验证。详见 `documents/loggers/2026-11-15-pi-rust-integration.md`。

## 原生扩展按文件审批接入续片

- 设置页读取 pi-rust 的严格原生包注册表，仅列出当前平台动态库；检查规范路径仍位于扩展安装目录、普通文件且不超过 512 MiB，再流式计算 SHA-256。损坏注册表或文件异常时关闭列表并拒绝加载。
- 用户先查看名称、版本、完整路径和 SHA-256，再确认批准该文件。审批存入 `native-extension-approvals.json`，按规范路径和 SHA-256 精确匹配；有界读取和跨进程写锁保护审批存储。Unix 通过同目录 rename 原子替换并设 0600 权限；Windows 替换时会先移除旧文件，进程中断会保持 fail-closed。文件升级或替换后旧审批不再匹配。禁用会撤销后续会话的审批，并通知当前进程中已打开的 Material 会话在安全边界后切换到最新审批集。
- 会话只有在工作区 trust 已明确为 true 时才加载批准扩展；使用显式 `Args.extension` 并设置 `dev_local_only`，阻止扫描其他全局/项目扩展目录。此模式改变技能/提示模板自动发现范围，因此将 pi-rust 全局资源路径显式补入，保留其余资源使用行为。
- 将插件注册的工具并入上游 harness，每次调用都显示插件文件指纹、工具名和完整 JSON 参数并单独请求批准。插件不能覆盖 app 的文件、命令、durable 或 docs 工具。声明接管标准输入的插件会被拒绝，因为桌面应用没有对应的终端生命周期。其他原生回调能力仍由插件审批决定：插件无沙箱，可在注册和事件处理时以应用进程权限运行，也可访问用户文件、网络与进程。批准一个工具调用不会给后续调用批量授权。
- 风险边界：本机其他进程可在哈希校验与动态库打开之间替换路径，仍存在窄 TOCTOU 窗口；当前哈希是内容身份核验，不是发布者数字签名或代码安全证明。已启动的原生回调无法强制终止，会持有动态库直到返回；逐扩展归属、扩展计划面板及终端专属组件仍未映射到 Material。
- 验证：目标 Rust 文件格式检查、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过。未运行测试、加载真实插件或 GUI；Windows/Linux 构建和运行未验证。

## 原生扩展包管理续片

- 设置页通过上游预编译安装器提供包名、可选版本和可选 GitHub 仓库输入；先显示安装摘要，再由用户确认后联网。沿用上游平台清单、发布归档 SHA-256 校验和安装注册表；安装完成不会自动批准新二进制。
- 对已登记的预编译包，用户可显式查询当前平台兼容版本；点击“审核并更新”后才安装确切版本。支持已登记包的二次确认卸载，并在删除前撤销该包当前原生文件的批准。仅本地源码构建的包可卸载，不显示预编译更新检查。
- 包列表读取损坏或不可用时禁用管理操作。安装 API 在后台线程的 Tokio runtime 中执行；更新查询也在后台运行。没有后台轮询或应用启动时的隐式网络请求。上游卸载 API 通过状态码报告失败，无法在 Material 页面保留其 stderr 细节。
- Cargo 源码安装支持从 crates.io 按包名/可选版本构建，也支持用文件选择器选取本地 `--path` 项目；本地流程在确认卡展示规范化目录，包名可留空并从 `Cargo.toml` 推导，版本输入会清空并禁用。确认会披露 Cargo 可能创建或更新所选目录中的 `Cargo.lock`、`target`，构建脚本以当前用户权限运行且不受沙箱限制。预编译安装和更新的确认卡支持可选 CDN URL 覆盖；留空时沿用 pi-rust 全局设置/环境变量。Material 调用上游预编译安装 API，app-agent 对照固定版本的私有 CDN resolver 做相同的 URL/path 校验和配置优先级，再交由上游完成 GitHub 清单读取、归档哈希校验和 CDN 失败回退，并保留安装错误详情。上游 CDN 仅为官方 pi-rust 与 rpi-package 仓库映射归档路径，自定义 GitHub 仓库仍直接下载；自定义 GitHub 仓库值在安装确认卡中展示。固定版本禁止 `--github` 与 `--build`/`--path` 组合，因此 GitHub 源码构建不是上游支持的安装模式。发布者签名验证仍未接入。源码构建失败只向 UI 返回退出码，详细上游 stderr 未映射到 Material 日志页；构建也没有取消/超时控制。归档哈希是内容校验，不是发布者签名；原生扩展仍无沙箱。
- 验证：`rustfmt --edition 2021`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；保留既存 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、真实下载、GUI 或插件加载；Windows/Linux 构建和运行未验证。

## 原生扩展命令续片

- 对当前已批准并已加载的扩展，聊天页读取 pi-rust registry snapshot 中的命令名和说明；每个命令提供单独的运行按钮和参数输入。运行前一直显示原生插件以应用权限执行且无沙箱的影响说明。
- 调用沿用上游 SDK `CommandHandlerFn` C ABI 输入/输出格式，并将扩展回调放在独立线程执行，以便聊天 worker 继续轮询 ask-user mailbox。返回的 `selector`、`input` 和 `editor` 会显示为 Material 交互表单；继续/取消会再次调用同一命令并传入上游 `action` JSON。普通文本及 markdown 返回值也显示在聊天页。
- 输入参数和命令回调的 JSON 输出均限制为 1 MiB；selector 最多映射前 10,000 项，按每页 100 项显示，超出部分提示未显示。原生回调没有强制取消机制；会话关闭会取消未完成的本地 ask-user 请求，仍在运行的插件线程持有 session/snapshot 生命周期直到回调退出。
- 验证：`rustfmt --edition 2021 --check`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过，保留现存 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实原生扩展或 GUI；Windows/Linux 构建和运行未验证。扩展 command 的计划/终端自定义组件还未映射到 egui。

## 原生扩展 provider 解析续片

- 新建普通会话和 fork 会话时，先由 pi-rust `prepare_extensions` 加载用户逐文件批准且工作区已信任的扩展，并在 provider 解析前校验当前加载路径及批准指纹；随后用 `resolve_with_extensions` 构建 provider factory 与已认证模型目录，再把同一 `PreparedExtensions` 交给 `build_prepared`，避免注册阶段与实际会话加载两次扩展。
- SDK manifest provider 模型进入聊天模型选择器；credential-bound provider factory 由上游解析和绑定，legacy provider 注册也沿用上游 adapter。fork 根据当前会话模型重新解析，避免回退到默认模型。
- 扩展 provider 仍受原生插件信任边界约束，可在应用权限下联网和访问本机数据。OAuth token refresh 由 pi-rust resolver 支持；Material OAuth begin/login/refresh/logout 管理 UI、provider/resource/renderer/lifecycle 的其余接入仍未完成。
- 验证：本切片已通过 `cargo check --locked --offline --jobs 6 -p app-unified` 和目标文件 rustfmt 检查；其余最终复核记录在 integration logger。未运行测试、OAuth 流程、插件 provider 请求、GUI 或 Windows/Linux 构建与运行。

## 原生扩展 OAuth 账号续片

- 聊天 Ready/fork 事件列出当前已批准并已加载的 OAuth provider 名称、说明、插件名及本机是否存在 OAuth 凭据；事件不含 token。
- Material 对话页提供连接、多轮 interaction/exchange、手动刷新、服务端 revoke 与本地断开状态。授权 URL 只在用户点击后打开；授权响应输入使用隐藏字段。只有 provider 返回标准 credential envelope 后，app-agent 才通过 pi-rust 原子凭据 API 保存。撤销操作先二次确认，且仅在 provider 返回 success 后删除本地凭据。
- 扩展回调放在线程中运行，并通过可取消 OAuth ABI 传递 CancellationToken。取消后丢弃接收器，晚到结果不写凭据；legacy callback 不响应取消时仍可能继续运行并持有 session/snapshot 到回调结束。插件响应/状态文本不透传到 UI，interaction 仅允许有限标题、HTTP(S) URL 和有界 instructions。
- 刷新使用 upstream `replace_oauth_token_if_unchanged` 对比原 token 后替换，避免覆盖并发更新；本地读取状态仅判断凭据类型，不展示访问或刷新 token。新 token 供新建/重连会话使用。
- 验证：`cargo check --locked --offline --jobs 6 -p app-unified`、目标文件 rustfmt 和 `git diff --check` 通过（macOS）。未运行测试、真实 OAuth provider、GUI、Windows/Linux 构建或运行。

## TCP 远程会话客户端续片

- 新增独立 Material 远程会话页，复用上游 `rpi-cli::session_driver::RemoteDriver` 完成 TCP JSON-RPC 认证、会话启动、事件订阅和清理；支持文本 prompt、取消、模型 ID、thinking level、活动工具集切换、工具输入/结果转录以及扩展 ask-user 对话框响应。
- 地址与 token 只保留在面板内存；token 使用遮蔽输入。认证握手期间的副本使用 `Zeroizing`，连接成功、断开或离开远程页时清除输入缓冲；失败时暂留遮蔽输入以便重试，不写入配置和日志。连接最长等待 20 秒，单条命令等待 15 秒；远程断开会 best-effort 停止服务端 session。UI 的会话条目、文本、工具输出和选项均有显示上限；上游 JSONL 网络行读取器本身没有帧大小限制，因此仍只应连接可信端点。
- pi-rust 固定版本只提供客户端和 RPC 协议，服务端由上游独立 `rpi-package` 的 `rpi-server` 扩展实现。本工程不安装或启动该服务端。上游 TCP JSON-RPC 没有 TLS，UI 每次展示明文传输警告；不要在不可信网络使用令牌。协议的 prompt 只有文本，因此远程 UI 目前不支持图片输入；也没有远程历史会话列表和资源浏览。
- telemetry 审计确认当前上游 `rpi-telemetry` 默认 no-op，生产 crate 无调用点，且没有远程 exporter；暂不提供无法生效的用户开关。
- 验证：在 macOS 执行 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 警告和 `block 0.1.6` future-incompatibility 提示。未运行测试、真实 RPC 服务端、GUI 或 Windows/Linux 构建与运行。

## 全局默认思考级别续片

- 设置页读取和保存 pi-rust `settings.json` 的 `defaultThinkingLevel`，支持 `off`、`minimal`、`low`、`medium`、`high`、`xhigh`、`max`，并可选择 provider 默认以清除覆盖；已选默认模型在目录中时，选项按其上游 supported thinking levels 过滤。
- 新设置按上游规则只用于已保存默认模型的会话，且受信任的项目模型设置优先；设置仅影响重连或新建的会话。保存继续经上游 `settings::save_settings`，保留未建模字段，并沿用设置变更后的重连提示。未知历史值会留在控件中显示，直到用户明确选择新值。
- 独立复核覆盖七档选项、provider 默认清除、未知值保留、设置回读及重连提示；未改变活动会话的当前 thinking level。
- 验证：定向 `rustfmt --check`、`git diff --check` 与 macOS locked offline `cargo check -p app-unified` 通过；未运行测试、GUI 或 Windows/Linux 构建与运行。

## Thinking token 预算续片

- 设置页为 `minimal`、`low`、`medium`、`high`、`xhigh`、`max` 提供可选 token 数；空白字段沿用 pi-rust 默认值，数值为非负整数。xhigh/max 仅对支持对应思考级别的模型有效，设置保存后重连或新建会话生效。
- pinned `build_prepared` 会将 `thinkingBudgets` 传给模型 provider；固定版本 `save_settings` 未序列化该对象，因此 app-agent 用 JSONC 局部原子更新器只改六个已建模字段并保留未知字段。空值删除对应覆盖，所有字段留空时恢复上游预算。
- 独立复核覆盖六字段读写、继承默认、0/溢出输入、未知子字段保留、损坏/非对象配置拒绝保存和重连提示；定向 `rustfmt --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、UI 或 Windows/Linux 构建与运行。

## HTTP 连接池空闲超时续片

- 设置页支持采用上游默认 300000 ms、输入自定义非负毫秒数，或输入 0 禁用 pooled connection idle expiry；明确其只控制空闲连接池回收，不限制流式响应静默或请求总时长。
- 上游 `settings::save_settings` 会持久化 `httpIdleTimeout`，provider resolver 读取后传给 HTTP client builder；保存后在 provider/client 重新解析时生效。编辑器保留无法识别的既有值，直到用户显式改正或重置。
- 独立复核覆盖默认、自定义、禁用和异常旧值，参数类型/数值上限及新 client 生效边界；定向 `rustfmt --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、UI 或 Windows/Linux 构建与运行。

## Harness 自动重试策略续片

- 设置页读取上游解析后的 retry 默认值，并允许编辑自动重试开关、最大重试次数、指数退避基础延迟及累计延迟上限；次数限于 0–64，延迟需为非负整数毫秒。
- 固定版本上游 `save_settings` 未序列化其能解析/消费的 `retry` 配置；应用因此用已有 JSONC 局部原子更新器只写 `settings.json` 的 `retry.enabled`、`maxRetries`、`baseDelayMs`、`maxAgentDelayMs`，保留 `retry` 中其它字段（包括当前未由 harness 使用的 provider 部分）。新建或重连 session 后，`rpi-cli::session::build_prepared` 会将策略传入 AgentHarness。
- 上游只对可重试 assistant 错误执行自动重试；设置不会启用 provider SDK 独立重试，也不改变已创建会话。
- 独立复核覆盖默认值、字段保留、非对象/损坏 JSON 拒绝写入、数值解析失败、超过 64 次的位移边界、关闭策略与生效时机；JSONC 注释在局部更新后会被标准化移除，其余字段值保留。
- 验证：定向 `rustfmt --check`、`git diff --check` 和 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、UI 或 Windows/Linux 构建与运行。

## Harness 自动上下文压缩策略续片

- 设置页允许控制自动 compaction 开关、保留 token 数、压缩后保留的近期 token 数；两项数值限定为非负整数。设置只影响重连或新建会话，聊天页现有手动压缩入口保留。
- 上游 `save_settings` 同样未序列化它解析和消费的 `compaction` 对象；app-agent 用共用 JSONC 局部原子更新器仅更新 `compaction.enabled`、`reserveTokens`、`keepRecentTokens`，保留 `modelOverrides` 等其他字段。JSONC 注释会在写入时标准化移除。
- 新建 session 时 `rpi-cli::session::build_prepared` 将解析后的 `CompactionSettings` 传入 AgentHarness；超过模型窗口减去保留预算时由 harness 自动压缩。关闭策略不影响用户显式发起压缩。
- 独立复核覆盖默认策略、非负解析、其他 compaction 字段保留、关闭自动压缩及手动入口、预算超出模型窗口时满足阈值和会话生效边界。
- 验证：定向 `rustfmt --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、UI 或 Windows/Linux 构建与运行。

## 流式响应静默超时续片

- 设置页支持恢复 pi-rust 默认值（300 秒）或输入自定义非负秒数；0 表示关闭流式字节静默检测。文案说明这是连续无响应字节的上限，不是整次请求总时长。
- 设置经上游 `settings::save_settings` 写入 `streamIdleTimeout`；该字段已由 pinned serializer 实际持久化。`build_prepared` 优先使用调用参数，其次采用设置文件值；缺省由上游使用 300 秒。设置影响重连或新建会话。
- 独立复核覆盖默认/自定义/禁用状态、无效和溢出输入、参数优先级及保存后重连反馈；定向 `rustfmt --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过。未运行测试、UI 或 Windows/Linux 构建与运行。

## 队列处理策略设置续片

- 设置页增加 steering 与 follow-up 队列处理策略，可分别选择逐条处理或一次全部处理。保存调用 pi-rust `settings::save_settings`，更新 `steeringMode` / `followUpMode`，保留原 settings.json 未建模字段；生效时间为重连或新建会话。
- 核对固定 revision：`rpi-ai::InputModality` 仅公开 `Text` 和 `Image`，所以本工程文本与图片输入已覆盖该版本提供的输入模态；音频、视频等不是当前上游 API 能力，不作为待接入缺口。
- 独立复核范围：全局默认值读取、两种策略显示、保存和失败提示、设置修改后现有聊天重连提醒、未知设置字段保留；未改变每个会话正在运行时的队列策略。
- 验证：`rustfmt --edition 2021 --check`、`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过；保留既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、队列行为 GUI、Windows/Linux 构建或运行。

## 持久会话命名续片

- 当前会话选择器增加名称编辑与保存；空名称可清除名称。名称经固定版本 `AgentHarness::set_name` 持久写入 JSONL，会话 Ready 和 fork 后从上游读取并展示。名称限 128 个字符且拒绝控制字符；只修改当前会话名称，不改变会话 ID 或消息历史。
- 本轮验证：`rustfmt --edition 2021 --check` 覆盖 app-agent chat adapter、统一 UI 和语言文件；`git diff --check` 与 `cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 通过。保留既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、Windows/Linux 构建或运行。

## 会话树条目标签续片

- 历史树为当前选中条目增加标签编辑和保存；调用固定版本 `AgentSession::set_label` 持久化，清空输入会移除标签，标签限制为最多 128 个 Unicode 字符并拒绝控制字符。
- 标签保存后重新读取上游历史树，保留仍有效的选择并刷新显示；初次加载和从历史位置继续后，编辑框同步当前条目的既有标签。异步加载、保存或导航期间锁定相关编辑控件，错误路径结束保存状态。
- 独立复核覆盖首次加载、选择变化、保存/清除、选择保留、历史导航、失败恢复和会话切换清理；未改变历史树分支或消息记录。
- 验证：macOS `rustfmt --edition 2021 --check`、`git diff --check` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过；保留既有 Android recovery dead-code 警告及 `block 0.1.6` future-incompatibility 提示。未运行测试、GUI、Windows/Linux 构建或运行。

## 全局 CDN 默认设置续片

- Material 设置页支持编辑并清除 pi-rust `cdnBaseUrl`。解析优先级为单次安装/更新覆盖 > `RPI_CDN_BASE_URL` > 保存设置；留空清除持久化默认值，不覆盖环境变量。
- 全局值和单次值共用 HTTPS、无凭据/查询/片段及安全路径校验。CDN 仅用于官方 pi-rust 与 rpi-package 预编译归档，清单仍来自 GitHub，哈希/下载失败由上游逻辑回退 GitHub；自定义仓库直接使用 GitHub。
- 该设置不发起网络操作；仅在用户确认安装或更新后才下载。
- 独立复核确认 pinned `settings::save_settings` 会持久化和清除 `cdnBaseUrl`，并确认无效地址不会进入安装/更新确认流程。`rustfmt --edition 2021 --check`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified` 通过；未运行测试、GUI 或 Windows/Linux 构建与运行。

## pi-rust 本地资源快照管理续片

- Material 设置页提供 project/global 范围的资源清单与检查，以及 package、skill、extension 的本地安装、更新、重装、移除和未完成事务恢复。每次写入前显示操作、范围、标识、来源与目标并要求确认。
- 通过应用自身的隐藏 helper 进程调用 pinned `resource_management::run`，在 UI 进程之外解析上游 JSON v1 响应；限制响应为 256 KiB。上游 scope lease、文件/字节上限及事务逻辑保持不变；pi-rust 会话持有范围锁时写操作会立即拒绝，用户可结束会话后重试。操作不联网、不构建、不热加载；原生扩展仍须另行审核批准。上游没有 dry-run，因此界面明确说明不提供逐文件差异预览。
- 验证：定向 `rustfmt`、`git diff --check` 与 macOS `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过。未运行测试、GUI、实际资源变更或 Windows/Linux 构建与运行。

## 2026-11-15 pi-rust `@file` 文本附件续片

- Material 聊天页允许用户显式选择 UTF-8 文本文件，显示文件名和大小，可逐个移除；图片附件继续使用独立入口和模型能力检查。
- 每条消息最多 32 个文本文件、单个最多 1 MiB、合计最多 8 MiB；拒绝非 regular 文件、非 UTF-8 内容和 NUL。发送或排队时按上游 `<file name="…">…</file>` 形式将内容放在用户消息前，并随用户主动提交发送给模型。
- 文案披露文件内容会进入模型消息；选择文件阶段只在当前进程内保留内容，不持久化附件草稿。排队成功后清理草稿，失败则保留供重试。此上限与逐项错误提示属于 Material 交互边界，上游 CLI 本身未限制 `@file` 大小。

## 2026-11-18 Material 聊天键盘输入

- Material 聊天输入框现在支持 Cmd/Ctrl+Enter 发送，并在输入框获得焦点且当前发送条件满足时才消费快捷键；普通 Enter 仍用于多行编辑。空输入时 Up/Down 可浏览当前加载会话最近 100 条用户提示词；单条提示词最多 256 KiB、累计最多 2 MiB，超限条目略过。Down 可恢复进入历史前的草稿；手动修改、切换/分叉会话或发送后会退出历史浏览。
- Ctrl+A/E 跳到当前行首/尾，Alt+Left/Right 按词移动；Ctrl+D 删除光标后的字符或选区，Ctrl+J 插入换行。Ctrl+K 删除光标到当前行尾，Ctrl+U 删除到当前行首，Ctrl+W/Alt+Backspace 删除光标前的单词，Alt+D/Alt+Delete 删除光标后的单词；连续同方向删除会按上游行为合并。Ctrl+Y 将最近删除的文本插入光标或替换选区；紧接着 Alt+Y 可轮换 kill ring 中的记录并替换前一次 yank。Ctrl+] 后输入目标字符跳至下一匹配处，Ctrl+Alt+] 跳至上一匹配处。暂存区限制为最多 64 条、单条 256 KiB、总计 1 MiB，仅保留在当前聊天面板内存中；超过单条上限的删除操作会保留原文。
- Ctrl+D 重映射为 egui 原生 Delete，Ctrl+J 重映射为多行编辑器的 Enter；egui 继续负责选区删除、跨行连接和撤销状态。Ctrl+- 与 Ctrl+R 映射到 egui 原生撤销/重做快捷键。Ctrl+PageUp/Down 按 10 个逻辑行移动光标，并按目标行长度夹紧列位置。
- 发送按钮与快捷键共用同一组会话、附件和运行状态约束。三种界面语言均显示键位提示。尚未映射的上游 TUI 键位和组件仍待迁移。
- 本次定向 `rustfmt`、`git diff --check` 和锁定离线 macOS `cargo check --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留已有 Android recovery/Homebrew dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、GUI、Windows/Linux 构建或运行。

## 2026-11-19 durable SQLite 接口复核
- 固定 revision 668d7d7b570954715f7781bf22e005ad83d51b2e 的 rpi-harness 将 SQLite 放在可选 durable-sqlite feature 下；应用当前没有启用它。
- Session::set_durable_writer 只安装显式能力，不更改普通 SessionStorage append 路径。append_*_to_durable 是单独 API，也不更新默认 SessionState/JSONL，因此只附加 writer 会产生两套历史来源。
- 实现前须共同定义 canonical history、JSONL 兼容、replay/recovery、已有会话迁移、session rebind/fork 与 retention。当前可选 SQLite backend 仍未迁移。

## 2026-11-19 Material 双击 Esc 操作

- Agent Settings 增加 pi-rust `doubleEscapeAction` 的 `tree`、`fork`、`none` 选择；缺省使用上游 `tree`，保存到 pi-rust settings，重连聊天后生效。三种语言均提供选择、说明和保存状态。
- 聊天仅在输入框聚焦、草稿为空、没有附件、会话可操作且没有审批/扩展/OAuth 对话流程时响应无修饰键 Esc；沿用上游 500 ms 双击窗口及现有会话树/分叉操作。事件匹配保留上游键重复行为，并计数同一 egui 帧收到的多个按下事件。
- egui 按键事件没有逐事件时间戳；如果 UI 停顿超过 500 ms 后才处理一帧，帧内多个旧 Esc 可能被视为同时发生。需要后续运行验证；本次源码检查不能证明实际桌面输入时序。

## 2026-11-19 Batch 33 Material `/help`

- `/help` 与 `/?` 现显示 Material UI 中已接入的斜杠命令、活动会话扩展命令、提示模板和 `skill:<name>` 技能命令；帮助卡片复用现有 Markdown renderer，并限制动态命令名字符集、每项长度 80 字符、每类最多显示 32 项。插件描述不直接进入 Markdown。
- 帮助文案明确未列出尚未接入 Material 的 pi-rust CLI 命令；简中、繁中、英语均可用，`/help` 已加入命令自动补全。这补齐的是当前 Material 可用命令目录，不代表 pi-rust 功能对等已全部完成。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt、8 个新增键三语/占位符检查、`git diff --check` 和 planning validator 通过；保留已有 dead-code 与 `block 0.1.6` future-incompatibility 警告。未运行测试、桌面 GUI 或交互式命令验证。

## 2026-11-19 Markdown 链接点击能力审计

- 固定版本 `rpi-tui::Markdown::render_document` 只暴露 ANSI 文本行，不提供链接目标及对应文本范围；应用保留原渲染，在消息下方用 pinned `pulldown-cmark` 事件生成独立的 HTTP(S) 可点击链接列表，避免从 ANSI 文本或重复标签猜测点击范围。上游标题仍使用下划线样式，且链接标题等于 URL 时不输出目标后缀。
- 不从 ANSI 颜色/下划线反推行内链接范围，以免将标题或代码文本误判为链接；单独解析原始 Markdown Link 事件，并在消息下方展示有界的 Material 链接项。egui 只在用户点击后打开已校验的 HTTP(S) 地址；超出内容/链接上限时不生成可点击项。

## 2026-11-19 Batch 34 Material `/reload`

- Pi Material 聊天现在支持 `/reload`，复用 `ChatClient::reload_resources` 和现有 Resources 面板的加载/结果状态；命令会展开该面板。会话忙碌时沿用 idle-only 警告，已有重载运行时不重复排队。
- 资源面板按钮与 slash 命令共用同一启动路径；后端继续按 pinned pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e`（MIT）的重载流程验证已批准扩展并更新当前资源。命令说明、autocomplete 和 `/help` 已加入简中、繁中、英语。
- 验证：锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified`、定向 Rust 2021 rustfmt、本地化静态检查、`git diff --check` 与 planning validator 通过。未运行测试或 GUI/实际扩展重载。

## 2026-11-19 Batch 39 Material `/provider`

- `/provider` 无参数打开当前会话的模型选择器；选择任一已加载模型即可切换 Provider。若会话尚无已加载模型，则导航到 Provider 设置。
- `/provider <id>` 按当前会话已加载模型的 Provider ID（不区分大小写）切换，优先当前模型、该 Provider 的已保存默认模型，最后选第一个已加载模型。只有 pi-rust 运行时发出模型切换成功事件后，才写入默认 Provider/模型；保存失败会明确告知会话已切换但默认项未保存。
- `/provider add`、`/provider new` 和 `/provider remove <id>` 导航至现有设置页。添加和移除继续由设置 UI 展示并确认，命令本身不直接改配置。
- 当前直接切换不解析 Provider 显示名或别名，只支持活动会话模型目录中的 ID；移除命令按配置 Provider ID 导航并预选目标，显式确认后执行。三种语言均有帮助、补全和结果文案。
- 验证：定向 Rust 2021 rustfmt、三语键静态检查、`git diff --check`、planning validator 和锁定离线 macOS host Cargo check 通过。未运行测试、GUI、交互式 Provider 切换或 Windows/Linux target 验证。

## 2026-11-19 Batch 40 Material `/settings` 与 `/images`

- `/settings` 现在直接导航到既有 Agent Settings 页面，不会因输入命令而写入配置。命令在聊天运行期间仍可用于查看设置。
- `/images` 打开 Material 对话框，提供显示/隐藏聊天图片预览及完成/取消。默认显示，选择仅保存在当前 Agent 聊天面板；隐藏时仍显示消息图片数量，但不请求缩略图解码，也不改变发送给模型的附件或消息记录。应用选择后显示三语状态提示。
- 两个命令均加入 Material `/help` 与自动补全，支持简中、繁中和英语。
- 验证：四个 Rust 文件定向 Rust 2021 rustfmt、9 个新增文案键唯一/三语检查、`git diff --check`、planning validator 和锁定离线 macOS host Cargo check 通过。未运行测试、GUI、Windows/Linux target 或交互式图片预览验证。

## 2026-11-19 Batch 41 Material `/tools`

- `/tools` 现在打开当前会话内的 Material 工具选择器，仅列 pinned pi-rust `/tools` 暴露的五个内置项：`read`、`bash`、`edit`、`write`、`docs`。用户可逐项勾选后应用或取消；读取和写入沿现有 `ChatClient` worker 与 `AgentLane` API 异步完成。
- 选择器先读取完整注册工具和活动集合，按上游空集合“全部启用”约定展开；提交时只接受当前已注册名称，并复核 `durable`、系统工具和扩展工具的活动集合未改变。更新调用既有 `set_active_tools`，不重建工具定义，因此继续使用原审批包装。
- 命令进入 `/help` 与自动补全。加载中、空工具、读取失败、保存失败和成功状态均有简中、繁中、英语文案。不同于上游一次选择后关闭的菜单，此 Material 实现允许批量勾选后显式应用或取消。
- 会话运行期间，从“转向”或“后续”提交纯 `/tools` 命令也会打开选择器；命令本身不会进入模型队列。带附件时仍按原逻辑排队发送，不会丢弃附件。
- 该批验证结果与运行限制见本批 planning/log；本轮不运行测试，也不声称 Windows/Linux 或桌面 UI 已验证。

## 2026-11-19 Batch 42 Material `/hotkeys`

- `/hotkeys` 显示当前 Material 聊天实际支持的发送、提示词历史、编辑器移动/删除、undo/redo、kill-ring 和两类补全快捷键，复用现有三语说明，避免把终端专用按键误报成 Material 行为。
- 会话运行期间可从队列控件提交纯 `/tools`、`/images`、`/help`、`/hotkeys`：`/tools` 仅更新当前会话活动工具并保留原审批包装，其余打开本地 UI；带附件时保持原队列行为，其他会话/provider/settings 命令继续受原忙碌状态限制。
- 验证与运行平台范围见 Batch 42 planning/log；不运行测试，也不声称 Windows/Linux 或 GUI 已验证。

## 2026-11-19 Batch 43 Material `/scoped-models`

- `/scoped-models` 提供多选模型范围，读写 pinned pi-rust 的 `settings.scoped_models`；新选择保存为 `provider/model`，旧的裸 model id 会按当前目录展开，未匹配的历史条目会保留。清空范围后 Ctrl+P 使用当前会话的全部已认证模型目录。
- 输入框聚焦且会话可切换模型时，Ctrl+P 按目录顺序循环；若当前模型不在范围内，仍追加当前模型作为锚点，使下一次循环可以进入范围。切换沿用当前会话 `set_model`，不保存默认模型；设置读取或写入失败时不覆盖默认值。
- 命令加入 Material `/help` 和自动补全；快捷键说明、选择器状态及成功/失败提示提供简中、繁中和英语。纯 `/scoped-models` 在运行期间经“转向/后续”打开本地选择器，带附件时保留原排队行为。
- 锁定离线 macOS host Cargo check、定向 rustfmt、三语文案静态审计、`git diff --check` 通过。未运行测试、GUI 或交互验收；Windows/Linux 构建与运行未验证。

## 2026-11-19 Batch 44 Material `/history`

- Material 聊天新增 `/history [older|newer|latest]`：前两项按一个转录视口向上/向下移动，`latest` 跳至末尾；无参数等同 `older`，非法参数显示本地化用法。命令加入 `/help` 与补全，文案提供简中、繁中和英语。
- Material 已加载当前分支的完整消息列表，因此该实现只调整 egui ScrollArea 偏移，不分页读取、不替换消息、不切换历史树。运行中提交纯命令也可滚动；带附件的输入仍走现有队列行为。
- 定向 Rust 格式、本地化静态检查、`git diff --check`、planning 校验和锁定离线 macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 通过；保留既有 dead-code 与依赖 future-incompatibility 警告。未运行测试、GUI、Windows/Linux target 或运行时验证。

## 2026-11-19 Batch 46 Material `/model` search

- The Material model selector now searches the authenticated current-session catalog by model name, Provider, or ID. `/model <query>` and `/m <query>` keep the existing immediate switch for a unique exact ID or provider-qualified ID; unmatched or ambiguous queries open the selector with the query prefilled. `/model` opens with an empty search.
- Choosing a model continues to call the active session's `set_model`; it does not update the saved default. The toolbar ComboBox uses the same filter. Search hint, no-result text, help syntax, and command description are available in Simplified Chinese, Traditional Chinese, and English.
- Focused Rustfmt, three-language static audit, `git diff --check`, planning validation, and locked offline macOS host `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` passed. No tests, GUI, Windows/Linux target builds, or runtime interaction verification were run.

## 2026-11-19 Batch 47 Material `/provider remove <id>`

- The command carries its provider ID into Agent Settings. After configured providers finish loading, exact ID matching wins; otherwise one unique case-insensitive match is accepted.
- A resolved provider is selected and the existing visible removal confirmation is opened. Removal still occurs only after the user presses the confirmation button.
- A missing or ambiguous target clears the selected provider and shows a Simplified Chinese, Traditional Chinese, and English message. It never falls back to the first configured provider.

## 2026-11-19 Batch 53 Material `/login [provider]`

- `/login` opens the existing Agent credential settings. `/login <provider-id>` reuses the current session's OAuth Begin flow for a loaded OAuth provider; URL opening and subsequent authorization input remain explicit Material actions. A known API provider is preselected in the Settings masked credential field.
- Multiword arguments show a security message; unknown provider arguments are not echoed and direct users to the credential settings. API keys are not accepted as slash arguments, preventing them from entering the chat/model-message path. Bare `/login` opens Settings even before a model session is ready; provider-specific OAuth/catalog actions require an idle, ready session. The attachment-bearing queue path also intercepts `/login` instead of adding it to the model prompt.
- The command appears in Material help and autocomplete, with Simplified Chinese, Traditional Chinese, and English descriptions and status messages. Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). The terminal's hidden inline-key shortcut is intentionally replaced by the masked Settings field.
- Validation and runtime limits are recorded in Batch 53 planning/logger; tests, GUI, actual OAuth authorization, and Windows/Linux target or runtime validation were not performed.

## 2026-11-19 Batch 54 Material `/logout [provider]`

- Bare `/logout` opens Agent Settings' credential list without deleting anything. `/logout <provider-id>` uses case-insensitive provider matching: a connected OAuth provider opens the existing explicit revoke confirmation; a saved API credential is removed through the existing asynchronous Settings action after the target is resolved against the loaded credential list.
- Unknown providers and providers without saved API credentials are not echoed and show a localized Settings warning. Multiword arguments show localized usage. Attachment-bearing submissions route locally and are not added to model prompts.
- Help and autocomplete include the command in Simplified Chinese, Traditional Chinese, and English. Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Validation and runtime limits are recorded in Batch 54 planning/logger.

## 2026-11-20 Batch 56 Material `/share`

- Material chat maps pinned pi-rust `/share` to upstream-formatted Markdown from the persisted current session, with local clipboard copy and a separate explicit GitHub Gist upload button. Typing `/share` only prepares text; it never uploads automatically.
- The disclosure explains that the upload contains saved user/assistant text, including assistant thinking content and tool-call names; it excludes tool output, unsaved recovery copies, composer drafts, and pending attachments. It warns that GitHub Secret Gists are not private: anyone with the URL can view them. GitHub CLI creates Secret Gists by default unless `--public` is supplied; the app preserves this upstream default. Sources: pi-rust `668d7d7b570954715f7781bf22e005ad83d51b2e` (0.24.0, MIT), [GitHub CLI `gh gist create`](https://cli.github.com/manual/gh_gist_create), and [GitHub Docs on creating gists](https://docs.github.com/en/get-started/writing-on-github/editing-and-sharing-content-with-gists/creating-gists).
- The worker builds Markdown from the persisted entry chain, using the same user/assistant text rules as upstream `/share`; it excludes recovery-copy messages and other entry/message variants. Gist creation is a bounded background `gh` process with fixed arguments, transcript-only stdin, capped and validated URL output, a 90-second timeout, and clipboard fallback. Process errors and stderr do not expose transcript content.
- `/share` is blocked while chat operations are active and refuses pending composer attachments; help, autocomplete, and status text support Simplified Chinese, Traditional Chinese, and English. Validation limits are recorded in Batch 56 planning/logger. No real Gist upload or GUI run was performed.

## 2026-11-20 Batch 59 Material thinking visibility

- The Material `/thinking` and `/think` command already supports the model's thinking-level selector and direct valid-level changes. This batch fills a separate transcript display gap from the upstream `/settings` `hide-thinking` row.
- app-agent history and streaming events now preserve assistant Thinking blocks independently from text and images; the Material transcript displays an explicitly labeled block and a three-language visibility control. Hiding affects display only; the persisted session entries are unchanged.
- The control resolves a trusted project's `.rpi/settings.json` override before global Pi `hide_thinking_block`; absent values default to visible. It updates an existing trusted project override, or the global setting when there is no explicit project override, without creating a project settings file for this preference.
- Focused Rust formatting, localization/static reference checks, `git diff --check`, and locked offline macOS host compilation passed. No tests, UI/runtime, or Windows/Linux target validation were performed; project-level malformed-setting and cross-process concurrent-save behavior remain unverified.

## 2026-11-20 Batch 72 Material pi-rust model-cycle keybindings

- Material now reads `app.model.cycleForward` and `app.model.cycleBackward` from pi-rust `settings.keybindings`. It accepts one string, a string array, and explicit null/empty-array unbinding; malformed non-empty values retain the platform default. Defaults are Ctrl+P forward, Alt+P backward on Windows, and Ctrl+Shift+P backward on macOS/Linux.
- The scoped model list now supports previous and next cycling while preserving the active out-of-scope model anchor and current-session-only `set_model` behavior. `/hotkeys` shows the resolved bindings and direction in all three languages; scope descriptions and notices no longer claim Ctrl+P when it may be overridden or disabled.
- Bindings load once when the Material chat panel first appears, matching the upstream interactive-session model; changes made to settings after that require an app restart. Egui cannot represent Super on non-macOS targets, so a shortcut requiring it falls back to the default. Key conversion covers the common named, alphanumeric, function, and punctuation keys accepted by this UI.
- Focused formatter, planning validation, `git diff --check`, and locked offline macOS host compile passed after fixing an initial parser temporary-lifetime error. Existing Android/Homebrew dead-code warnings remain. No tests, GUI/runtime, or Windows/Linux target builds were run; see `documents/planning/2026-11-20-rust-migration-batch-72-pi-model-cycle-keybindings/`.


## 2026-11-20 Batch 76 Material pi-rust model selector keybinding

- Material chat now honors the pinned pi-rust `app.model.select` binding and opens its existing searchable model picker. `settings.keybindings` accepts a shortcut string or array; null/empty arrays disable the action, while malformed non-empty values retain the default Ctrl+L.
- The shortcut is consumed only with the composer focused, model switching available, no blocking selector/dialog open, and an idle chat. It reuses the normal model picker and provider safeguards. `/hotkeys` displays the resolved selection binding in Simplified Chinese, Traditional Chinese, and English.
- Model selection is checked before model-cycle bindings if the user assigns the same shortcut to both. No separate popup or model-switch path was added.
- Implementation and validation limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-76-pi-model-select/`.


## 2026-11-20 Batch 77 Material pi-rust thinking-level cycle keybinding

- Material chat now honors pinned pi-rust `app.thinking.cycle` through `settings.keybindings`, defaulting to Shift+Tab. The active model's supported thinking levels cycle in provider order and wrap; if the current level is absent, the first supported level is selected. Empty supported-level lists and one-level no-op cases do not send a model update.
- The shortcut is consumed only while the composer is focused and the existing chat state permits model changes. It reuses `ChatClient::set_thinking_level` and its pending/error flow. `/hotkeys` shows the resolved binding in Simplified Chinese, Traditional Chinese, and English; explicit null/empty bindings disable it and malformed non-empty values retain defaults.
- Model selection and model cycling are checked first when configured shortcuts conflict. `app.thinking.toggle` remains a separate session-display metadata gap because its upstream persistence scope differs from Material's global/project visibility setting.
- Implementation and validation limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-77-pi-thinking-cycle/`.

## 2026-11-20 Batch 78 Material pi-rust thinking visibility toggle

- Material now honors `app.thinking.toggle` from `settings.keybindings`, default Ctrl+T. It writes the pinned upstream session value `display.hide_thinking` through pi-rust's durable session value contract; project/global visibility remains the fallback default, and the session override wins.
- Resume and forked sessions load the stored override. The Material preference checkbox is explicitly labeled as the default; when an override exists, the UI identifies it and offers a reset action that appends the upstream tombstone so the session follows current defaults again.
- The shortcut works while a response streams, only while the composer is focused and blocking overlays/OAuth are absent. Configured shortcut conflicts are consumed in model-select, model-cycle, thinking-cycle, then thinking-toggle order. `/hotkeys` includes the resolved binding in all three UI languages.
- Batch 78 compile and review limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-78-pi-thinking-toggle/`.

## 2026-11-20 Batch 79 Material clipboard image paste

- Material chat now maps pinned pi-rust `app.clipboard.pasteImage` with Ctrl+V by default and Alt+V as an additional Windows binding. Existing settings overrides can replace or disable the binding; `/hotkeys` reports it in Simplified Chinese, Traditional Chinese, and English.
- A background clipboard read attaches a valid bitmap to the current draft under the existing 4-image, 5 MiB per-image, and 16 MiB aggregate limits. When no bitmap is present, clipboard text is inserted at the composer caret and is not sent automatically. Sending and queueing stay disabled until the clipboard read completes.
- Remaining parity gap: macOS Finder aliases and Windows Explorer CF_HDROP file lists are not yet read by the Material clipboard path; pasted text that names image files is still inserted as text. This requires separate native clipboard handling.
- Upstream reference: pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT). Implementation and validation limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-79-pi-clipboard-image/`.

## 2026-11-20 Batch 80 Material clipboard file images

- The paste-image worker now reads macOS Finder alias lists and Windows Explorer CF_HDROP lists before bitmap fallback. Pasted text containing one image path, quoted paths, escaped spaces, or newline-separated paths is also recognized. It stages a path list only when every selected path is a readable supported image; mixed/non-image lists remain prompt text.
- The existing image picker now shares the bounded file-to-attachment reader. Clipboard and picker paths enforce 5 MiB per file; Material still enforces 4 images and 16 MiB aggregate. Native path lists are bounded to 64 entries; textual image-path parsing is bounded to 4 entries and 32 KiB per path.
- The existing `windows` dependency enables `Win32_System_DataExchange` for CF_HDROP. Batch implementation details, including the unavailable Windows/Linux target libraries and the Windows API compile probe, are recorded in `documents/planning/2026-11-20-rust-migration-batch-80-pi-clipboard-files/`.

## 2026-11-20 Batch 81 Material external editor

- Material chat now honors pi-rust `app.editor.external` with Ctrl+G by default; existing `settings.keybindings` string, string-array, null, and empty-array behavior applies, and `/hotkeys` displays the effective binding in Simplified Chinese, Traditional Chinese, and English.
- The worker writes only the current text draft to a secure temporary Markdown file, launches the configured executable directly without a shell, waits for completion, and reads back at most 16 MiB of valid UTF-8. Resolution order is `RPI_EXTERNAL_EDITOR`, `VISUAL`, then `EDITOR`; fallbacks are Notepad on Windows, a new waiting TextEdit instance on macOS, and `nano` on Linux.
- The composer remains available while editing. Edited text is applied only if the same session and original draft are still active; otherwise the current draft is kept. Attachments are untouched, and editor results are never sent automatically.
- Linux's upstream `nano` fallback requires a terminal; users launching the app without one need a configured blocking editor executable. GUI editors that return before editing finishes need a waiting wrapper.
- Validation details and limits are recorded in `documents/planning/2026-11-20-rust-migration-batch-81-pi-external-edit/`.

## 2026-11-20 Batch 83 Material follow-up keybinding

- Material chat reads pinned pi-rust `app.message.followUp` overrides using the existing `settings.keybindings` string/array/null/empty semantics. Defaults are Alt+Enter, with Ctrl+Q added on Windows.
- The focused composer consumes the shortcut before multiline editing. While idle it uses the existing prompt send path; during a run it uses the existing follow-up queue path and the same attachment, image-capability, pending-submission, OAuth, and queue-clearing guards as the Material button.
- `/hotkeys` displays the effective binding in Simplified Chinese, Traditional Chinese, and English. Other unmapped TUI-specific key actions and components remain open.
- Upstream reference: `bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e` (MIT), already recorded in `LICENSES/third-party/`.


## 2026-11-21 Batch 129 原生扩展审批撤销联动

- 设置页持久撤销某个原生扩展文件的审批后，app-agent 向当前进程内所有活跃 Material 聊天会话发送协调事件。移除已失效文件指纹或包更新/卸载移除旧动态库路径时也会触发协调；新的批准不会静默触发加载，用户可手动重载或新建会话。
- 会话在安全边界处理撤销：正在运行的模型请求会请求中止；OAuth 回调收到取消并等待完成；原生扩展命令等待当前回调返回。然后先失效旧 RegistrySnapshot 与 ActionBridge，阻止新回调（包括旧插件的 SessionShutdown）；再优先于已排队的用户命令读取最新审批表，并通过 pi-rust 高层资源重载仅装载工作区可信且仍获批准的显式路径。
- 新扩展集若不能完成校验或重载，聊天会话结束以防继续路由到已撤销扩展。已运行的原生回调不可强制终止，保留动态库句柄直到回调返回；这不是动态库强制卸载。
- 验证：`rustfmt --edition 2021`、`git diff --check`、`cargo check --locked --offline --jobs 6 -p app-agent` 和 `cargo check --locked --offline --jobs 6 -p app-unified` 通过（macOS）。未运行测试、真实插件或 GUI；Windows/Linux 构建与运行未验证。
