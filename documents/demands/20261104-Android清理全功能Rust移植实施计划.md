# Android 清理全功能 Rust 移植实施计划（更新于 2026-11-07）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox syntax for tracking.

**Goal:** 将固定上游版本的 Android 清理端用户功能、CLI、高级机型适配工具和 Windows 构建资料整合进 AntiDefender Rust GUI/CLI。

**Architecture:** app-core 定义设备/配方/备份规则，app-integration 通过绝对路径调用 ADB 并管理设备会话，app-platform-windows 负责 USB PnP 与签名驱动安装，app-ui/app-cli 分别提供 Rust GUI 和命令行入口。操作进入已有后台任务中心，设备写入先预览、确认、备份并在执行后复查。

**Tech Stack:** Rust workspace、eframe/egui、serde/serde_json、现有 ProcessRunner/CommandSpec、Windows WMI/PnPUtil、Google Android Platform-Tools。

**Spec:** documents/demands/20261104-安卓清理全功能移植与Windows功能整合需求.md

## Global Constraints

- 上游输入固定为 runtimes/android-cleanad 提交 ed1cef11e955262caef20a4a90a7c7fe933f816c，版本标记 0.3.1（2026-11-04 与 GitHub main 核对）。
- `runtimes/android-cleanad` 仅为迁移期间的本地只读源码副本；全功能映射与验收通过后删除该目录，远程仓库不作任何修改。最终保留远程 URL、提交、许可证及映射文档。
- 移植范围为 35 个机型目录内的 35 份主配方和 3 个版本变体，共 38 个来源文件；不携带 Python 解释器、Python GUI 或任意可执行 Python 配方。
- ADB 命令必须使用明确的可执行文件绝对路径、明确设备序列号、超时、取消令牌和输出上限。
- 手机写操作必须有目标预览、显式确认、可用备份和执行后状态复读；未匹配机型只读运行。
- Android 运行时压缩包在根 downloads 暂存，校验后安装到 runtimes/android；设备备份保存在当前用户 AntiDefender 数据目录。
- 设备序列号、应用清单、通知正文和 Wi-Fi 地址不得写入普通操作日志或反馈内容。
- Windows USB 驱动仅从官方来源获取；检查签名后按包安装，不绕过签名策略。
- 所有长任务接入现有 TaskReporter/BackgroundTaskCenter 和操作控制台。
- 未经用户另行要求，不新增或运行测试，不提交 Git，不执行远程发布。
- 每个代码阶段至少执行 cargo fmt --all -- --check 和对应 crate 的 cargo check；最终构建/发布须单独确认。

---

### Task 1: 固定上游能力与许可证映射

**Files:**
- Read: runtimes/android-cleanad/tool/run.py
- Read: runtimes/android-cleanad/tool/fast.py
- Read: runtimes/android-cleanad/tool/chan_fast.py
- Read: runtimes/android-cleanad/tool/adapt.py
- Read: runtimes/android-cleanad/tool/adb_link.py
- Read: runtimes/android-cleanad/tool/backups.py
- Read: runtimes/android-cleanad/tool/explore.py
- Read: runtimes/android-cleanad/tool/reader.py
- Read: runtimes/android-cleanad/tool/row.py
- Read: runtimes/android-cleanad/tool/ui_session.py
- Read: runtimes/android-cleanad/tool/wait.py
- Read: runtimes/android-cleanad/tool/events.py
- Read: runtimes/android-cleanad/tool/channel_policy.py
- Read: runtimes/android-cleanad/tool/huawei_channels.py
- Read: runtimes/android-cleanad/tool/applabels/Labels.java
- Read: runtimes/android-cleanad/gui/app.py
- Read: runtimes/android-cleanad/recipes/**
- Read: runtimes/android-cleanad/prompts/**
- Read: runtimes/android-cleanad/docs/**
- Read: runtimes/android-cleanad/.github/workflows/build-windows.yml
- Read: runtimes/android-cleanad/gui/windows.spec
- Read: runtimes/android-cleanad/gui/installer.iss
- Read: runtimes/android-cleanad/LICENSE
- Create: documents/demands/20261104-Android上游功能映射表.md

**Interfaces:**
- Produces: 每个 CLI action、GUI 流程、配方、AI 帮助、更新/反馈能力和 Windows 打包输入到 AntiDefender 目标模块的逐项映射。

- [x] 从 run.py dispatch 表记录 devices、check、ui-check、backup、recipe、chan-scan/off/on、suspend/unsuspend、quickapp、finish、dev-off、status-json。
- [x] 从 fast.py 和 chan_fast.py 记录读屏、锁屏、取消、设备丢失、页面匹配、渠道操作和恢复行为。
- [x] 将 35 个配方目录、35 份 recipe.py、版本变体和各文件 MIT 归属列入映射表。
- [x] 记录 gui/app.py 中 ADB 搜索/下载、USB 识别、任务、暂停/继续、反馈/更新、日志和设置流程。
- [x] 为每一项指定后续任务号；上游 macOS/百度网盘发布项标为已批准的范围外功能。

**2026-11-06 迁移盘点补充：** GUI 与 CLI 已有独立“仅恢复插电常亮”入口，执行前备份、同设备校验、写后复读及失败回滚已接通；该流程不会发送 HOME。ADB 候选发现补齐 `ADBUTILS_ADB_PATH`，仍需通过既有绝对路径及 `adb version` 校验。通知渠道批量关闭与同设备备份恢复现已支持；整批状态预检后创建一份覆盖所有目标的执行前备份，再逐项核对已识别页面及复读 UI/系统状态，首个失败/未知即停止并报告部分结果。只恢复启用状态，不恢复重要性等级；未知 OEM、Vivo 共用 Activity、应用列表 fallback 和上游重试语义仍未迁移。定向格式检查与 GNU Windows cargo check 已通过；未运行测试、GUI 或真实设备验证。

**Verification:**
- [x] 静态核对映射表中的 35 个 recipe source ID 与 runtimes/android-cleanad 实际目录一致（35/35）。

### Task 2: 定义 Android 设备与配方领域模型

**Files:**
- Create: runtimes/app-core/src/android_device.rs
- Create: runtimes/app-core/src/android_recipe.rs
- Modify: runtimes/app-core/src/lib.rs

**Interfaces:**
- Produces: AndroidDeviceInfo { serial, brand, model, android_release, build, connection_state }。
- Produces: AndroidRecipeMetadata { id, brand_family, models, build_constraints, source_revision }。
- Produces: AndroidRecipeAction、AndroidActionPlan、AndroidRecipeSelection；选择结果区分 exact、same-brand-fallback、unsupported。
- Produces: select_android_recipe(device, recipes) -> AndroidRecipeSelection；只计算匹配和风险，不访问设备或文件系统。

- [x] 将连接状态限定为 device、unauthorized、offline、missing、unknown，并为每个状态提供独立显示文本。
- [x] 将上游 recipe_for/version_match 规则迁入纯数据决策函数；参考配方选择必须标记来源和差异。
- [x] 每个写入动作记录说明、确认文本、目标对象和可恢复数据类型。
- [x] 在 lib.rs 注册模块；新增模块定向 rustfmt 检查和 `cargo check -p app-core` 通过。

> 验证记录：本阶段也运行了 `cargo fmt --all -- --check`，但它报告 `combined_scan.rs`、`app.rs`、`kudu_malware_scan.rs` 等本阶段未改文件的格式差异。根仓库 Git 元数据不可读取，无法判断这些差异的归属；本阶段没有格式化或改动这些文件。全 workspace 格式验收仍待仓库整体格式基线处理。

### Task 3: 实现 ADB 查找、版本校验和受控安装

**Files:**
- Create: configs/android/platform-tools.json
- Create: runtimes/app-integration/src/android_adb.rs
- Create: runtimes/app-integration/src/android_platform_tools.rs
- Modify: runtimes/app-integration/src/process_runner.rs
- Modify: runtimes/app-integration/src/lib.rs

**Interfaces:**
- Consumes: app-integration::ProcessRunner、CommandSpec、app-core::CancellationToken。
- Produces: AndroidAdbProvider::resolve_candidates()、list_devices(cancellation)、run_shell(serial, args, cancellation) 和 AndroidPlatformToolsInstaller::install_pinned()。
- ADB stdout/stderr may contain device identifiers and app/settings data; ProcessRunner must retain raw output only in the in-memory `ProcessResult` while persisting command timing/status with stdout/stderr redacted.

- [x] 以嵌入式配置清单固定 Google Platform-Tools 版本、官方 URL、Windows ZIP 文件名、SHA-256、可执行文件相对路径与许可来源。
- [x] 按手动路径、`ADB`、`ADBUTILS_ADB_PATH`、Android SDK、PATH、AntiDefender 管理副本的顺序查找 adb.exe；每个候选运行 adb version，不只检查文件名。
- [x] 下载只写入根 downloads 唯一暂存目录；先验证 SHA-256 和 ZIP 条目路径，再解压到 runtimes/android 的版本目录。
- [x] 安装完成后重新运行 adb version；校验失败、取消、超时或磁盘错误时通过临时文件/目录清理，不覆盖当前可用版本。
- [x] list_devices 使用 adb devices -l 并解析全部连接状态；不得默认选第一台设备。
- [x] ADB 命令使用限时、输出上限及取消令牌的 ProcessRunner；Android、ClamAV、YARA-X 的 Rust HTTPS 查询与下载使用共享 WinHTTP，不再启动 curl.exe，见后续记录。
- [x] ADB 命令使用输出脱敏版 ProcessRunner，设备序列号、包名和设置内容不得进入持久化进程日志。
- [x] Android GUI 支持输入 adb.exe 完整路径或 Platform-Tools 目录；后台运行 `adb version` 校验通过后，才将路径保存到 `%LOCALAPPDATA%/AntiDefender/Android/adb-settings.json`。失败不覆盖旧值；清除配置后恢复自动查找。设置文件有版本、大小和路径边界检查，不进入云端、备份或操作日志。
- [x] 注册模块；本阶段改动文件定向 rustfmt 检查和 `cargo check -p app-integration --locked` 通过。

> 验证记录：全 workspace `cargo fmt --all -- --check` 仍受本阶段未改模块的格式差异阻塞（详见 Task 2）。本阶段没有执行实际下载/安装，也没有连接 Android 设备；哈希、ZIP 条目与设备流程尚无运行时证据。

> GUI 手动 ADB 路径补迁移（2026-11-06）：新增 Windows 用户本地设置存储及 Android 页面入口。支持 `adb.exe` 文件或 Platform-Tools 目录，版本不低于 1.0.41 才保存；校验/保存失败时保留此前有效设置，恢复自动查找会删除该本地覆盖。定向格式化及当前 workspace 离线 cargo check 通过；没有启动 GUI 或实机连接 ADB，路径选择、重启持久化与真实设备枚举尚无运行时验证。

> ADB 候选来源补迁移（2026-11-06）：对照上游 `tool/adb_link.py` 后发现 Rust 自动查找漏了 `ADBUTILS_ADB_PATH` 环境变量。现将其作为 `ADB` 之后的独立候选来源，并继续使用既有绝对路径、文件和 `adb version` 最低版本校验；它不会选择设备或授权后续命令。只做源码静态复核和定向 rustfmt；按本轮约束未运行构建、测试、ADB 设备命令或 GUI。

### Task 4: 实现 Android USB 设备检测与驱动安装

**Files:**
- Create: runtimes/app-platform-windows/src/android_usb_devices.rs
- Create: runtimes/app-platform-windows/src/android_usb_driver_installer.rs
- Modify: runtimes/app-platform-windows/src/lib.rs
- Modify: Cargo.toml (Windows SetupAPI feature)
- Create: configs/android/usb-driver-sources.json

**Interfaces:**
- Produces: AndroidUsbDevice { instance_id, hardware_ids, friendly_name, status, adb_interface_present }。
- Produces: WindowsAndroidUsbDevices::scan() 和 WindowsAndroidUsbDriverInstaller::install_signed_inf(device, path, confirmed, cancellation)。

- [x] 用 Windows PnP 查询连接设备、VID/PID、ADB 接口与设备状态；只返回清单内 VID 且符合 ADB/复合接口特征的候选设备，安装 INF 前再次枚举并匹配当前设备。
- [x] 根据 Google/OEM 厂商映射提供官方驱动页面；Google、Samsung 仅在有效签名且发布者精确匹配清单时允许自动安装，其他 OEM 因签名发布者尚未核实而只提供官方来源。
- [x] 驱动包限定在 downloads/android-drivers/<VID>；校验普通文件、INF 路径、当前架构 CatalogFile、有效 catalog 签名和精确匹配的发布者名称，并在验证前后核对 INF/catalog 哈希。
- [x] 未收到明确确认或缺少管理员权限时不调用 PnPUtil；只执行 `/add-driver <INF> /install`，不使用通配符或强制参数，并提示该 INF 可能更新所有兼容设备。
- [x] 完成、取消或超时后重新扫描设备状态；返回与调试格式均不包含设备序列号/实例 ID。
- [x] PowerShell 签名校验和 PnPUtil 均隐藏窗口、限时并限制输出；stdout/stderr/退出码/耗时/超时/取消写入每日系统 JSONL，日志遮蔽 INF 路径、驱动目录和设备实例 ID。
- [x] 新增文件和平台 `lib.rs` 定向 rustfmt 检查通过；`cargo check -p app-platform-windows -p app-ui -p app-cli --locked --jobs 4` 通过。

> 阶段记录（2026-11-04）：定向 Rust 格式检查、15 条厂商清单 JSON 解析/唯一 VID 检查、目标 crates 编译通过。全量 `scripts/BuildRust.ps1 -Action Format` 仍因大量既有文件格式差异失败，本阶段未格式化其他面板或全 workspace。编译警告来自未改动的 YARA 扫描、更新面板、驱动管理面板及 app.rs 等旧代码。没有连接手机、下载驱动、实际调用 PnPUtil 或验证厂商包证书；Google/Samsung 发布者白名单仍需用官方驱动包核实，其他 OEM 自动安装保持关闭。PnPUtil 使用 `/install` 可能更新所有匹配设备，后续 UI 确认页必须显示此影响。该阶段 UI 尚未接入；后续 Task 12 已将 Android USB 检测和受限安装入口接入页面，仍未实机验证。

> 阶段记录（2026-11-05）：复核 PnP 属性读取后，修正硬件 ID 属性异常时可能被当作空清单、以及 MULTI_SZ 类型/终止符/UTF-16/长度校验不足的问题。硬件 ID 现在必须为非空、格式合法的有限 `REG_MULTI_SZ`；读取失败或数据格式异常时扫描返回错误，避免静默呈现不完整设备清单；可选描述属性仅在 API 成功返回零长度或明确报告属性不存在时视为空，其他读取错误中止扫描。定向 rustfmt 与 `cargo check -p app-platform-windows -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu` 通过。没有运行测试、构建、GUI、连接 Android 设备或安装真实驱动；Windows PnP 与官方驱动包行为仍待实机验证。

> 2026-11-05 Android 驱动提示补迁移：当前 18 个 USB VID 映射中，USB 设备卡片按 ADB 接口状态显示连接建议；补齐 Huawei/Honor 的“仅充电模式下允许 ADB 调试”与手机助手驱动建议、Samsung 官方 USB 驱动提示，以及原生 HarmonyOS NEXT 不属于本 Android ADB 工作流的边界说明。仅影响本机只读帮助文本，不改变 PnP 扫描、驱动下载或安装白名单。设备卡片定向 rustfmt 与 `cargo check -p app-ui --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target` 均通过；编译保留其他文件的既有 warning。没有运行测试、启动 GUI、连接设备或安装真实驱动。

### Task 5: 构建 Rust ADB 设备会话与读屏交互引擎

**Files:**
- Create: runtimes/app-integration/src/android_device_session.rs
- Create: runtimes/app-integration/src/android_ui_automation.rs
- Create: runtimes/app-integration/src/android_ui_hierarchy.rs
- Modify: runtimes/app-integration/src/lib.rs
- Modify: runtimes/app-integration/Cargo.toml, Cargo.toml, Cargo.lock (reuse locked quick-xml)

**Interfaces:**
- Produces: AndroidDeviceSession::new(adb, serial, cancellation)、read_hierarchy()、wait_unlocked(timeout)。设备 shell 调用仅在 integration crate 内部接受受控参数，不向 CLI/UI 暴露任意 shell。
- Produces: AndroidUiAutomation::tap(node, page_identity, cancellation)、swipe(from, to, duration)，以及含父节点索引、text/content-desc/resource-id/class/bounds、checked/checkable/enabled/visible/clickable/scrollable 字段的 AndroidUiNode。点击必须显式绑定页面 owner 与唯一标题。

- [x] 通过 Task 3 的 ADB provider 执行 uiautomator dump、读取 XML 和 input tap/swipe；不启动 Python/uiautomator2，也不开放任意 shell。
- [x] XML 限制 8 MiB、20,000 个节点、64 层深度和属性长度；无效/截断 XML、空页面、越界坐标或多个目标时停止动作。
- [x] 点击前重新读取当前页面，要求目标节点仍唯一且与原节点属性/位置一致、可见、启用并位于屏幕范围。
- [x] 以每台设备的互斥锁保护会话；等待锁时可响应取消，取消通过 ADB 停止进程并释放锁。
- [x] 锁屏时等待用户解锁（最多 10 分钟）；状态未知、断连、授权撤销、页面改变或读屏失败时不继续操作、不重试点击。
- [x] ADB 持久进程日志继续使用输出脱敏；节点及层级 Debug 隐去文本和资源 ID；临时 XML 在手机共享存储中使用唯一文件名并在返回前尽力删除。
- [x] 新增文件与 integration `lib.rs` 定向 rustfmt 检查通过；`cargo check -p app-integration -p app-platform-windows -p app-ui -p app-cli --locked --jobs 4` 通过。

> 阶段记录（2026-11-04）：依赖使用锁文件已有的 quick-xml 0.41.0；定向 rustfmt 与目标 crate 编译通过。全 workspace 格式检查仍被未改文件差异阻塞（见 Task 4）。没有连接实体手机或运行测试；锁屏状态解析覆盖 AOSP 常见 `dumpsys power/window policy` 字段，OEM 输出不同或状态不明确时会等待并最终超时，不会继续点按。临时 hierarchy XML 会写到设备共享存储并在流程结束后尽力删除，设备断连时清理可能失败；该内容不进入持久日志。Cargo 检查只证明编译，不证明 ADB/OEM 运行时行为。

> 阶段补充（2026-11-06）：为迁移上游通知渠道和机型配方的行级控件识别，UI 节点现在保留父节点索引、content-desc、checkable/clickable/scrollable 属性；重取页面确认目标时一并比较这些属性。节点文本仍由 `Debug` 隐藏。精确文件 `rustfmt --check` 和 GNU Windows 目标 `cargo check -p app-integration --locked --offline --jobs 4` 通过。该结构改动只提供后续行识别所需证据，不代表通知渠道写入或配方动作已迁移；仍未运行测试、GUI 或 Android 真机验证。

> 阶段补充（2026-11-06）：将通用节点点击收紧为必须传入页面身份期望与取消令牌。新的 `tap` 在单次设备互斥会话内读取窗口 owner、页面层级、再读取窗口 owner；owner 必须稳定且匹配，目标页标题必须唯一，目标节点也必须唯一、属性未变化、可见、启用、可点击且在屏幕内，之后才发送点击。页面身份检查 CLI 复用同一 locked helper。旧的无页面身份 `tap(node)` 不再暴露，避免未来配方或业务调用绕过页面 owner 门槛。层级文本仅在进程内用于本次匹配，不进入结果或日志。设备互斥锁只协调本进程的 ADB 操作，不能阻止用户同时触摸手机；因此这缩小了检查与点击之间的窗口，但不能证明操作具备设备侧原子性。此变化只提供更安全的受控点击原语，点击成功仍不等于目标设置状态已改变；不构成任何机型配方的可执行映射，也未解除九项迁移门槛。定向格式与离线编译已通过；没有运行测试、GUI 或 Android 真机动作。

### Task 6: 实现用户数据目录、备份索引与恢复验证

**Files:**
- Create: runtimes/app-core/src/android_backup.rs
- Create: runtimes/app-integration/src/android_backup.rs
- Create: runtimes/app-platform-windows/src/android_data_directory.rs
- Modify: runtimes/app-core/src/lib.rs
- Modify: runtimes/app-integration/src/lib.rs
- Modify: runtimes/app-platform-windows/src/lib.rs
- Modify: runtimes/app-cli/src/android_cleaner_cli.rs
- Modify: runtimes/app-ui/src/android_device_panel.rs

**Interfaces:**
- Produces: AndroidBackupManifest { backup_id, device_identity_digest, model, created_at, entries }。
- Produces: AndroidBackupProvider::create(session, request)、inspect(backup_id)；AndroidCleanupScanner::plan_restore/apply_plan 负责差异预览与确认后的逐项恢复。

- [x] 将备份写入当前用户数据目录 Android/backups；验证目录链不是重解析点并以临时目录加原子重命名完成写入。
- [x] 备份中的设备序列号使用 SHA-256 摘要用于恢复时核对设备；对用户显示型号和备份时间，不显示完整序列号。
- [x] 为当前已允许操作的包挂起状态建立有类型的快照；通知渠道和快应用另由专用操作事务写入/恢复，未纳入通用清单恢复器。
- [x] 包挂起状态恢复前对比当前设备、当前值和快照值生成差异预览；UI 要求确认，执行后逐项复读验证。
- [x] 组件恢复预览会逐项说明跳过原因；当前状态未知时停止生成计划。其他备份类型仍由各自专用恢复入口处理，不会被组件恢复入口误用。
- [x] CLI 新增 `android backup restore components|quickapp|stay-awake --serial <SERIAL> --backup <ID> [--apply]`；不带 `--apply` 只预览，执行需在交互终端输入精确确认。插电常亮专用恢复只写固定设置，校验同设备备份、执行前保存当前值并写后复读，不发送 HOME 或恢复其他设置。
- [x] 新增文件定向 rustfmt 与 `cargo check -p app-ui --locked --jobs 4` 通过；未运行全 workspace 格式化或测试。
- [x] CLI 提供受限备份显式创建；创建前交互确认并重扫状态，设备与目标包集合均固定。
- [x] GUI 增加有效备份 JSON 导出和永久删除入口；导出拒绝覆盖，删除拒绝含额外文件或重解析点的目录，且不递归删除。
- [x] 删除后重扫列表并检查 ID 是否再次出现；错误、部分完成和成功均进入后台任务中心及页面结果。
- [x] CLI 增加有效本机备份 JSON 导出和永久删除：导出复用 Windows 存储层的清单校验、绝对路径/普通父目录检查和 `create_new` 防覆盖；删除只接受有效索引项，执行前要求交互终端输入精确确认短语，执行后复核索引。
- [x] 增加仅由 `android backup legacy-discover` 显式触发的旧版备份发现：只枚举受限数量的常规目录/文件元数据，不打开内容；重解析点跳过，路径异常时失败关闭；只输出聚合数量和通用位置标签，不导入、不恢复、不移动或删除旧备份。

> 阶段记录（2026-11-05）：新增 Android 插电常亮独立恢复计划、CLI 命令与设备页入口。该操作绑定显式选择的同设备备份；确认前显示当前值和目标值；执行时先创建并核验包含当前插电常亮值的执行前备份，再写入并复读，失败时尝试恢复原值。该独立路径不发送 HOME，不支持通用设置恢复；若当前值已等于目标值则不写入，也不额外生成回滚备份。CLI `finalize finish` 仍保留原收尾行为。四个变更 Rust 文件的定向 `rustfmt --check` 通过；`cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target` 通过，输出含其他模块的 unused/dead-code 警告。未运行测试、GUI 或真实设备验证。

> 独立代码复核补充（2026-11-05）：发现任务取消可能同时阻止后续回滚命令，且取消发生在写后复读阶段会提前退出而不尝试恢复。现恢复失败或写后无法复读时，使用同一设备锁内的有界补偿命令恢复并复读执行前值；补偿命令不继承用户取消/暂停令牌，仍受 ADB 单命令超时约束。任务中心会区分写入前取消、已验证回滚及结果未知。此修正通过定向格式检查与 workspace 编译；未运行测试、GUI 或真实设备验证。

> 阶段记录（2026-11-04）：备份存储、设备摘要绑定、Android 版本属性回退和包挂起状态的差异预览/恢复已接线。备份不包含应用数据、APK 或通知正文；通知渠道与快应用状态尚未迁移。未连接真实手机验证 OEM 输出。

> 阶段记录（2026-11-05）：补齐 CLI 的受限备份创建以及 GUI 的 JSON 导出/永久删除。导出使用同一已校验清单读取的原始 JSON 字节、`create_new` 防覆盖，并在写入失败时仅尝试移除可确认由本次创建的目标文件；删除前检查备份清单与目录内容，使用非递归目录删除并在目录删除失败时尝试恢复清单。UI 按用户操作启动后台任务，删除后重载目录并处理同 ID 再现。目标文件 `rustfmt --check` 通过，`cargo check --workspace --locked --jobs 4` 通过（有既有 dead-code/unused warnings）；未运行测试或连接手机。并发外部进程仍可在普通路径操作之间竞争，真实 Windows 文件系统竞态未验证。通用逐项恢复、通知/快应用快照仍未完成。

> 阶段记录（2026-11-05）：新增显式 CLI `android backup legacy-discover`，在 `%APPDATA%/AndroidAdCleaner/backups` 旧版位置按有界数量检查目录名与已知文件名/类型；不在启动时触发，不读取文件内容、型号名或路径，不导入也不声称旧备份可恢复。最大检查 2,048 个根目录项和每个备份目录 32 个子项；命中上限或检测到扫描期间目录变化时显示计数可能不完整。重解析点/符号链接不计入；路径链包含重解析点或枚举失败时以通用错误停止。该命令只用于盘点并帮助保留旧文件，旧格式缺少设备身份绑定，不能通过本命令恢复。未运行测试或构建；已对改动 Rust 文件做定向格式化。

> 阶段记录（2026-11-06）：补齐 CLI 本机备份管理的导出与删除入口。导出只接受有效索引中的已校验 JSON，要求绝对输出路径并沿用普通目录、重解析点和 `create_new` 防覆盖检查；执行前提示文件包含设备、应用/组件状态及设备身份摘要。删除先从有效索引选取备份并显示摘要，只有交互终端输入精确确认短语后才调用非递归删除；含额外文件或重解析点的目录仍拒绝删除，之后重读索引确认结果。定向 rustfmt 检查通过；cargo check 因当前 Windows 环境解析到不兼容的 `link.exe`、无法链接 Rust build script 而未完成，未运行测试、GUI 或 Android 设备验证。

### Task 7: 建立结构化配方加载器与安全策略

**Files:**
- Create: runtimes/app-integration/src/android_recipe_catalog.rs
- Create: configs/android-cleanad/recipe-catalog.json
- Modify: runtimes/app-core/src/android_recipe.rs
- Modify: runtimes/app-core/src/lib.rs
- Modify: runtimes/app-integration/src/lib.rs
- Modify: runtimes/app-ui/src/android_device_panel.rs

**Interfaces:**
- Produces: embedded AndroidRecipeCatalog::parse/validate 与 select(device)。
- Recipe actions are a closed enum; arbitrary Python, shell fragments, out-of-root paths and unknown action names are rejected.

- [x] 以 serde/serde_json 建立封闭 JSON 格式；收录品牌/型号/build、来源修订/文件、步骤名、迁移状态和封闭 Rust action 字段。
- [x] 加载时限制目录大小、配方总数、字符串/步骤/动作数量；拒绝重复 ID、空步骤、不安全来源路径及未知字段。目录结构固定且不允许任意深层结构。
- [x] 已逐项审查上游配方步骤、页面路径、开关目标、保护语义、回读与恢复边界并记录于映射表；安全可执行映射仍为 0/38，所有条目保持诊断态。
- [x] Android 面板在机型诊断旁展示折叠的静态覆盖摘要与步骤标签；只读固定 catalog，不查询设备页面，不展示原始来源证据，也不改变配方可执行状态。
- [x] 将安装完成页、系统依赖包、反向开关等上游安全例外建立单独规则；无法证明等价时只允许该配方诊断。
- [x] 2026-11-05：本次 Android UI 文件定向 `rustfmt --check` 与 `cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu` 通过；全工作区 `cargo fmt --all -- --check` 仍被仓库中既有格式差异阻挡，未全量重排。

> 阶段进展（2026-11-04）：建立内嵌配方目录和 Rust 严格校验器，并在 Android 面板显示机型/版本命中和“尚不执行配方”的提示。目录包含 38 条来源记录（35 个主配方、3 个版本变体）；页面步骤仍未转换为动作。目标文件 rustfmt 检查通过；全工作区格式检查受到既有差异影响，cargo check 在 Coreutils `link.exe` 与 MSVC 链接器环境问题处失败。未运行配方、未做真实手机验证。

> 阶段进展（2026-11-04）：新增只读配方计划检查器，可按当前单屏层级检查目标入口、开关类型和当前状态；没有页面身份验证时明确标为未验证，所有动作均不点击、不写入。38 条配方仍全为诊断态，动作迁移数为 0/38；真实页面导航、备份合同和写后复读尚未实现。

> 阶段进展（2026-11-05）：Android 配方诊断页新增折叠的 `AndroidRecipeCoverageReport` 静态覆盖报告，展示来源步骤数、仅分类元数据映射数、部分/缺失证据数、未支持执行数、可执行数与全局迁移门槛，并按需查看来源步骤标签、粗粒度功能面和状态。报告从固定本地 catalog 生成，按配方 ID 懒缓存以避免每帧重验；不访问手机、不展示原始源码证据或页面文本、不调用动作执行器。安全等价动作映射仍为 0/38；目标文件定向格式检查与 workspace 编译结果见本轮记录。未运行测试、启动 GUI 或连接 Android 设备。

> 阶段进展（2026-11-06）：将上游固定标签规则编码为 `AndroidUiToggleIntent`：普通功能标签映射为关闭，带指定负向前缀且同时含广告/推荐类词的标签映射为开启保护；其余负向标签拒绝生成草稿。草稿生成/检查、动作校验和只读预览从类型化意图推导目标布尔状态；旧布尔动作输入仅在与标签推导一致时兼容。安装完成组件 `com.oplus.appdetail` 继续由阻止清单保护，依赖包要求明确保留原因且未验证前禁止挂起。Task 7 安全例外规则已结构化，但 38 条配方尚未逐条映射，因此“具体配方开关语义尚未核对”门槛保留，未启用任何配方。

> 阶段进展（2026-11-06）：recipe catalog schema 升为 v3，发行源校验同步要求 v3；配方 UI 开关由自由布尔字段调整为 `disable_feature` / `enable_protection` 类型。schema v1 的旧布尔动作仅作为兼容输入，仍须通过标签语义一致性检查。38 条配方 actions 仍为空并保持诊断态；本次没有解除配方执行门槛。

> 阶段进展（2026-11-06）：上游 `run.py check/status-json` 的插电常亮与开发者选项状态已接入 Rust CLI、GUI 摘要和 status JSON schema v3。只读取固定 Android 全局设置；常亮值仅接受 0–7，开发者选项仅接受明确 0/1，其他情况显示未知并在 JSON 标记不可用。读取失败不回显原始输出，也不阻断其他状态字段；状态查询不写手机设置，尚未连接实机验证 OEM 行为。

> 阶段进展（2026-11-06）：`SetUiToggle` 配方动作新增固定页面 owner package、component 与精确标题字段；可执行配方必须有该字段，且与来源证据一致。只读预览复用页面身份检查所读取的同一层级快照，窗口焦点变化、归属未知/不匹配或标题缺失/重复时停止该步骤。自动探路报告不会持久化页面标题/Activity，生成草稿保持非执行且身份字段为空。该项没有增加导航或写入；配方仍为诊断态 38/38、可执行 0/38。`app-core` 与 `app-integration` 共 493 项库单测通过；Windows GNU 目标离线 workspace cargo check、4 个定向 Rust 文件 rustfmt 检查通过。workspace 报告 13 条位于未修改 UI 文件的 unused/dead-code 警告。真实设备/OEM 行为未验证。

### Task 8: 迁移全部机型配方

**Files:**
- Create/Modify: configs/android-cleanad/recipes/honor/**
- Create/Modify: configs/android-cleanad/recipes/meizu/**
- Create/Modify: configs/android-cleanad/recipes/oneplus/**
- Create/Modify: configs/android-cleanad/recipes/oppo/**
- Create/Modify: configs/android-cleanad/recipes/realme/**
- Create/Modify: configs/android-cleanad/recipes/redmi/**
- Create/Modify: configs/android-cleanad/recipes/vivo/**
- Create/Modify: configs/android-cleanad/recipes/xiaomi/**

**Interfaces:**
- Consumes: Task 7 AndroidRecipe format and action registry.
- Produces: 35 model directories and all 38 source recipe files (35 primary recipes and 3 version variants) represented as reviewed data with source-file and revision metadata.

- [ ] 迁移 Honor、Meizu、OnePlus、OPPO 与 realme 配方，核对每个源步骤、版本匹配和保护开关。
- [ ] 迁移 Redmi 配方与不同 Android/HyperOS 版本变体；版本差异保留独立条件。
- [ ] 迁移 vivo 配方与版本差异；渠道和系统页特殊行为采用独立 handler。
- [ ] 迁移 Xiaomi 配方与 OS 变体，确认保护类反向语义不会被当作普通广告开关关闭。
- [x] 建立 source-file 到 JSON 配方 ID 的清单；38 条目录记录均有来源路径，固定上游包含 35 个主配方文件及 3 个版本变体文件。
- [ ] 静态核对所有 JSON 字段与路径；运行 cargo fmt --all -- --check，不执行配方。

### Task 9: 实现端用户清理、通知、包状态与收尾动作

**Files:**
- Create: runtimes/app-core/src/android_cleanup.rs
- Create: runtimes/app-core/src/android_notification_channels.rs
- Create: runtimes/app-core/src/android_quickapps.rs
- Create: runtimes/app-integration/src/android_cleanup.rs
- Create: runtimes/app-integration/src/android_notification_channels.rs
- Create: runtimes/app-integration/src/android_quickapps.rs
- Create: runtimes/app-integration/src/android_package_state.rs
- Create: runtimes/app-integration/src/android_finalize.rs
- Modify: runtimes/app-core/src/lib.rs
- Modify: runtimes/app-integration/src/lib.rs

**Interfaces:**
- Read-only check/scan methods are separate from confirmed apply/restore methods.
- Each mutating method accepts explicit serial, plan, confirmation token, cancellation token and progress reporter.

- [x] Android CLI `check`/`ui-check`、`status-json`、通知渠道只读计划/复核，以及受控多目标关闭/备份恢复已接入；写入和恢复只允许专用通知渠道执行器处理识别过的设置页。
- [ ] 机型配方写操作仍未完成；38 条配方维持 0/38 可执行。
- [x] 固定清单包挂起/恢复、Vivo/iQOO 快应用服务开关和 Xiaomi MSA 处理已有设备绑定、预览/确认、执行前备份与目标复读。
- [ ] 通知渠道事务仍有受限差距：已补齐点击开关后所有成功/失败退出路径上的 AppOps 副作用清理；未知 OEM、Vivo 共用 Activity、应用列表 fallback 和上游重试策略尚未迁移。批量操作仍在首个失败/未知时停止且不自动重试；只恢复备份中的启用状态，不恢复原 importance。华为/OEM 保护规则及真实页面匹配仍需设备验证。
- [x] CLI Ctrl+C/Ctrl+Break 取消返回 130；Android 长任务已接入任务中心按 OperationId 取消。写入被中断时标为部分/未知并提示复核，不自动回滚。
- [x] Android 设备操作的任务中心暂停/继续已接入 `PauseToken`；暂停请求在当前 ADB 命令完成后的安全边界生效，取消会唤醒等待并阻止后续命令。设备检查、ADB 工具安装和 USB 驱动安装保持仅可取消，不显示不安全的暂停按钮。未做 GUI 或设备验证。
- [x] `finalize finish` 与 `dev-off` 已接入 provider/CLI；Android 页面提供插电常亮独立恢复入口。独立恢复必须选择含原值的同设备备份，先保存当前值并写后复读，不发送 HOME；CLI `finalize finish` 仍会按既有语义发送 HOME。开发者选项按无线调试、开发者选项、USB 调试顺序执行，USB 最后关闭，断连无法复读时报告未知而不宣称成功。
- [x] 已实现的包状态写入后复读目标状态；不匹配时报告失败计数并保留备份。
- [x] 新增文件定向 rustfmt 与 `cargo check -p app-ui --locked --jobs 4` 通过；未运行全 workspace 格式化或测试。

> 阶段进展（2026-11-04）：通知渠道读取只使用系统脱敏的 `dumpsys notification` 输出，不请求通知正文，候选默认不勾选且当前没有写入路径。Vivo/iQOO 快应用禁用前创建同设备设置备份，关闭开关后复读；只有计划要求时才停止固定包 `com.vivo.hybrid`，失败会报告部分完成并保留备份。CLI/UI 已提供入口；本阶段定向格式检查通过，未运行设备、构建或测试验证。

> 阶段进展（2026-11-06）：增加单渠道关闭与同设备备份恢复事务，并接入 GUI/CLI。每次仅一个目标；执行前检查设备绑定、渠道资格、当前状态与 AppOps 模式，保存执行前渠道状态；打开通知设置后要求窗口归属稳定、精确渠道标题和唯一带已知“允许通知”标签且 checked 状态已知的开关，再重新读取目标后点击。写后复读 UI 与系统渠道状态；仅对 `default → allow` 的 AppOps 副作用写回 `default` 并复核；发现同应用其它渠道/应用通知状态变化时尝试撤销当前目标并复读。恢复必须指定同设备备份，且备份中必须有唯一渠道记录；预览显示精确包名、渠道和目标状态，只恢复启用状态，不恢复重要性等级。本机备份索引/清单没有抗篡改签名；当前确认流程不防范本机有权用户手工篡改备份。未知页面、未知权限模式、复读不完整或失败时不宣称成功，执行前备份保留。首版不发送 HOME、不设置临时常亮、不实现应用通知列表 fallback；Vivo 共用 Activity 暂不支持；不支持批量操作。未运行设备或 GUI 验证。

> CLI/界面补充（2026-11-06）：`android channels disable` 与 `android channels restore` 都默认只显示预览；只有显式 `--apply` 并在交互终端输入对应精确短语才执行。GUI 仅允许单目标关闭或从选定本机备份恢复，切换设备、渠道或备份会使预览失效。CLI 和 GUI 都会保留执行前备份 ID。GNU Windows 目标 `cargo check -p app-ui` 与 `cargo check -p app-cli` 通过；涉及的 `rustfmt --check` 通过。未连接 Android 设备，OEM 页面运行时行为仍未验证。

> 批量操作迁移补充（2026-11-06）：GUI 和 CLI 现支持最多 512 个渠道目标的关闭批次，以及从已验证同设备备份中读取多个渠道目标的恢复批次。点击/输入最终确认后，执行器先在设备锁内核对整批预期状态、保护条件和每个应用的 AppOps 可读性，再创建一份包含所有目标当前启用状态的本机执行前备份；随后按确定顺序复用单渠道页面识别、写后系统/UI复读及副作用检查。首个失败、取消或未知结果会停止剩余项，返回已完成数量、统一备份 ID 和停止原因；不声称批次原子，也不自动重试。恢复预览要求来源备份中的所有渠道记录均能在当前设备安全识别；恢复后的备用快照可记录全部目标当前状态。旧版多渠道失败提示、每项单独备份及上游 chan-fast 临时常亮/HOME 收尾未迁移；Vivo 共用 Activity、应用通知页列表 fallback 和未知 OEM 仍保持拒绝。涉及文件定向 rustfmt 与 GNU Windows 目标 `cargo check -p app-core -p app-integration -p app-ui -p app-cli --locked --offline --jobs 4` 通过（仅有 app-ui 既有 unused/dead-code warnings）；未运行测试、GUI 或设备变更。

> MSA 联网限制迁移补充（2026-11-06）：对 `com.miui.systemAdSolution` 与 `com.miui.msa.global`，仅在系统 `cmd connectivity help` 明确列出包联网读写及 chain3 读写命令时应用联网限制。执行前读取并备份原包级 allow/deny 值；挂起复核成功后停止 MSA 进程、写入包级拒绝和 chain3 启用状态，并精确复读。恢复预览读取备份的原包级状态，联网策略写入并复读成功后才解除挂起；原值为 deny 时不会改成 allow。缺少完整接口时按上游语义只挂起，UI/CLI 明示联网限制未执行；状态未知时不生成变更计划。Android 备份升为 schema v3，继续接受 v1/v2 清单；新联网记录只允许固定 MSA 包名并要求同包挂起记录。chain3 是共享系统状态，按上游行为启用后不主动关闭；备份只恢复包级联网值。目标 GNU Windows 全 workspace 离线 `cargo check --locked --jobs 4` 与六个修改文件的定向 `rustfmt --check` 通过；仅保留既有 13 条 app-ui 未使用代码警告。未运行测试、GUI 或真机操作；设备/OEM 实际命令支持仍未验证。仓库 `.git/objects` 不可用，无法依赖 Git diff/status 完成 SCM 审查，改动按源码与调用点逐项复核。

手动组件备份同样在设备支持联网接口时自动捕获 MSA 原包级 allow/deny 值；CLI 在确认前后对比完整快照，避免把预览后的状态变化静默写进备份。旧版或不含联网记录的备份恢复时不会猜测或更改 MSA 联网策略。

### Task 10: 迁移机型探路、配方生成、自检与提示模板

**Files:**
- Create: runtimes/app-core/src/android_adaptation.rs
- Create: runtimes/app-integration/src/android_adaptation.rs
- Create: runtimes/app-cli/src/android_adaptation_cli.rs
- Create: configs/android-cleanad/prompts/**
- Modify: runtimes/app-core/src/lib.rs
- Modify: runtimes/app-integration/src/lib.rs
- Modify: runtimes/app-cli/src/main.rs

**Interfaces:**
- Exposes explore(serial, cancellation) -> AndroidExplorationReport。
- Exposes generate_draft(report, selected_actions) -> AndroidRecipeDraft。
- Exposes validate_draft(draft) -> Vec<AndroidRecipeDiagnostic>。

- [x] 探路只调用设备读屏/只读状态接口，报告脱敏且不自动应用建议。
- [x] 配方生成器将人工勾选项保存到 Windows 当前用户 drafts；不覆盖 configs 内置配方，保存前后重新自检，所有草稿保持不可执行。
- [x] 自检检查 schema、危险动作、系统/型号匹配、恢复定义、保护词和大小限额；草稿不提供写入设备的执行器。
- [x] 上游 AI 提示模板已改写为本地中文版本，支持产品内查看/显式复制；不联网发送设备内容。
- [x] CLI 已接入 `android explore [--output]`、`android adapt gen/check` 与 `android adapt draft save/list/show`；生成保存需人工选择并重新自检；离线自检不连接设备或证明机型兼容。
- [ ] 运行 cargo fmt --all -- --check 和 cargo check -p app-core -p app-integration -p app-cli。

> 阶段进展（2026-11-05）：新增单屏只读探路报告、人工选项生成草稿和自检逻辑；草稿固定绑定上游提交 `ed1cef11e955262caef20a4a90a7c7fe933f816c`，校验设备报告、型号/build、唯一控件绑定和受限动作，永远不可执行。Windows 用户数据目录持久化接口具备大小/数量限额、重解析点检查、防覆盖和重新自检；GUI 可人工编辑、保存、列举和查看，CLI 可保存/列举/查看并通过 `explore --output` 创建脱敏新文件。未将设备页面文本或原始层级写入报告。上游提示模板已作为本地帮助页面内容接入并可显式复制；`adapt gen/check` 也已接入 CLI，离线自检不会连接设备或证明机型兼容。多页设备导航仍未实现。

### Task 11: 实现 Android CLI 能力

**Files:**
- Create: runtimes/app-cli/src/android_cleaner_cli.rs
- Modify: runtimes/app-cli/src/main.rs
- Modify: runtimes/app-cli/Cargo.toml

**Interfaces:**
- antidefender-cli.exe android <action> 暴露设备扫描、检查、备份/恢复、配方、渠道、包挂起、快应用、收尾、status-json 和高级适配命令。
- `android platform-tools install [--confirm]` 复用固定官方安装器，不连接设备；下载/安装前显示来源与哈希并要求交互终端精确确认。
- Android 设备写操作必须显式指定 --serial，并以 `--confirm` 或 `--apply` 进入交互精确确认；Platform-Tools 本机安装不访问设备、不带 serial，但下载/安装必须提供 `--confirm` 并通过同一交互精确确认。

- [ ] 移植上游命令语义，不复制 Python 参数解析或脚本执行机制。
- [x] `android check` 与 `status-json` 只读报告插电常亮 0–7 bitmask、开发者选项明确 0/1 与不可用状态；status JSON schema v3 不回显原始设置输出。
- [x] JSON 输出只含受限状态/摘要；不返回明文序列号、通知正文或完整应用清单。
- [x] 对不支持 action、缺少 serial、无效确认和取消提供稳定退出码；未知配方不会执行，且仍无可执行配方动作。
- [x] Android 命令分发已接入现有 `main.rs`；未扩大其他 CLI 模式。
- [x] 固定版本 Platform-Tools CLI 安装复用已有官方来源、哈希校验与防覆盖实现；本机安装须预览并精确确认，不要求设备序列号。
- [ ] `cargo fmt --all -- --check`：全 workspace 仍有未改 UI 文件格式差异，本阶段不自动重排。
- [x] Android CLI 定向 `rustfmt --edition 2021 --check` 与 `cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu` 通过；本轮检查后仍有既有 warning。

> 阶段进展（2026-11-05）：CLI 已接入设备列表、固定组件扫描、通知渠道只读计数/指定项预览/指定项状态复核、受限 `status-json`、设备/页面只读检查、单屏探路及脱敏报告导出、机型草稿保存/列举/查看与离线 `adapt gen/check`、备份列表/受限 `backup inspect`、组件/快应用受限备份恢复、快应用状态/禁用/恢复、组件挂起/恢复和 `finish`/`dev-off`。所有设备操作显式绑定 `--serial`；写操作先显示计划，要求交互终端、`--confirm`/`--apply` 和完整确认短语。错误分类为参数/确认错误 2、操作失败或结果未知 1、取消 130；设备错误输出会脱敏 serial，取消可能发生于部分变更后并提示复核备份。没有开放任意 shell/Python 执行。上游全部命令覆盖仍未完成。

> 2026-11-05 CLI parity 补充：按上游 `run.py` 无参数及 `-h/--help` 的帮助语义，Rust `android` 无子命令和 `android -h/--help` 现在本机显示用法并成功退出；帮助路径不初始化 ADB 访问、不连接设备、不读取备份或配方。该补充不改变“移植上游命令语义”整体未完成状态。定向 rustfmt 已通过；首次 `app-cli` cargo check 与 `app-platform-windows` 的并行修改重叠，未定义常量错误已由对应改动修正；随后 `cargo check -p app-cli --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --offline` 通过。未运行测试、构建、GUI 或设备操作。

> 2026-11-05 CLI 静态覆盖报告：新增 `android recipe-coverage [--recipe <ID>]`，从应用内嵌的固定配方 catalog 汇总所有配方或单条配方的步骤、来源证据状态、未支持步骤、安全门槛和可执行计数。此只读命令不创建 ADB provider、不连接设备、不显示原始来源步骤/行号/页面证据，也不解除 38 条配方的诊断态或 0/38 可执行门控。定向 rustfmt 与 `cargo check -p app-cli --locked --offline --jobs 4` 通过。未运行测试、发布构建、GUI 或设备操作。

> 2026-11-06 CLI JSON 静态审计：`status-json` 由 schema v2 固定 DTO 校验且上限 256 KiB；`channels export` 上限 4 MiB，仅含营销候选包名/渠道 ID/名称；`explore --output` 与 `adapt draft show` 分别受 1 MiB 报告/草稿存储限制，不含 serial 或手机原始页面文本；`backup export` 只导出有效索引中经校验、上限 4 MiB 的单份用户备份，并提示其设备身份摘要及应用状态属于敏感信息。CLI JSON 路径不输出明文设备 serial、通知正文或完整应用清单。仅静态检查，未连接设备或验证真实输出。

> 2026-11-06 Android CLI 只读缺口复核：上游 `run.py devices/check/ui-check/status-json/chan-scan/quickapp` 的安全只读部分已分别由 `devices`、`check`、`ui-check`、`status-json`、`channels` 和 `quickapp check/status` 覆盖；`components`、单屏 `explore` 及本地 `recipe-coverage`、备份盘点/检查、草稿自检也已有有界入口。`fast.py ls/scan` 的剩余输出是设备页面文字和逐项开关名称/状态；现有 Rust `ui-check` 有意仅返回页面几何与聚合计数，开放逐项 UI 文本会扩大敏感输出面。上游 `check/status-json` 的开发者状态、输入拦截、折叠状态和常亮值尚无足够安全的可验证观察契约，补齐需要 app-core/integration；快应用使用次数属于行为数据；`backup` 会采集广泛应用/设置/通知数据并写本地文件；`adapt check`、recipe、通知渠道关闭/恢复、包挂起和 finalize 均不属于只读流程。因本轮限制为 CLI-only 且要求不把未知状态算成功，没有发现可独立安全迁入的缺失只读能力；不添加重复入口或占位命令。此结论是上游语义与当前 Rust CLI 的静态对照，未连接设备。

> 后续迁移进展（2026-11-06）：上条缺口复核之后，`check/status-json` 已补入固定全局设置 `stay_on_while_plugged_in` 与 `development_settings_enabled` 的只读读取；分别严格限制为 0–7 与 0/1，错误或其他值按未知处理。随后状态 JSON v4 加入 `foldOpenLikely`，仅表示屏幕宽高比大于 0.8 的上游启发式；尺寸不可读时置 `null`，不能证明铰链或物理折叠状态。输入拦截探测会发送 `input keyevent 0`，不在 Rust 只读状态检查中复刻，继续列为未确认。页面开关仍未映射。

### Android CLI 固定版本 Platform-Tools 安装入口（2026-11-06）

- 新增 `android platform-tools install [--confirm]`；不带确认参数只显示固定版本、Google 官方下载 URL、SHA-256、相对安装目录和许可证信息，不下载文件。
- 确认后要求 stdin/stdout 都连接交互终端并完整输入固定短语，随后调用现有安装器；仍受固定 manifest 校验、共享 WinHTTP HTTPS 流式下载与 Google 官方 URL 限制、ZIP 条目/大小限制、ZIP 与三个必需文件各自 SHA-256 校验、ADB 版本验证、暂存清理与已存在版本不覆盖保护约束。管理副本在探测时再次核对固定文件摘要；已存在目录不完整、包含重解析项或摘要不符时停止且不执行其中的 ADB。命令不要求 `--serial`，也不会发现、连接或修改 Android 设备。
- 独立代码审查补齐了下载器定位、stdout TTY 确认、必需文件逐项摘要核验和 managed ADB 候选路径去重校验。三个逐文件摘要由临时下载并先校验固定 archive SHA-256 的 Google 官方 ZIP 计算；审计 ZIP 和临时目录均已删除。
- Rust 发行包校验与 Windows 构建输入校验同步固定三个必需文件路径和摘要，配置清单或摘要漂移时构建/暂存核验失败。
- 仍有本机并发篡改窗口：管理目录可写的前提下，哈希检查到创建 ADB 进程之间存在 TOCTOU；本阶段没有为运行库设置新的 ACL 或进程句柄级映像校验。设备验证前不宣称抵御同权限恶意并发替换。
- 定向 `rustfmt --check` 与本地工具链 `cargo check -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。本轮未运行测试、GUI、设备连接或 Platform-Tools 安装器。

### Task 12: 实现 Rust Android 工作页和后台任务接线

**Files:**
- Create: runtimes/app-ui/src/android_device_panel.rs
- Modify: runtimes/app-ui/src/app.rs
- Modify: runtimes/app-ui/src/lib.rs

**Interfaces:**
- Produces: AndroidDevicePanel::new(provider)、poll(context)、show(ui, host_busy)、is_busy()、current_task_progress()、take_log_messages()。
- UI writes call shared Android provider; page does not reimplement recipe/backup logic.

- [x] 在 Page 增加 Android 设备工作页并归入“系统维护”，保留现有七分类。
- [x] 页面打开只运行 ADB/USB/设备状态只读检查，并读取本机备份索引；不自动改手机设置或跑配方。
- [x] 展示设备连接/驱动/支持状态与功能入口；每个手机任务固定绑定用户选择的设备。
- [x] 已接线的耗时动作使用现有 BackgroundTaskHandle/TaskReporter，进度和过程日志汇入共享控制台。
- [x] 包挂起/恢复入口显示逐项预览、设备目标和前置备份状态；设置改变需用户确认。
- [x] 当前报告完成/失败数量、失败项原因和备份 ID；Android 设备会话任务可在命令边界暂停/继续。取消后的恢复仍依具体操作结果提示。
- [x] 定向 rustfmt 与 `cargo check -p app-ui --locked --jobs 4` 通过；未运行测试或 GUI。

> 阶段进展（2026-11-04）：Android 页新增通知渠道只读候选、Vivo/iQOO 快应用预览与确认、单屏机型探路；异步消息带选中设备序列号，切换后丢弃旧设备结果。UI 展示确认短语及关闭服务时的 `com.vivo.hybrid` 停止影响。用户操作均接入现有后台任务中心。新增部分尚未编译或启动 GUI，因此旧阶段的 cargo 记录不覆盖本阶段。

### Task 13: 迁移帮助、更新/反馈流程与 Windows 发布资料

**Files:**
- Create: documents/demands/20261104-Android用户帮助与机型支持说明.md
- Create: licenses/third-party/AndroidAdCleaner-MIT.txt
- Create: configs/android-cleanad/UPSTREAM.md
- Modify: README.md
- Modify: scripts/BuildDefenderExe.ps1
- Modify: scripts/release/FinalizeAntiDefenderRelease.ps1

**Interfaces:**
- Windows 发布继续使用 AntiDefender Rust GUI/CLI；Android 配方、配置、帮助和许可证进入同一安装目录。
- 不迁移上游 Python GUI、PyInstaller spec、Inno Setup、macOS 构建/公证、百度网盘或自动 Git 推送脚本。

- [x] 已形成 `documents/demands/20261104-Android用户帮助与机型支持说明.md`，并加入应用内“Android 帮助”页面及发行资源清单。
- [x] Android 帮助页已加入不带查询参数的 GitHub 问题模板入口；仅用户手动打开、填写和提交，不自动附加设备或日志。
- [x] 按用户确认不迁移上游 Supabase 匿名诊断日志上报：上游载荷含设备/电脑信息、日志、诊断及安装标识，服务端保存策略无法核实；反馈入口仅保留人工点击打开的 GitHub Issue 模板链接，不生成本地草稿、不自动附加设备或日志。
- [x] 帮助页补充首次连接、隐私说明和 `adapt gen/check` 示例；不提供本地反馈输入、预览或复制功能。
- [x] 构建清单已纳入 Android 策略/配方、Platform-Tools 配置、来源清单、许可证、应用内帮助与本地提示模板。
- [x] 发行脚本含 Android 本地源码及 Python GUI/运行时、PyInstaller、设备备份等拒绝规则；只通过 AST/路径规则静态检查，未运行实际构建/发行。
- [x] 来源清单记录 AndroidAdCleaner 远程地址、固定提交、MIT 许可证及 Google Platform-Tools 来源，并固定修订与 SHA-256 校验。
- [ ] 全功能迁移映射、许可证和发行清单核验通过后，删除本地 `runtimes/android-cleanad` 源码副本；仅记录远程地址，不删除或修改远程仓库。
- [ ] `cargo fmt --all -- --check` 通过；当前未改 UI 文件仍有既有格式差异，不进行全仓自动重排。
- [x] `cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 于 2026-11-05 通过；未改模块仍有 warning。GUI 主程序构建另按用户明确要求执行。

> 2026-11-05 续迁移记录：帮助页新增无查询参数的 GitHub Issue 模板入口；打开、填写与提交均由用户主动操作，不自动附加设备/日志数据。上游 Supabase 诊断上报不迁移，因载荷含设备与日志信息且服务端数据处理无法核实。此前实现的本地反馈草稿已按用户“仅迁移 GitHub 模板链接”的范围确认移除；后续定向格式检查尚待执行。

> 2026-11-05 范围更正：帮助面板只保留固定、无查询参数的 GitHub `issues/new/choose` 链接；已移除本地草稿输入、预览、复制与模型。用户需在 GitHub 页面自行选模板、填写并提交。链接不自动附加设备或日志；本轮格式检查待执行，未运行网络请求。

### 本轮六个迁移子任务进展（2026-11-05）

1. **通知渠道变更准备**：新增按当前设备重新扫描并复核精确选择项的只读计划；不请求通知正文、不写设备。通知设置页面身份确认、唯一开关识别、副作用检查、备份/回滚和写后复读尚缺，因此未提供执行入口。
2. **机型草稿持久化**：新增 Windows 本地用户目录草稿存储接口，限制单份 1 MiB、最多枚举 20,000 份，使用新 ID、不覆盖旧草稿、写入后重新自检；本地编辑、保存/列举/查看 UI/CLI 均已接入，均未连接设备。
3. **机型配方映射审查**：确认 38/38 个上游配方来源存在，301 个步骤名及顺序与目录记录一致；逐项语义审计确认当前 schema 缺少可信活动页面身份、控件行关系、完整保护快照、写后复读与失败回滚，安全等价映射保持 0/38，未标记任何可执行配方。
4. **状态 JSON**：新增固定字段、大小和计数边界的设备摘要；显式设备会话绑定，序列号不进入 DTO；锁屏采用 tri-state，折叠开启倾向仅作为屏幕几何启发式，输入拦截明确未确认。
5. **GUI 通知渠道预览**：本轮首次接入时仅展示前 100 项；该限制已在后续轮次移除，现改为搜索和虚拟滚动。候选仍默认未选，只生成只读预览。
6. **CLI 状态与预览**：新增 `android status-json --serial` 与 `android channels preview --serial --channel PACKAGE:CHANNEL_ID...`；后者仅显示所选项，不提供写入路径，未知/重复参数会拒绝。后续增加参数/确认错误、操作失败、取消的稳定退出码和 serial 脱敏；取消后状态可能部分完成，用户需检查设备和备份。

> 本轮完成模块注册与定向静态格式检查：7 个功能源文件、app-core/app-integration 模块注册通过 `rustfmt --check`；app-platform-windows 的 `lib.rs` 存在大量既有格式差异，未对该整文件自动重排，以免引入无关改动。未运行构建、测试、GUI 或真实设备验证；`.git/objects` 缺失，未使用 Git 操作。

### 后续六个迁移子任务进展（2026-11-05）

1. **Android 只读诊断 CLI**：新增 `android check --serial` 与 `android ui-check --serial`。诊断限定固定属性/配方摘要；页面检查只返回屏幕尺寸与节点计数，不输出页面文字、资源 ID 或 XML。读屏器的设备端临时文件仅 best-effort 删除，仍未验证设备断连时清理结果。
2. **草稿与收尾 UI/CLI 接入**：草稿手工编辑、自检、持久化、CLI save/list/show 已接入。`finish`/`dev-off` 已接入 UI 与 CLI，沿用 provider 的设备绑定、状态复核、确认、备份/回滚；USB 调试最后关闭后若无法读取复核，显示结果未知/可能仍启用。未做类型编译、GUI 或真机验证。
3. **Android 通知候选 UI**：改为全量搜索与虚拟滚动，不再截断前 100 项；筛选保留所选项，重扫或换设备清除旧状态。没有增加通知写入 API。
4. **配方页面身份安全审查**：确认 `uiautomator dump` 层级没有可信的活动窗口包、标题或页面 owner。唯一可见标签不能证明目标页面；没有实现伪页面指纹，38 条配方维持诊断态，当前安全等价可执行映射为 0/38。
5. **发布来源和许可**：固定 AndroidAdCleaner 上游修订 `ed1cef11e955262caef20a4a90a7c7fe933f816c` 与 Platform-Tools 37.0.1 SHA-256；复制并核验 MIT 许可，新增来源清单。发行规则仅拒绝 `runtimes/android-cleanad` 源码，允许必要的 `configs/android-cleanad`。PowerShell AST、路径规则、来源/hash 字符串和许可证哈希静态检查通过；未执行构建或发行。
6. **映射与支持说明**：现有 Android 上游映射表已更新为只读、部分迁移、仅诊断、未迁移等状态；本地用户帮助/机型支持说明及产品内帮助页、人工提示模板查看/显式复制已接入，并纳入 Windows 构建/发行清单。固定上游的 38 条机型配方逐项语义已审计，动作映射仍为 0/38。上游更新提示/匿名反馈、完整上游命令集、任务暂停/继续、多页导航与安全写入仍未完成。

> 2026-11-05 独立复核：CLI 错误语义、Android 帮助页、备份跳过原因、通知保护词与配方语义审计均做了静态检查；本轮汇总后重新执行定向 `rustfmt --check` 与发布脚本静态检查。`app-platform-windows/src/lib.rs` 有既有整文件格式差异，未自动重排。未运行构建、测试、GUI、Android 设备或 Windows 系统操作；当前工作区没有 Git 元数据，未执行 Git 操作。

### 最近六项迁移子任务进展（2026-11-05）

1. **产品内帮助与提示模板**：新增 Android 帮助页和本地人工指引模板；模板只在用户点击后复制，不自动读取设备或联网发送。帮助和模板已加入构建/发行输入清单。
2. **备份恢复跳过原因**：组件恢复预览按条列出固定类型的跳过原因；当前设备状态未知时停止生成计划，避免把未知状态伪装为安全跳过。
3. **提示隐私边界**：提示内容明确禁止提供序列号、IMEI、账号、通知正文和完整应用列表；迁移后文本本地可见，分享由用户控制。
4. **通知保护规则审查**：对比固定上游保护语义后，补充繁体“運營”候选词；渠道操作仍为只读，不以关键词扫描结果授权写入。
5. **CLI 错误与取消契约**：参数/确认错误返回 2，设备或操作失败/状态未知返回 1，Ctrl+C/Ctrl+Break 返回 130；设备标识在错误输出中脱敏。取消可能发生于部分写入后，要求检查设备和备份。
6. **38 条配方语义审计**：38 条记录对应 35 个主配方目录和 3 个版本变体，301 个来源步骤逐项归档；因缺可信页面身份、控件行绑定、全量保护快照、写后复读和回滚，动作映射保持 0/38。

### 下一组六个迁移子任务进展（2026-11-05）

1. **Android 面板取消**：长任务已通过 OperationId 接入统一任务中心；只读任务取消记为 Cancelled，手机/驱动写任务中断记为 Partial/Unknown 并提示检查状态与备份。取消不回滚。
2. **通知渠道 verify API**：core/integration 新增按明确选择项复核状态的只读 API；未知/不完整解析不当作关闭，不提供变更授权。上游 dumpsys 格式与 OEM 差异未真机验证。
3. **备份检查 CLI**：新增 `android backup inspect --id [--serial]`，只汇总类型/数量；显式 serial 时复核设备绑定。不会输出 serial、路径、包名、渠道 ID、目标值或原清单，也不承诺专用恢复必定可执行。
4. **Android 诊断状态**：`android check` 新增锁屏 tri-state，只接受 `dumpsys window policy` 中明确且一致的布尔字段；缺失、冲突、畸形、超时/失败或截断均为 Unknown。折叠态和输入拦截继续为 Unknown；状态 JSON 尚未更新，且 OEM 输出尚未真机验证。
5. **更新/反馈隐私审计**：确认版本查询不带设备字段但服务器可见源 IP；GitHub 反馈默认附带的诊断原样包含 ADB serial；错误日志虽经用户预览和确认，仍可能含其他设备 serial/路径并带随机 install ID。该上游发送通路暂不迁移，须先修复完整脱敏并做字段级选择/确认。
6. **通知渠道 verify CLI**：新增 `android channels verify --serial --channel PACKAGE:CHANNEL_ID...`，只输出用户显式选择的状态和聚合计数；不读取通知正文、不输出系统原文、不写设备。

> 本组六项汇总静态检查（2026-11-05）：13 个 Android Rust 功能源文件及 core/integration 模块注册的定向 `rustfmt --check` 通过；帮助/迁移文档 Markdown 围栏、补丁标记与尾随空白核对通过；PowerShell AST、MIT pin、构建/发行帮助资源路径、配方目录/记录数与本地源码排除规则静态检查通过。未编译或运行测试；未启动 GUI/设备，也未访问或修改远程仓库。

### 后续状态与窗口诊断迁移进展（2026-11-05）

1. **状态 JSON schema v2**：将锁屏状态纳入三态摘要，只接受系统窗口策略中明确且一致的布尔字段；`schemaVersion` 升为 2。折叠状态和输入拦截仍列为未确认字段。旧消费者必须显式识别 schema 版本；未做二进制兼容或真实设备验证。
2. **窗口归属提示 API**：新增只读解析和 ADB provider，分别记录 `mCurrentFocus` 与 `mFocusedApp` 的有限归属信息；原始 dumpsys 不会进入结果或日志，缺失、冲突、格式异常、超限和多显示器重复均不猜测。窗口 owner 不是设置页身份、控件证据或安全写入授权。
3. **通知渠道 GUI 复核**：页面可对用户明确选择的渠道执行只读状态复核；结果绑定当前设备，换设备、重扫或改变选择后失效。仅显示状态和未知计数，不提供关闭/恢复操作。

> 本节为后续增量记录，修正了早期阶段记录中“status JSON 尚未更新”的当时状态；当前状态以 schema v2 为准。定向格式检查已通过；尚未构建、测试、启动 GUI 或连接 Android 设备。

### 本组六项迁移子任务进展（2026-11-05）

1. **上游版本检查核心与传输**：新增严格三段数字版本比较和 Windows 只读 GET；仅请求固定官网/GitHub 地址，响应上限 64 KiB、超时 8 秒、只允许 HTTPS。请求不包含设备/电脑/安装标识、不跟随重定向、不下载或安装；远端仍可见请求源 IP。该次历史接线原用固定系统 curl，已由后续 WinHTTP 记录替换。
2. **本地反馈草稿模型（已按后续范围更正移除）**：此前增加的只含版本与用户文字的内存类型不属于用户确认的“仅 GitHub 模板链接”范围，已从 Rust core/UI 删除。
3. **窗口归属观察 CLI**：新增 `android window-observe --serial <SERIAL> [--show-owner]`，默认隐藏 owner；原始 dumpsys 和 serial 不输出。显示 owner 仍不证明活动页面身份，也不授权设备动作。
4. **上游版本检查 CLI**：新增无参数 `android upstream-version-check`，只比较固定 AndroidAdCleaner 迁移基线 `0.3.1`，明确这不是 AntiDefender 更新；输出固定发布页和源 IP 提示。
5. **反馈 UI（已按后续范围更正）**：此前增加的本地用户文字输入、预览和复制控件已删除；当前只保留用户点击打开 GitHub 模板的链接。
6. **帮助与映射文档**：上游映射表和用户帮助同步 schema v2、窗口归属、渠道复核、版本查询、反馈边界和 CLI 命令。

> 独立复核发现并修正版本查询通过可覆盖 `SystemRoot` 环境变量定位 curl 的风险，现改由 `GetSystemDirectoryW` 获取系统目录。汇总后对本轮涉及的 12 个 Rust 文件执行定向 `rustfmt --check` 通过；帮助/计划/映射文档与产品帮助的围栏、冲突标记和尾空白静态核对通过。未编译/测试、启动 GUI、连接设备或发起网络请求。全量迁移仍未完成：38 条配方仍无可安全执行映射，通知渠道写入/恢复及远程反馈发送未迁移；本地源码副本继续保留。

### 本轮六项迁移子任务进展（2026-11-05）

1. **上游 CLI 剩余安全入口**：增加 `android adapt gen` 与本机离线 `adapt check` 别名；生成操作复用有大小限制的 JSON 输入和 Rust 草稿自检/存储，只生成不可执行草稿。其余 CLI 缺口包括手机交互式 `adapt check`、完整通用快照创建/逐项恢复等，未以空实现代替。
2. **后台任务暂停/继续**：`PauseToken` 记录请求中、已暂停、继续中和实际运行状态；支持的 Android 设备会话任务在每条 ADB 命令前检查暂停，并在暂停期间每秒复核设备状态。取消唤醒等待；断连/未知停止后续命令。Platform-Tools、设备枚举和 USB 驱动任务不可暂停。同一 serial 设备锁在暂停时保留，其他任务需等原任务恢复或取消。
3. **机型配方语义覆盖**：当前 schema v3 catalog 将 38 条配方、301 个来源步骤逐项映射为仅标签级功能面元数据；9 项逐条/执行安全门槛仍未解除，所有步骤为 `unsupported`、配方保持 `diagnostic_only`、动作数 0。可执行配方仍为 0/38。
4. **通知渠道写入可行性**：核对 Android SDK/AOSP 后未发现稳定公开且适用于任意第三方渠道的关闭/恢复接口。隐藏系统 Binder 与不稳定 Shell transaction 不接入；现有备份仅保存 enabled 状态，无法精确还原原重要性。维持只读扫描、预览与状态复核。
5. **上游反馈隐私审计**：上游远程报告含设备/电脑信息、日志、诊断载荷和 install ID；GitHub 反馈存在 serial 未脱敏、长正文可能复制到剪贴板等问题，且服务端实现缺失。远程提交与本地反馈草稿均不迁移，只保留 GitHub 模板链接。
6. **Windows 构建/发行输入**：补入 `configs/android/usb-driver-sources.json` 必需文件、JSON 结构检查和主程序 SHA 清单；发行必需项验证其存在和非空，并拒绝本地 Android 源码、Python/PyInstaller 与设备备份路径。后续纳入 3 个上游 VID 检测项后共 18 条，新增 Honor/Meizu/Qualcomm 均未核实签名者，仍由安装器 fail closed。未构建/发行，最终 ZIP 未核验。

> 2026-11-05 驱动映射补充：按固定上游 Windows USB 品牌表，将 Honor `339B`、Meizu `2A45`、Qualcomm `05C6` 加入本地驱动来源清单，仅用于只读设备识别与来源提示；其 `acceptedSignerNames` 保持空，安装器现有门控会拒绝安装。配置 JSON 和 VID 唯一性已做静态验证；未枚举真实 PnP 设备、下载厂商驱动或安装。

### 受限备份恢复 CLI 补齐（2026-11-05）

- 新增 `android backup restore components` 与 `android backup restore quickapp`，显式绑定设备序列号和备份 ID；默认只预览，`--apply` 后再走原有交互式精确确认流程。
- 两类恢复仍分别调用既有组件与快应用恢复 provider，保留设备/备份身份核对、执行前备份、执行后复读；不新增通用设置恢复，也不宣称通知渠道、界面开关等未支持类型可恢复。
- 源码审查确认 `--apply` 重复参数会拒绝，未知恢复范围会拒绝，未开放 arbitrary shell 或 Python 配方执行。定向 `rustfmt --check` 已通过；workspace 编译已于 2026-11-05 在本轮代码状态下通过，仍有既有 warning。

**本轮独立代码审查与验证：** 修正 `app.rs` 的多余闭合符、`android_finalize.rs` 缺少的取消检查函数、`android_app_update.rs` 的 `Result` 错误转换，并清除 Android CLI 的未使用导入。项目内 rustfmt 对 10 个定向 Rust 文件通过；部分 UI 文件整文件格式检查仍有既有差异，未自动重排。`cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu` 成功，仍有未改模块 warning。未运行测试、构建发布程序、GUI 或真实设备。

### 只读终端能力补齐（2026-11-05）

- 新增 `android channels export --serial <SERIAL> --output <ABSOLUTE_PATH>`：复用现有只读扫描器，将本次候选包名、渠道 ID 和渠道名写入受限 JSON。输出上限 4 MiB；要求绝对路径、已存在且不含符号链接/重解析点的普通父目录，并以 `create_new` 拒绝覆盖。扫描结束后、打开文件前再次校验路径层级以缩短竞态窗口；导出不含 serial、通知正文或原始系统响应，不改变手机状态。
- 新增 `android quickapp check --serial <SERIAL>`，`list` 为同义入口：复用固定 allowlist 扫描并显示安装、挂起与运行状态。包清单读取失败则返回错误，不把未知误报为未安装；挂起/运行读取不完整显示未知。不会读取使用统计，不输出原始包名或完整应用清单。
- **已补齐上游 parity（2026-11-06）：** `android quickapp check/list` 现在在已有固定清单安装/挂起/运行检查之外查询 `hap://app/x`，CLI 与 Android 面板仅显示固定 quick-app allowlist 是否匹配或状态未知；没有重复实现包状态检查。
- 对照固定上游命令及 AOSP `PackageManagerShellCommand` 输出格式：无结果为精确 `No activities found`；有结果为声明总数、`Activity #i:` 索引行和 `package/activity` 行。解析器逐项核对总数、索引和完整行数；stdout 限 64 KiB、257 行、最多 128 项。原始 Activity/package 名及 stdout 仅在内存中解析，不进入结果、任务消息或持久日志。
- 固定查询失败、取消、超时、非零退出、截断、越界或输出结构不可信均返回“未知”；未识别到 allowlist 包不代表没有其他 handler、广告已被阻止或链接已打开。定向 `rustfmt --check` 通过；未新增/运行测试、未运行 Cargo、未构建/启动 GUI、未连接设备或验证 OEM 运行时输出。本项保持只读，不导航或写设备。

### Android 快应用链接处理器实现与运行验证边界（2026-11-06）

上面的 `quickapp check/list` 已补齐 `hap://app/x` 只读处理器识别。输出格式依据固定上游命令和 [AOSP PackageManagerShellCommand](https://android.googlesource.com/platform/frameworks/base/+/525db8eac45707d98bb170905df754913651ec1a/services/core/java/com/android/server/pm/PackageManagerShellCommand.java#1430) 复核：无结果为精确 `No activities found`；有结果时为声明总数、顺序编号 `Activity #i:` 与 `package/activity` 行。实现据此校验总数、连续索引和完整输出结构，格式不匹配即返回未知。五个相关 Rust 文件的定向 rustfmt 通过；首次串行 Cargo 检查发现并修复了 `with_exclusive` 返回值的多余嵌套 `Result` 匹配，之后 workspace 离线检查通过。本次未连接 Android 设备、启动 GUI 或验证各 OEM 实际输出。查询不打开 URI、不修改手机状态；未识别固定 allowlist 不证明广告已被阻止。

### 2026-11-05 汇总复核与编译

- 301 条机型配方步骤来源证据静态复核通过，字段与行号边界有效；38/38 配方继续 `diagnostic_only`、actions 为 0，可执行配方仍为 0/38。
- 独立单步候选审查选取最窄的 `vivo-V2324HA / 天气`（只关闭“天气服务”，保护气象预警、异常天气和地震预警），仍缺经验证的页面 owner/组件与标题、控件行绑定、精确原值备份/回滚及动作后复读映射；其他步骤缺口不少于此。因此没有步骤解除全局安全门槛，38 条配方保持诊断态，未开启任何写动作。
- Android CLI 备份恢复、通知候选导出、快应用只读状态及本轮其他 Rust 改动，与 Windows `ConfigDirectory`/`RevertMigration` 兼容接口一起通过 workspace `cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml`。编译仍报告 app-integration/app-ui 未改模块的 dead-code/unused warning。
- 未运行测试、GUI、Android 设备、Windows 系统操作或发行构建。完整迁移尚未完成；仍有 Android 配方安全执行、通知渠道写入/恢复、远程反馈/更新及发行链退役等缺口。清理资源继续受完整迁移验收门槛约束。

## Completion Review

### 清理资源基线（只读盘点，2026-11-06）

- `runtimes/toolchains`：33,614 个文件，约 2.65 GiB；`myFonts` 17 个文件/约 0.31 GiB；`winget` 9 个文件/约 0.27 GiB；`powershell` 659 个文件/约 0.24 GiB；`cCleanerPlus` 148 个文件/约 0.12 GiB；`kudu` 5 个文件/约 0.12 GiB；`clamAv` 44 个文件/约 0.07 GiB；`yaraX` 4 个文件/约 0.03 GiB；`android-cleanad` 323 个文件/约 0.01 GiB。
- `scripts/kudu` 有 1,658 个文件，`scripts/thirdParty` 有 416 个文件，`scripts` 根目录仍有 PowerShell、C#、Python、XAML 和打包配置；根目录现有 `AntiDefender.exe` 与 `antidefender-cli.exe`。这些计数与体积只作清理前基线，不表示对应资源无用或可删除。
- 删除前仍须按构建、发布、运行时调用、许可证和用户数据逐项追踪；保留病毒库、用户备份、发布包及必要的运行/许可证资源。Android 上游源码副本的删除继续受全功能迁移与验收清单约束。该盘点只读完成，未删除资源。

- [x] 静态检查确认 35 个主配方目录与 38 个来源文件均有唯一 JSON 记录映射。
- [ ] `cargo fmt --all -- --check` 通过（当前多份既有 UI 文件仍有格式差异，且本轮不自动重排）。
- [x] `cargo check --workspace --locked --jobs 4 --target x86_64-pc-windows-gnu` 通过；输出仍有若干未改模块 warning。
- [ ] 复核发行阶段不包含 Python、PyInstaller、旧 GUI 或本地手机备份。
- [ ] 迁移验收完成后本地不再保留 `runtimes/android-cleanad` 源码目录；上游 URL、固定 SHA、许可证和逐项映射仍保留。
- [ ] 独立代码审查覆盖设备序列号隔离、签名驱动、取消/断连、备份恢复、Android 版本匹配和发布清单。
- [ ] 未连接匹配实机时，文档明确列出真实手机操作未验证的型号与流程。

### Android 配方静态覆盖报告 UI（2026-11-05）

- Android 面板在配方命中信息旁增加折叠静态报告，显示步骤总数、分类标签数、部分/缺失来源证据数、未支持执行数、可执行数、全局门槛，并可展开查看步骤标签和粗粒度功能面；报告按配方 ID 懒缓存，避免随 UI 重绘重复校验。
- 报告仅由内置 catalog 生成；不读取手机页面、不显示原始来源证据或源代码行，不改变配方诊断态和可执行动作数。
- 定向 rustfmt 与 workspace cargo check 通过。未运行测试、启动 GUI、连接设备或验证 OEM 页面；可执行配方仍为 0/38。

### 插电常亮恢复取消状态复核（2026-11-05）

- 修正 UI 对写入前取消消息的识别，使其接受带“后续命令未执行”后缀的固定取消错误；写入后的取消仍只有在回滚并复读原值成功时报告已恢复，否则保持结果未知。
- `android_device_panel.rs` 定向 `rustfmt --check` 与 `cargo check -p app-ui --locked --jobs 4 --target x86_64-pc-windows-gnu` 通过；未运行测试、GUI 或真实设备验证。
- 本次独立审查确认 CLI 只允许恢复同设备备份里明确记录的插电常亮值；执行前重新核对设备、预览状态并创建旧值备份，写后复读，失败时尝试回滚；GUI 提供预览、勾选确认和取消。设备绑定是 ADB serial 的无密钥 SHA-256 摘要，不是硬件身份认证；本机 JSON 清单也没有防篡改签名，因此该流程用于降低误选/跨备份误恢复风险，不抵抗能够伪造 serial 或修改本机备份文件的攻击者。GUI 展示确认短语并要求勾选，CLI 另要求交互输入精确短语。

### 插电常亮独立恢复入口确认（2026-11-06）

- 用户确认按推荐方案保留独立恢复入口。现有 GUI/CLI 流程只恢复同设备备份明确记录的 `StayOnWhilePluggedIn` 值，不发送 HOME、不恢复其他通用系统设置；要求预览、执行前备份、明确确认和写后复读，失败时尝试回滚并复读。
- 本轮独立静态复审未发现超出该键的写入路径；设备身份摘要与本机备份清单没有抗伪造/防篡改能力，限制沿用上一节。本次未修改该恢复功能源码；与快应用只读诊断一同通过 workspace 离线 Cargo 检查。未运行测试、GUI 或真实设备操作。

### Android USB/PnP 只读 CLI 汇总（2026-11-06）

- 新增独立入口 `antidefender-cli android usb scan`，复用 `WindowsAndroidUsbDevices::scan()` 只读扫描 Windows 上符合固定 VID/ADB 接口策略的 Android USB/PnP 接口；按厂商输出接口数、ADB 接口数及异常/未知状态数。
- CLI 不显示实例 ID、硬件 ID、设备名称、序列号或原始 PnP 数据；不选择/操作 ADB 设备，不下载或安装驱动。安装流程仍使用既有 Android 设备页面中的签名者与确认门控。
- 定向 `rustfmt --check` 与 GNU Windows 目标 `cargo check -p app-cli --locked --offline --jobs 4` 通过。未连接设备、枚举真实 PnP、启动 GUI 或安装驱动。

### Windows Rust 构建/发行链静态复核（2026-11-06）

- README 使用的 `BuildDefenderExe.ps1 -MainOnly` 会经本地 `BuildRust.ps1 -Action ReleaseTool` 调用 Rust `build-main`；`FinalizeAntiDefenderRelease.ps1` 调用 Rust `release` 或 `validate`。`cargo metadata --no-deps --config configs/.cargo/config.toml` 返回 `D:\Workspace\AntiDefender\outputs\cargo-target`，确认 Cargo 相对路径配置与 Rust 编排器查找路径一致；此命令仅读 metadata，没有编译。
- **后续更正（2026-11-06）：** 上述构建边界已在 Windows 功能整合计划的“构建入口迁移实施记录”中完成。当前 `BuildDefenderExe.ps1` 无参数与 `-MainOnly` 均走 Rust `build-main`，`-MainOnly` 保留为兼容参数；旧 `-SkipCompile` 发行脚本生成合约已从 `BuildRelease.Tests.ps1` 移除。构建/发行的 PowerShell 文件仅作为维护者启动 Rust 编排器的引导层，不代表旧 C# 引擎仍可由该入口构建。未运行 Pester 或构建；Rust 部署及根目录文件哈希仍待实际构建验收。
- 未运行 PowerShell release 工具、`build-main`、资源准备、`release`、`validate` 或 ZIP 生成。`release` 会通过 Rust CLI 更新运行时/规则/病毒库并访问已配置来源；端到端包内容、哈希、签名与覆盖行为仍未验证。

### Android USB 驱动签名校验移除 PowerShell（2026-11-06）

- `android_usb_driver_installer.rs` 以 `WinVerifyTrust` 的 Generic Verify V2 和证书简单显示名读取替换 PowerShell `Get-AuthenticodeSignature` 查询；仍逐项、大小写不敏感地匹配配置中的固定发布者白名单，并在安装前重新计算 INF/CAT 摘要。
- 保留 30 秒验签等待上限、取消时不安装、PNPUtil 执行与原安装确认流程。原生 WinTrust 调用超时/取消后无法安全中断，验签线程可继续在后台；单活动门控阻止并发验签累积，该线程不执行安装或设备写入。普通离线 `cargo check` 不能验证驱动签名、撤销查询网络等待或真实安装行为。
- `rustfmt --check` 与离线 GNU Windows 目标 `cargo check -p app-platform-windows --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过，无警告。未运行测试、设备命令、GUI 或驱动安装。
- 代码审查确认不再从该安装器启动 PowerShell；签名状态数据在每次 verify 调用后以 WinTrust close 路径释放。固定白名单及 INF/CAT 变化检查保持原门槛。底层 Windows 信任/证书组件与 PnPUtil 仍作为系统组件使用，因此这里只完成验签脚本逻辑迁移，不等于移除系统驱动工具依赖。

### Task 9 增补：快应用 hap:// 固定处理器诊断（2026-11-06）

- 补齐固定上游 `run.py quickapp check` 中的 `pm query-activities --brief -a android.intent.action.VIEW -d hap://app/x` 只读检查，接入 CLI `android quickapp check/list` 和 Android 面板现有“检查手机组件状态”任务；不重做已迁移的快应用安装、挂起、运行状态扫描。
- 查询参数固定，stdout 上限 64 KiB、最多 257 行与 128 个处理器；仅解析 AOSP `N activities found:` / `Activity #i:` 结构，校验声明数量、索引和 component 行数一致；无结果只接受精确 `No activities found`。仅将 package 与 `package-policy.json` 的内置 quick-app 清单做大小写不敏感匹配。界面/CLI 只显示“识别到固定清单处理器”“未识别到固定清单处理器”或“未知”。原始 Activity 名、包名和 stdout 不进入结果、任务消息或持久日志。
- 设备会话/命令失败、取消、超时、非零退出、截断、越界或无法识别的非空格式一律显示“未知”；即使查询完整成功，“未识别”也只表示固定清单未匹配，不代表不存在其他 URI 处理器、广告已被阻止或链接已打开。本项不导航、不启动 Activity、不写设备状态。
- 五个相关 Rust 文件定向 `rustfmt --check --edition 2021` 通过。串行 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过；输出仍有 app-ui 的既有 unused/dead-code 警告。未新增或运行测试、未构建发布程序、未启动 GUI、未执行真实设备命令；设备/OEM 行为尚未验证。

### Android 状态摘要折叠倾向字段（2026-11-06）

- status JSON 升级到 schema v4，新增 `foldOpenLikely`。它复用既有 `wm size` 读取结果，按 `min(width,height) / max(width,height) > 0.8` 计算，与上游 `fold_open` 阈值一致；尺寸读取失败时输出 `null`，并由摘要校验保证该值必须与 `screen` 尺寸相符。
- 该值只是近正方形屏幕的几何启发式，不证明铰链或物理折叠状态。`android check` 不虚报折叠状态；输入拦截继续未确认，因为上游探测会发送 `input keyevent 0`，Rust 只读检查不复刻按键注入。
- 帮助、上游映射和本实施计划均更新到 schema v4。五个 Rust 文件定向 `rustfmt --check` 通过；`cargo check -p app-core -p app-integration -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。app-ui 仍有既有 unused/dead-code 警告。未运行测试、GUI、设备连接或设备命令；真实设备几何与 OEM 行为未验证。工作区缺少可用 `.git` 元数据，因此未能用 Git diff/status 核对变更集。

### 本机 Android 备份目录快捷入口（2026-11-06）

- Android 备份面板增加“打开备份文件夹”；仅打开当前用户 `%LOCALAPPDATA%/AntiDefender/Android/backups`，不读取备份内容、不连接设备。平台层拒绝相对路径与路径逃逸，检查路径组件重解析点，创建缺失目录后再次验证规范化后的固定位置，最后直接通过 Windows Shell API 打开该目录，不执行 shell 命令。现存重解析点会在打开前被拒绝；检查与创建之间的恶意并发替换竞态仍未验证。
- CLI `android backup inspect` 的通知渠道提示已更新为当前实际行为：可通过 `android channels restore` 专用预览流程恢复启用状态，重要性等级不恢复。
- 变更限于 Windows 备份存储 API、Android 备份面板、CLI 提示和本映射/计划文档。定向 `rustfmt --check` 通过；最初一次离线检查因 Cargo 缓存解析问题停止，随后使用仓库 Cargo 配置和 `outputs/cargo-target` 重跑 `cargo check -p app-core -p app-integration -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu` 通过，app-ui 仍有既有 unused/dead-code 警告。未新增或运行测试、未启动 GUI、未连接设备，也未在真实 Windows 文件系统上验证目录创建、重解析点和 Explorer 启动行为。

### Android 发布来源标记一致性（2026-11-06）

- Rust 暂存器生成的包内 `configs/android-cleanad/UPSTREAM.md` 现通过共享常量 `ANDROID_UPSTREAM_MIGRATION_BASELINE_VERSION` 输出 `0.3.1`，与仓库内来源文件保持一致；不改上游源码或 AntiDefender 发行版本。
- `release_package.rs` 定向 `rustfmt --check` 与仓库固定 Cargo 配置下的离线 `cargo check -p app-integration --locked --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。未生成发行包、未运行测试。

### Task 8 配方来源证据补录（2026-11-06）

- 对照固定上游源码后，补录 Honor WKL-AN20 的 12 组 `p.off(page=...)` 页面标签、13 个步骤的页面标题标记与导航线索；将智能推荐服务、系统管家、魔法画报的 `matchModes=unknown` 修正为源码可见的精确/子串匹配线索，并记录音乐步骤必须单独执行且要求用户预先打开页面。
- 补录 OnePlus/OPPO/realme 软件商店 `STORE_KEEP` 的保留名单。realme 常量在文件级顶部定义，因此该步骤来源行范围从第 32 行延伸到步骤末尾第 246 行，以同时覆盖名单声明和实际使用。补齐 OPPO PKH110 下拉搜索的两组固定目标标签，以及三条 Xiaomi/Redmi 系统广告步骤的相对 Activity `.ad.AdServiceSettings`。
- 独立静态复核确认目录仍是 schema v3、38 个配方、301 个步骤；首批改动只在 21 个步骤的 `sourceEvidence` 字段内。38/38 配方仍为 `diagnostic_only`、`actions` 为空，301/301 步骤仍为 `unsupported`，可执行配方仍为 0/38。
- 首批静态来源证据不是设备页面身份、控件绑定或安全写入证明；注释型保留范围仍受 schema 表达能力限制，不能作为已完整迁移的保护规则。
- 验证仅包括 JSON 解析、来源行范围与新增字面证据核对、与原文件的结构化独立复审；未运行测试、Cargo 构建、GUI 或 Android 设备操作。
- 反馈范围复核：已批准只迁移 GitHub Issue 模板链接。Rust 帮助页已有无查询参数的 `ANDROID_ISSUE_TEMPLATE_URL` 入口；帮助文本明确应用不会自动填表、复制、附加设备信息或日志，也不执行诊断上报。因此该有限入口已满足批准范围，无需增加远程上报逻辑。

### Xiaomi/Redmi 配方变量目标补录（2026-11-06）

- 对 12 个 Xiaomi/Redmi 配方静态解析了固定 Python 文件内的 `HOT` 字面列表，并将“推荐、微博、资讯、全网、影视、音乐、小说、知乎、精选”及 Xiaomi 2304FPN6DC 独有的“千问”补入全局搜索 `onlyLabels`；来源行范围向前覆盖列表常量声明。
- 补齐 8 个浏览器步骤通过循环变量传入的固定目标，包括“宫格位推送、猜你想搜、小说”及 Redmi 25060RK16C 的“我的视频、我的网盘、畅读”。改动仅限 20 个步骤的 `sourceEvidence.onlyLabels/sourceLineStart`；没有改变 recipe 行为、`diagnostic_only`、`unsupported` 或空 actions。
- 结构化复核确认 38 个配方与 301 个步骤的总数及状态不变；新增标签均能在声明来源行范围中找到。此前核出的 Activity 与 Honor PNM 浏览器双浏览器 helper/网页手动分支已在后续批次补录；注释型保护边界仍待处理。没有设备页面或写入安全证据，因此仍为 0/38 可执行。
- 只做 JSON 解析与来源范围/状态审查；未运行测试、构建、GUI 或 Android 设备操作。

### Task 8 浏览器分支与 Activity 来源补录（2026-11-06）

- Honor PNM-AN10 浏览器来源范围扩展到共享 helper，记录 Honor 与百度浏览器两个 owner、两种入口、百度分支的消息/隐私页面及目标标签，并保留网页广告项需要用户手动处理的提示；该证据不代表页面分支已在 Rust 设备端执行。
- 补录 Redmi 24094、Xiaomi 24090 的主题商店/浏览器显式 Activity，以及 Xiaomi 24129 的设置广告 Activity。新增组件只作为来源证据，不构成页面可达性或设备兼容性确认。
- 本批仅修改 6 个步骤的 `sourceEvidence`。独立结构化复核确认 38 个配方仍为 `diagnostic_only`、动作列表为空，301 个步骤仍为 `unsupported`，可执行配方仍为 0/38。未运行测试、构建、GUI 或 Android 设备操作。

### Honor 配方导航与失败分支证据复核（2026-11-06）

- 修正 PNM-AN10 浏览器把点击标签误记为 `pageTitles` 的问题；补记底部“我的”位置与右上角唯一设置图标的分支，以及两条缺页诊断。补齐 PNM 搜索、主题、音乐、阅读的入口标签与主题页候选标题。
- 补齐 WKL-AN20 软件市场的“我的/设置”前置导航；浏览器首页与推荐步骤记录 `com.honor.browser`、共享设置导航及“模式选择/隐私管理”标题标记。
- 仅更新 catalog 的来源证据字段；静态复核确认仍为 schema v3、38 个配方、301 个步骤，38/38 `diagnostic_only` 且 actions 为空，301/301 `unsupported`，可执行配方仍为 0/38。未运行测试、构建、GUI 或 Android 设备操作。

### 安全只读命令一致性审查（2026-11-06）

- 上游 `check` 会汇报固定 `NEVER` 保护包是否处于挂起状态。Rust 现由 `AndroidCleanupScanner::scan_blocked_package_summary` 检查固定策略中的 8 项，并让 `android check` 输出聚合计数；不会输出包名、完整包清单或原始设备数据，也不导航或写入设备。
- 状态严格绑定 Android 用户 0：只对固定名单中的每个包读取一次有界 `dumpsys package`，接受唯一、字段完整的 `User 0:` 状态行；用户行缺失/冲突、格式非规范、超时或读取失败都计为“未知”。“未安装”只表示该包的用户 0 行明确给出 `installed=false`，不推断其他 Android 用户的安装状态。组件扫描的包清单解析也会拒绝混杂或非法行，不把部分输出当成缺失包。
- 新增的三个解析单测通过；`cargo check -p app-ui -p app-cli --locked --offline --jobs 4` 通过。编译仍显示 app-ui 既有 unused/dead-code 警告。设备诊断摘要和保护包摘要分两次读取，不构成同一时刻的原子快照；未连接 Android 设备，未验证不同 OEM 的 `dumpsys package` 输出。

### Android CLI 备份状态摘要（2026-11-06）

- `android check --serial` 增加本机备份可用性摘要：仅报告“存在同设备备份”“当前备份索引中未找到有效记录”或“无法确认设备绑定/索引状态”。判定绑定时校验当前设备的一次性身份摘要；不输出备份 ID、路径、manifest 或 serial。
- 当前型号最新有效备份若属于另一台设备则保持未知，不继续猜测较旧记录；型号缺失、没有对应型号记录、索引错误或绑定复核失败也保持未知。备份索引为空只说明本机索引中没有有效记录，不代表其它位置不存在备份。
- 变更文件为 app-core、app-integration 与 app-cli 的 Android 备份/检查模块。定向 rustfmt 与 Windows GNU 目标 workspace 离线 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过。未运行测试、GUI、设备连接或备份恢复；真实文件系统损坏、设备换机和 OEM 行为未实测。

### Android ui-check 锁屏前置门（2026-11-06）

- `AndroidDiagnosticsProvider::ui_check` 补齐上游 `tool/fast.py check` 的锁屏门：在同一设备互斥会话中先读取既有锁屏 tri-state；Locked 返回解锁提示，Unknown 失败关闭，只有 Unlocked 才调用层级读取并输出原有聚合计数。
- 不执行上游 `NotificationShade` 折叠、不注入按键、不导航或写入设备；不输出页面文字、包名、ID 或原始 XML。设备临时 XML 清理仍为 best-effort，锁屏字段的 OEM 表现仍需实机验证。
- 仅修改 `runtimes/app-integration/src/android_diagnostics.rs`。定向 rustfmt 检查与 `cargo check -p app-integration --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过；未运行测试、GUI 或设备操作。

### Android 上游探路 TSV 本机摘要（2026-11-06）

- Android 适配页和 CLI `android adapt tsv-summary --input <TSV>` 均可读取固定上游六列探路 TSV；Rust 在内存中读取，限制 1 MiB、20,000 行及 4,096 字节/列，并按上游 BOM/CRLF/注释/表头/补空列/截断多余列、选择标记、占位行、保护开关、疑似广告标记和按包/页面/标题去重规则计算摘要。结果只含计数；GUI 不保留文件名/路径，CLI 不回显或持久化用户传入的路径/原始包名/页面/标题；不写日志、草稿或备份，不上传，也不生成或执行配方。
- 上游 `want_state == None` 的已选项单独计为“语义不明确”，不并入常规项；这遵循 Rust 草稿拒绝目标方向不明确动作的既有安全规则。上游 Python 草稿生成、自检执行链仍未迁移。
- 改动文件为 `runtimes/app-core/src/android_adaptation.rs` 与 `runtimes/app-ui/src/android_device_panel.rs`。相关 Rust 文件定向 rustfmt 检查通过；包含本项的全 workspace 离线 Windows GNU 目标 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过，仍有 app-ui 既有 unused/dead-code 警告。未运行测试、GUI 或手机操作。

### Android 探路 TSV 离线摘要 CLI 接线（2026-11-06）

- 新增 `android adapt tsv-summary --input <TSV>`，复用 core 现有解析器并限制读取 1 MiB。CLI 只打印数据行、候选/人工选择/保护项/疑似广告/重复项计数；解析错误不回显输入内容或路径，不连接 ADB、不保存输入、不创建草稿、不写日志或备份。
- 更新 `runtimes/app-cli/src/android_cleaner_cli.rs` 的命令分发与帮助文本，并同步上游映射表。Windows GNU 离线 `cargo check -p app-cli --locked --offline --jobs 4` 通过；随后构建本地 CLI 并用临时 UTF-8 BOM/CRLF TSV 冒烟验证支持动作、保护项、占位项、重复计数及输出不含路径/原始标识，临时文件已删除。未新增测试套件、启动 GUI、连接 ADB 或操作设备。

### status-json v5 本机备份可用性（2026-11-06）

- 固定状态 JSON 新增 `backupAvailability`：`available_for_device`、`no_indexed_backups` 或 `unknown`。仅通过当前型号最新有效备份的同设备身份摘要校验后报告可用；索引无有效记录可明确报告不存在索引项，无法确认绑定/型号/索引时输出 `unknown` 并将 `backupAvailability` 列入 `unavailableSections`。
- 不序列化备份 ID、路径、manifest 或设备 serial。JSON schema 升为 v5，固定 256 KiB 限额与既有摘要验证不变；help 与上游映射已更新，旧消费者须识别新 schema。
- 本项涉及 `app-core/android_backup.rs`、`app-core/android_status.rs`、`app-integration/android_status.rs` 与 `configs/android-cleanad/help.md`。定向 rustfmt 与全 workspace 离线 Windows GNU 目标 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过；仍有 app-ui 既有 unused/dead-code 警告。未运行测试、GUI、设备连接或备份恢复。

### Android 配方逐条安全门与版本约束（2026-11-06）

- recipe catalog schema 升为 v4：目录级强制保留 3 个共享执行门（保护项快照、分步回滚、写后复读）；6 个来源语义门（动作主体、条件分支、Activity 归属、控件行绑定、开关语义、单选语义）改为逐配方记录。固定目录 38 条配方都保留全部 6 个未解除门槛。v4 不允许清除共享门；未来只有升级到新 schema 并提供相应执行能力证据后，才能解除它们。
- `Executable` 状态要求配方门和共享门清空、非空 buildConstraints、全部来源步骤具有语义已审查/完整来源证据且逐步对应受限 Rust 动作。v4 强制存在共享门，因此当前 schema 下不可能通过验证为可执行；动作计划再次校验门槛并要求精确型号、明确系统版本匹配、非安全模式。buildConstraints 为空的配方会在目录校验和计划创建两处拒绝执行；`PartiallyMigrated` 也不能在没有配方缺口时伪装成全量步骤已完成。
- 覆盖 UI/CLI 分别显示共享执行门和逐配方门；发行配置校验跟随 schema v4。固定数据仍为 38/38 `diagnostic_only`、actions 为空、301/301 `unsupported`，没有新增或猜测动作。
- 静态 JSON 解析与计数核对通过；8 个直接相关 Rust 文件的定向 `rustfmt --check` 通过。全 workspace Windows GNU 目标 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过，仍有 app-ui 既有 unused/dead-code 警告。未运行测试、GUI 或 Android 设备操作。

### Android 快应用 CLI 默认动作兼容（2026-11-06）

- 上游 `run.py -s <SERIAL> quickapp` 在省略动作时默认为只读检查；Rust CLI 现支持 `android quickapp --serial <SERIAL>`，并复用 `quickapp check` 的同一固定清单检查器。缺少 serial、未知状态和清单读取失败仍按既有错误处理，不会变成成功。
- CLI 帮助与用户帮助同步该简写。仅对 `android_cleaner_cli.rs` 定向 `rustfmt --check` 通过；未运行测试、Cargo、GUI、网络或设备操作。其他上游参数/输出与 Android 机型配方仍有未迁移项。

### Android 配方预览开关状态失败关闭（2026-11-06）

- 配方只读预览此前会把 UI hierarchy 中缺失或格式异常的 `checked` 属性当作默认 `false`，可能错误报告“目标已关闭”。现要求标准开关控件同时具有已解析的布尔状态；缺失/无效时状态为未知并标记为不支持，不再推断目标状态。
- 仅修改 Android 配方只读预览；不新增动作、不放开配方、不执行手机操作。
- 验证：`android_recipe_runner.rs` 定向 `rustfmt --edition 2021 --check` 通过。`cargo check -p app-integration --locked --offline --jobs 4 --target x86_64-pc-windows-gnu` 未能完成：当前 MSVC Cargo 在构建 host build script 时选中了 `C:\Program Files\coreutils\bin\link.exe`，该程序不兼容 MSVC 链接参数；Rust GNU 工具链目录没有 `rustc`，因此未得到该 crate 的编译结论。没有运行测试、GUI 或 Android 设备操作。38 条配方仍保持诊断态、0 条可执行。

### Android 配方文本标签的控件行绑定只读预览（2026-11-06）

- `SetUiToggle.target_text` 命中文本标签时，预览器按最近的可点击/可选中祖先，或最近 `ListView`、`RecyclerView`、`ScrollView` 的直接子项确定结构行，再仅检查该行内的标准、可验证开关。重复层级节点按完整身份去重；多标签、多控件、无行归属或没有标准开关时保持歧义/不支持，不按屏幕距离猜测目标。单选 `RadioButton` 不作为普通功能开关。
- 这只提升来源标签与控件的只读关联；预览不点按、不写设备。活动窗口归属仍不能由当前层级 API 证明，配方仍处诊断态，安全执行映射保持 `0/38`。
- 验证：`android_recipe_runner.rs` 通过 Rust 2021 定向格式检查；修复项目 GNU Rust 工具链登记后，离线 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过，workspace 保留 13 项既有 app-ui unused/dead-code 警告。未运行测试、GUI 或 Android 设备操作。此前记录的 linker/toolchain 编译阻塞已解除；该检查不证明真实设备页面或 OEM 行为。

### Android 当前页只读内容列表（2026-11-06）

- 为上游 `fast.py ls` 增加 Rust CLI `android ui-list --serial <SERIAL>`。默认只输出汇总；仅显式 `--show-content` 会把当前页可见文字和标准开关状态输出到本次终端。`--include-systemui` 必须与 `--show-content` 同时指定；默认隐藏 `com.android.systemui` 和未提供 package 归属的文字，避免无意显示状态栏/通知或来源不明内容。
- 输出限于 128 条文字、128 个标准开关、单条 512 字节、总内容 32 KiB；不输出 serial、资源 ID、原始 XML 或触控坐标，不滚动、不点击、不写设备，也不保存到本机日志、报告或备份。未知 `checked` 状态保持未知；单选框和无法识别的自绘开关不冒充普通开关。文本摘要及层级 Debug 实现均脱敏。
- 本记录对应 `ui-list` 增补当时的范围；`fast.py scan` 的受限 Rust 滚动扫描见下节。上游完整适配、所有 OEM 页面和 GUI 运行时行为仍未全部迁移或验证，Task 8/9/11 仍未全部完成，配方保持 0/38 可执行。
- 新增 6 项定向测试并通过：UI 内容汇总与 System UI 过滤 2 项、层级解析与包名脱敏 1 项、CLI 参数规则 3 项；`cargo check -p app-core -p app-integration -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。CLI 测试构建仍显示 `kudu_malware_cli.rs` 一处既有未使用导入 warning。未连接 Android 设备、启动 GUI 或运行设备操作。

### Android 当前滚动页面开关扫描（2026-11-06）

- 为上游 `fast.py scan` 增加 Rust CLI `android ui-scan --serial <SERIAL> [--max-pages <1..60>] [--show-content]`。扫描当前前台应用的可滚动页面，默认上限 60 屏；开关按唯一标签去重，最多返回 128 项/32 KiB。标签与状态默认隐藏，仅显式 `--show-content` 输出到本次终端。
- 滚动前后要求当前焦点和前台应用归属稳定且同包；只接受已知纵向 `ScrollView`、`ListView`、`GridView`、`NestedScrollView`、`RecyclerView` 和 `WebView`，在滑动前复读窗口、页面文字、屏幕尺寸及目标区域。遇到未知/多个同等区域、页面变化、System UI、滑块/时间/日期/数值调整器或取消时停止。扫描只发送有界竖向 swipe，不点击控件、不写设置、不读取其他包的开关，不输出 serial、资源 ID、原始 XML 或坐标；离开时页面停留在扫描位置。
- 层级/窗口输出通过脱敏进程日志采集；UI 标签仅在扫描期间保留于内存，`Debug` 继续脱敏。真实 OEM 页面、第三方页面、系统弹窗与 Android 设备滚动行为尚未实机验证；自绘/未知滚动区域 fail closed，不宣称覆盖全部上游机型页面。
- 新增 10 项定向测试通过：扫描窗口归属、区域筛选、可调节控件拒绝、文字过滤、包范围过滤 5 项，点击目标 package 身份 1 项，CLI 页数和参数规则 4 项。`rustfmt --check` 及 `cargo check -p app-core -p app-integration -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。未连接 Android 设备、启动 GUI 或验证 OEM 滚动。
- GUI 接入显式“扫描并显示开关”操作，沿用任务中心的暂停/取消；扫描过程和计数只进入控制台，页面临时显示开关标签/状态，切换设备、重扫或应用关闭后不保留。同步移除了 Android 面板内重复的运行中提示和 spinner，过程只由任务中心显示。GUI 目标文件定向 `rustfmt --check` 与 `cargo check -p app-ui --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过；已有 13 条 app-ui unused/dead-code 警告。`cargo run ... android --help` 从当前源码构建后列出 `ui-list` 和 `ui-scan`。未启动 GUI、连接 Android 设备或验证 OEM 页面滚动。
- 这只迁移当前页面的只读列表扫描，不会进入应用、恢复原滚动位置或执行机型配方；38 条机型配方仍为 0/38 可执行，通知渠道的未知 OEM/Vivo 共用 Activity/应用通知列表 fallback 与其他上游 CLI 命令仍有缺口。全量迁移未完成，暂不清理 Android 源码。

### Android 通知渠道 AppOps 失败路径恢复（2026-11-06）

- 修复通知渠道事务只在系统与 UI 状态复读成功时恢复 `default → allow` AppOps 副作用的问题。导航进入系统通知设置前即登记 AppOps 收尾；打开设置可能产生权限副作用，因此导航失败、页面识别失败或点击/复读失败后也会进入收尾。只有原模式为 `default` 且当前模式为 `allow` 时写回 `default`，其他模式变化不擅自覆盖。
- 收尾改用设备会话的 recovery 命令执行状态读取/恢复/复读，因此任务取消或暂停不会跳过必要清理；设备离线、状态未知或恢复复读失败会将清理错误附到原错误，并继续保留执行前备份。
- 新增纯状态决策测试覆盖 `default → allow`、相同状态、其他原始模式、意外变化和未知结果。若渠道及同应用状态已复核，但之后的 AppOps 读取/清理失败，单渠道结果现在标记 `applied_count=1` 并带停止原因，批次不会把已确认变更漏计，也不会继续后续渠道。此前定向测试 1 项通过；本次收尾修订未新增或运行测试，`cargo check -p app-integration --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 与文件定向 Rust 2021 格式检查通过。
- 未连接 Android 设备或验证 OEM 页面、AppOps Shell 行为。此修正不迁移未知 OEM/Vivo 页面、应用列表 fallback、importance 恢复或自动重试；渠道批次仍保持逐项失败关闭。

### Android 旧版备份 GUI 只读盘点（2026-11-06）

- 本机备份区域增加显式“盘点旧版备份”操作，后台任务复用 `AndroidBackupProvider::discover_legacy_backups`；不在页面进入时自动扫描，也不连接 ADB/手机。
- 结果只显示候选目录数、已知普通文件数及扫描上限/变化提示。界面不显示旧路径、机型或备份明细；明确说明计数不验证内容、设备绑定或可恢复性，也不触发导入、移动或删除。触及扫描上限时，任务中心将状态记为“部分完成”。
- 该发现沿用 provider 的固定本机路径、最多 2,048 个根目录项及每目录 32 个子项限制，拒绝重解析路径并在路径异常时失败关闭。
- `android_device_panel.rs` 定向 Rust 2021 格式检查与 Windows GNU 目标 `cargo check -p app-ui -p app-platform-windows --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过，保留既有 13 条 app-ui 未使用/死代码警告。未运行测试、GUI 或真实旧备份目录盘点。

### Android GUI 本机备份清单只读检查（2026-11-06）

- 在现有本机备份区增加“检查清单”后台操作，复用 `AndroidBackupProvider::inspect` 的清单校验，不创建设备会话、不调用 ADB。
- Worker 将有效清单归约成型号、Android 版本与六类记录计数；面板状态和任务日志不保留或输出原始条目、设备摘要、包名、渠道 ID、目标值或本地路径。结果明确说明设备绑定未核对、计数不表示当前可恢复，恢复时仍走专用绑定和目标复查。
- 用户切换备份时清除旧检查结果，后台返回仅在仍选中原备份时展示。未连接设备、启动 GUI 或执行恢复。
- `android_device_panel.rs` 定向 Rust 2021 格式检查及 Windows GNU 目标 `cargo check -p app-ui -p app-cli -p app-platform-windows --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过，app-ui 保留 13 条既有未使用/死代码警告。未运行测试、启动 GUI 或连接 Android 设备。

### Android CLI 通知渠道 TSV 清单复核（2026-11-06）

- `android channels verify` 新增 `--file <TSV>`，与显式 `--channel PACKAGE:CHANNEL_ID...` 互斥；两种模式都要求显式 `--serial`，复用同一只读设备复核接口。
- TSV 在创建设备会话前完整读取和校验：最多 1 MiB、严格 UTF-8（允许 BOM）、最多 512 个唯一目标；忽略空行/注释及应用名列，校验包名、渠道 ID、渠道名称，只合并完全相同的重复目标并保留最后一个非空名称。包名和渠道 ID 都按原值区分大小写，与上游 tuple 匹配一致。任何无效行都会拒绝整份清单，不会静默截断或访问设备。
- 每项输出清单中的渠道名称（缺省时用 ID）、当前状态和是否命中保护规则；未输出通知正文、系统原始响应或设备序列号，也不修改设备。现有 GUI 页面复核和单渠道写入安全门槛未改。
- 独立复核发现之前的 Rust 复核把包名和渠道 ID 转小写，会把大小写不同的渠道 ID 合并。现改为 core、integration、TSV 去重和 verify 专用原始 dump 解析均按精确标识匹配；不再把 `ChannelA` 和 `channela` 当作同一目标。扫描、关闭与恢复继续沿用既有规范化路径。
- 相关 app-core、app-integration、app-cli 文件定向 `rustfmt --check` 与项目本地 GNU Windows 工具链 `cargo check -p app-core -p app-integration -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。未运行测试、CLI 命令、GUI 或 Android 设备操作；真实设备输出和 OEM 渠道状态仍未验证。

### Android 快应用使用次数显式查询（2026-11-06）

- 按本轮批准的最小范围增加独立 `android quickapp usage --serial <SERIAL>` 命令和 Android 面板按钮。查询仅使用固定策略中的 quick-app 包名，执行一次 `dumpsys usagestats`，按上游 `type=ACTIVITY_RESUMED package=<包名>\b` 语义计数；不在自动组件扫描或自动任务中运行。
- `AndroidCleanupScanner::inspect_quick_app_usage` 复用 `AndroidDeviceSession` 固定 serial、会话互斥、取消传播和 ADB 输出限制；复读失败、超时、取消、非零退出、stdout/stderr 任一截断、空输出、替换字符、异常控制字符或不完整末行均返回未知错误。没有匹配事件时每个目标为 `None/未知`，不解释为零。
- app-core DTO 不提供序列化且 Debug 隐去包名/计数。GUI 把唯一结果暂存在本页内存；离页或切设备时取消并清空，带代次号丢弃迟到结果。任务中心只接收通用阶段/结果，不包含包名或统计数。CLI 只在用户显式运行时向终端打印固定清单显示名和计数，不写文件、报告或持久日志。
- 未运行测试、`cargo build`/GUI 主程序构建或设备命令，未连接设备；尚未验证 Android/OEM 对 `dumpsys usagestats` 末尾换行及内容格式的一致性。上游计数只代表返回输出中匹配到的活动恢复事件，不绑定精确的统计时间窗。
- **本轮整合验证（2026-11-06）：** Android 与 Windows 本轮改动文件通过项目 Rust 2021 定向 `rustfmt --check`；相关五个 crate 的离线 Windows GNU 目标 `cargo check` 通过。app-ui 有 13 条既有 unused/dead-code 警告。未运行测试、CLI、GUI、Android 设备命令或主程序构建；设备/OEM 行为仍待验收。

### Android 配方草稿自检保护词数量上限（2026-11-06）

- 草稿生成、离线自检和 catalog 动作校验共用最多 32 个保护词的常量。此前手工编辑或载入的草稿可在每个词都有效时绕过生成器数量限制；现在自检会将空列表、超过 32 项或含无效内容的保护词拒绝导出，沿用原诊断代码，不改变草稿 schema 或动作语义。
- 仅更新 `runtimes/app-core/src/android_adaptation.rs`、`runtimes/app-core/src/android_recipe.rs` 中的保护词上限校验，以及本实施计划。配方仍不可执行，不新增设备动作，也不解除 38 条固定配方的安全门槛；当前安全等价可执行映射仍为 0/38。
- 验证：该文件定向 Rust 2021 `rustfmt --check` 通过；离线 Windows GNU 目标 `cargo check -p app-core --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。未运行测试、连接设备、执行设备写入、启动 GUI 或构建主程序。

### Honor、Meizu、OnePlus 配方迁移缺口复核（2026-11-06）

- 对照固定来源 `runtimes/android-cleanad/recipes/**` 与 `configs/android-cleanad/recipe-catalog.json`：Honor、Meizu、OnePlus 共 8 条配方、66 个顶层步骤；当前 0 条来源证据为 complete、0 个步骤标为 executable、0 个 typed action，8 条均为 `diagnostic_only`。其中 Honor 2 条共 26 步、Meizu 1 条 8 步、OnePlus 5 条共 32 步（PHK110 Android 15 变体单独计入）。
- 现有闭合动作集只有页面导航/等待、标准 UI toggle、通知渠道、包挂起、快应用服务和 HOME；集成层 `AndroidRecipeRunner` 明确是只读实现，不点击、滑动、启动应用、备份或写设备。来源步骤却包含条件回退、应用/Activity 启动、滑动与滚动、图标/坐标点按、确认弹窗、自绘开关，以及多开关全页状态快照和写后复核；目前既不能完整表达这些控制流，也没有可执行 mutation handler。
- 具体例证：Honor PNM-AN10 的广告设置会在设置搜索失败时改走多级菜单、条件切换“显示系统程序”并点击确认；搜索和浏览器步骤含坐标点击/手势，阅读步骤明确使用自绘开关。Meizu MEIZU-21-Pro 的来源包含截图识别/坐标点击和设备归属检查。OnePlus PJA110 的商店/浏览器步骤虽有精确型号、构建、应用包与 Activity 检查，但仍要经过多级页面导航、对整页开关集合取前后快照并检查非目标项未改变；当前 `SetUiToggle` 不承载这一整页不变式。
- 本次仅完成静态来源与 schema 对照，没有伪造步骤映射、改变 `implementationStatus`、补删迁移门槛或扩展 action schema。下一步应先补齐可审计的条件/页面身份/导航数据模型和有确认、备份、逐步读回及安全恢复的 Rust 执行器，再按型号逐项迁移；未验证的 OEM 页面继续 fail closed。Android 配方执行仍为 0/38，不能删除本地上游源码副本。
- 核对使用 PowerShell JSON 解析统计了 8 条记录、66 个步骤与动作计数，并直接审阅 action enum、validator、只读 runner 和代表性源文件；未运行测试、构建、GUI 或设备操作。静态核对不证明设备/OEM 页面匹配。

### OnePlus PJA110「下拉搜索」来源语义精化（2026-11-06）

- `configs/android-cleanad/recipe-catalog.json` 为该步骤补录来源事实；`metadataStatus` 仍为“仅功能面标签”，因为尚未完成语义与执行审核。固定证据范围扩为上游 `recipe.py` 第 21–89 行，以覆盖步骤过滤/锁屏门、精确导航点击包装、开关快照 helper 和步骤正文。只记录导航标签“设置 → 账号与隐私 → 隐私”、目标/only 名称“个性化推荐”、精确点击与子串筛选模式，以及缺项时报错和非目标状态复核规则。
- 独立核对共享 `tool/fast.py` 后发现：`off(only=...)` 除名称子串匹配外，也会额外选中命中 `TRACK_WORDS` 的保护类开关；本步骤随后会发现非名单状态改变并报告失败，但没有自动恢复。这是上游既有风险，Rust 迁移应采用固定精确目标集合并保留保护项，而不能照搬额外匹配路径。
- `pageIdentity` 仍无法由来源证明：步骤只检查焦点包名 `com.heytap.quicksearchbox`，没有设置页的稳定组件与精确标题；导航标签和目标绑定、设备状态快照、变更语义、回滚以及写后复读的 Rust 闭环也未完成。因此该步骤仍 `executionStatus=unsupported`，配方仍 `diagnostic_only`、无 actions；没有提高任何执行权限或访问设备。
- 本项只更新固定配方元数据及迁移记录，后续继续逐步审计其余来源与共享执行/恢复门。PowerShell JSON 解析计数通过，内置 catalog 加载测试 1/1 通过；未运行 Python 上游、GUI 或 Android 设备操作。

### Android 单跳只读配方导航执行器底座（2026-11-06）

- `NavigateToPage` 闭合数据类型现在同时要求固定源页面和目标页面身份（精确标题、Activity 组件与 owner 包名）；单个动作只能携带一个精确标签，源/目标必须是同一应用的不同页面，且身份必须能由该步骤完整来源证据唯一支持。catalog 的 actions、迁移状态和门槛未改，当前仍为 0/38 可执行。
- Rust executor 只接受与显式设备会话 serial 一致、通过现有 `AndroidRecipeInspectionReport::new` 校验、精确机型与构建匹配、非安全模式、且仅含一个 `NavigateToPage` 的计划；不提供自由标签入口。目标预算为 15 秒，期限覆盖会话锁、ADB 版本探测、只读层级/窗口读取、点击及必要的临时 XML 清理；ADB 候选探测和每条设备命令共享剩余期限。期限到达后不再发起下一条命令；操作系统调度、进程创建及本机文件路径元数据/规范化查询无法被 Rust 同步抢占，因此不是硬实时返回保证，极慢文件系统或设备命令仍可能让调用稍晚返回。
- 点击前必须两次确认源页面身份一致；目标标签要求全层级唯一、可见、启用且属于固定 owner。点击点取精确标签本身的包围框中心，并要求它位于唯一安全可点击祖先内；可变控件/开关祖先、可滚动点击容器、嵌套可点击区域、多个可点击祖先、来源不明包名或目标结构变化均拒绝。只发出一次由 Rust 根据解析坐标构造的 `input tap`，随后最多三轮复核目标页面精确身份；只在目标匹配时成功。目标未到达时仅当源身份仍完全匹配才短暂重试；页面归属变化、身份歧义、超时、暂停或取消都会停止。
- 这是供后续配方映射使用的底层能力，当前没有 recipe action 映射、CLI/GUI 产品入口或真实设备验证；不执行 `SetUiToggle` 或任何设置写入，不改变 catalog/actions、`implementationStatus` 或安全门槛。没有把 OEM 页面或上游导航语义推测成已审核配方事实。
- 验证与独立复核（2026-11-06）：本次六个 Rust 文件通过 edition 2021 定向 `rustfmt --check`；首次 Windows GNU `cargo check` 捕获 `android_page_identity.rs` 缺少 `Duration`/`Instant` 导入，已补齐后复跑通过：`cargo check -p app-core -p app-integration -p app-cli -p app-ui --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml`。复核另发现并修正临时 XML 清理命令可额外越过 15 秒总期限的问题；清理现只使用 deadline 剩余时间，超时后跳过。删除替换 deadline 路径后不再使用的窗口读取辅助函数，复跑未发现本次 Android 文件新增警告；Cargo 输出保留 app-ui 既有的 13 条 unused/dead-code 警告。未运行测试、GUI、ADB、真实设备操作或配方执行。
- 剩余边界：导航器目前是内部底层 API，没有 CLI/GUI 产品入口；catalog 中仍为 0/38 可执行，没有任何真实配方接入，所以这不代表 Android 用户功能已完成。cargo check 只证明目标源码通过 Rust 类型检查，不证明 OEM 页面层级、可点击区域或实际设备行为；这些需先完成来源映射及配方审查，再由专用设备验收。

### Android 通知渠道清单启用 CLI（2026-11-06）

- 补齐上游 `chan_fast.py on <清单.tsv>` 的安全子集：CLI 新增 `android channels enable --serial <SERIAL> (--channel <PACKAGE:CHANNEL_ID>... | --file <TSV>) [--apply]`。清单在建立设备会话前完整校验；只执行用户显式指定的目标，不读取通知正文，不打印原始系统 dump。
- 启用计划要求设备当前观察到渠道明确为 `importance=0` 且未删除、应用通知总开关未关闭；目标必须是策略识别的营销渠道，不能命中保护/服务/系统锁定规则或使用被截断 ID。预览显示每个包、转义后的渠道 ID 和可选的用户 TSV 说明，不直接回显设备提供的原始渠道名；默认只预览，追加 `--apply` 后仍要求交互终端输入独立的精确启用确认短语。
- 执行前核验全批目标并创建同设备备份，保存每个目标当前的关闭状态；逐项复用专用系统通知设置事务、唯一渠道开关、写后系统/UI 状态复读与 AppOps 副作用清理。首个错误/未知结果停止后续目标并保留备份；不自动重试。该备份可通过现有 `channels restore` 预览恢复关闭状态。
- 这是 CLI 端用户操作入口；本轮没有为 GUI 增加直接启用按钮，也未扩大通知渠道候选列表。未迁移上游自动重试/部分异常策略、Vivo 共用 Activity、应用通知页列表 fallback 与其他未知 OEM 页面。
- 验证：本次三个 Rust 文件的 edition 2021 定向 `rustfmt --check` 与 `cargo check -p app-core -p app-integration -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 均通过。未运行测试、构建发布程序、启动 GUI、ADB 或真实设备操作。编译检查不证明系统通知页面的 OEM 匹配和真实启用行为。

### Android 通知渠道启用核心层资格复核补正（2026-11-06）

- 独立审查发现此前营销/系统锁定/前台服务资格只由 integration provider 检查，公开的 `app-core::plan_android_notification_channel_enable` 若被其他调用方直接使用仍可能接受非营销目标。现将 `system_locked` 与 `foreground_service` 纳入瞬态观察模型，并在核心计划函数自身拒绝非营销候选、服务排除、保护项、系统锁定、前台服务及截断渠道 ID；integration 映射原样传递这两个标记。既有 CLI 路径语义保持一致，未增加 UI 或新写入流程。
- 定向 `app-core` 启用计划测试 1/1、`app-integration` 通知渠道测试 1/1 通过；`app-core`、`app-integration`、`app-cli` Windows GNU 离线 `cargo check` 通过，4 个相关 Rust 文件 `rustfmt --check` 通过。未运行 ADB、GUI、真实设备操作或发布构建；核心单测不证明 Android OEM 设置页面的真实点击、复读和副作用清理行为。

### Android 通知渠道启用接入 GUI（2026-11-06）

- Android 管理页现在用候选的当前状态区分操作：CLI `scan` 继续只返回已开启渠道以保持旧清单语义；GUI 专用 `scan_for_management` 额外列出当前关闭且通过营销候选、服务排除、保护、前台服务、系统锁定与完整 ID 检查的渠道。GUI 行内显示开关状态，混合启闭选择不提供批量动作按钮。
- GUI 为明确选择的关闭渠道增加“预览启用所选渠道”。预览在当前设备新会话中重新读状态，调用已有 core 营销资格与保护校验；随后复用已有精确启用确认、同设备执行前备份、逐项页面归属/唯一开关检查、系统与 UI 写后复读、AppOps 副作用清理和失败/未知即停止流程。取消、切换设备、重新扫描或选择变化都会清空待确认的启用状态。
- 独立审查确认 `apply_enable` 会校验计划方向、设备摘要绑定、当前渠道状态/名称/保护字段与应用通知权限，且仅在用户确认后创建执行前备份；GUI 没有直接写手机或自动重试路径。执行前重新观察可以拒绝已过期预览。
- 验证：`app-core` 通知渠道单测 2/2、`app-integration` 通知渠道单测 2/2 通过；`cargo check -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。三项改动 Rust 文件定向 `rustfmt --edition 2021 --check` 通过。Cargo 保留 app-ui 既有 13 条 unused/dead-code 警告。本次未启动 GUI、连接 ADB、操作 Android 真机或构建发布程序；页面/OEM 行为仍需设备验收。
- 通知渠道 GUI 启用入口补齐，不代表 Android 全功能 Rust 迁移完成。38 条机型配方仍是 0/38 可执行，通知渠道未知 OEM/Vivo 页面 fallback 与重试语义仍未迁移，本地 Android 上游源码暂时不能删除。

### Android 上游版本查询迁出 curl 子进程（2026-11-06）

- `AndroidAppVersionChecker` 不再启动系统 `curl.exe`。新增共享 Windows WinHTTP 有界 GET：校验 HTTPS URL、拒绝凭据/片段与 header 注入、禁用自动重定向、按剩余总预算设置超时，并限制响应体上限；版本检查仍只接受固定的官网 manifest/GitHub API URL。
- 沿用 `AndroidAdCleaner` User-Agent、JSON Accept、8 秒请求预算与 64 KiB 响应上限；先查询官网 manifest，失败后回退 GitHub latest；仍不发送设备/电脑/安装标识、不下载或安装更新。远端仍可见请求源 IP。
- 该记录时仅迁移小型只读版本查询；后续“全 Rust 更新网络调用迁出 curl.exe”记录已将 Platform-Tools、ClamAV 与 YARA-X 的更新下载迁至共享 WinHTTP 流式实现。
- 验证：Windows GNU 目标 `app-integration` 定向检查通过；HTTPS 地址与请求头注入单测 2/2、三个相关 Rust 文件 edition 2021 `rustfmt --check` 通过。未发起真实网络请求、未检查 GUI/CLI 页面、未下载运行时或连接 Android 设备；WinHTTP 代理、TLS 和远端响应行为仍需在隔离环境验证。

### ClamAV 与 YARA-X 更新元数据查询迁出 curl（2026-11-06）

- ClamAV GitHub releases 列表与 ReversingLabs YARA 规则提交 API 改用共享 WinHTTP 有界 GET；仍使用 `AntiDefender` User-Agent、30 秒超时和 10 MiB 响应上限，仅接受 HTTP 2xx 后解析 JSON。
- 更新查询仍在原更新流程中按需触发，取消令牌传入 WinHTTP；不会启动 `curl.exe` 子进程或改变现有版本、哈希、ZIP 和发布逻辑。该阶段 ClamAV 运行包/源码包、YARA 规则 ZIP 与 Android Platform-Tools 下载仍调用系统 curl，后续记录已迁移这些下载。
- Defender 更新策略复核：`UpdateThenScan` 先执行其余定义更新并仅按选项跳过 Defender 签名步骤；`LocalScan` 在 core 校验中拒绝任何签名更新参数，扫描执行器不会二次触发签名更新。现有 core 单测覆盖 UNC 来源、跳过 Defender 更新和 LocalScan 拒绝更新参数，本轮未修改该逻辑。
- 验证：`app-integration` Windows GNU 离线 `cargo check` 通过；本轮修改的 ClamAV/YARA-X 文件 edition 2021 定向 `rustfmt --check` 通过。未发起真实网络请求、未下载运行时或连接 Android 设备。该阶段完成时，curl 下载迁移尚未完成，状态由下方后续记录更新。

### 全 Rust 更新网络调用迁出 curl.exe（2026-11-06）

- 复用 `app-platform-windows` 中的 WinHTTP 流式下载器，新增显式 User-Agent/超时参数；仅 HTTPS、最多 3 次 HTTPS 重定向、边收边写、按剩余期限设置 WinHTTP 超时、分块检查取消和文件字节上限。错误提示使用各调用方的来源名称。
- Android Platform-Tools 仍限定 Google 官方清单 URL、100 MiB 压缩包上限和 600 秒；继续下载到独占暂存文件，随后复核 ZIP SHA-256、条目和 ADB 文件摘要，成功后安装，任何失败/取消由暂存守卫清理。
- ClamAV 发布 API 保持 10 MiB/30 秒；运行包和对应源码包流式下载上限各 1 GiB/600 秒，写入唯一 `.part` 文件，保留官方 SHA-256 校验、源码许可归档、暂存解压和原子替换语义。YARA 提交 API 保持 10 MiB/30 秒；规则 ZIP 上限 1 GiB、沿用调用方期限和 `.part` 文件，保留现有归档/规则验证、编译与激活步骤。
- Android、ClamAV、YARA-X Rust 更新路径均不再定位或启动 `curl.exe`；仓库 Rust 源码中 `curl.exe`/`find_curl`/`run_curl` 引用检索为 0。ADB 仍是用户安装/固定管理的系统工具，未将它误列为可删除二进制。
- Defender 更新策略复核结果仍成立：`UpdateThenScan` 顺序更新其他安全定义，按选项仅跳过 Defender 签名；`LocalScan` 拒绝 Defender 更新来源/跳过参数，并由联合扫描 core 单测覆盖。策略逻辑无需改动。
- 验证：五个相关 Rust 文件 edition 2021 定向 `rustfmt --check` 通过；`cargo check -p app-platform-windows -p app-integration -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过。app-ui 仍有 13 条既有未使用/死代码警告；首轮发现并移除 Platform-Tools installer 中已无用途的 ProcessRunner 字段后复核无新增该 crate 警告。未发起真实网络请求、未下载/安装更新、未连接 Android 设备、未启动 GUI 或构建主程序。
- 限制：通用下载器最多跟随 3 次 HTTPS 重定向，低于 curl 默认重定向上限；当前 Google/CDN 与 GitHub 典型链路未做联网验证。取消在每个同步 WinHTTP 请求/读取边界检查；若请求正阻塞，响应可能延迟到当前 API 超时返回（连接/读取超时最多 30/60 秒，且受总期限限制）。代理、TLS、上游重定向和长时取消仍需隔离环境验证。

### Android `WaitForPage` 有界身份等待底座（2026-11-06）

- `WaitForPage` 现在可选携带固定页面身份。旧草稿缺少此字段时仍可反序列化，但运行结果固定为 `PageIdentityUnverified`；携带身份时，预期标题必须唯一且与身份标题完全相同。
- 预览执行等待时使用固定 owner 包名、Activity 组件和精确页面标题，通过既有同设备互斥会话与总期限检查页面。每 250ms 重新观察，只有连续两次完整匹配才返回 `PageFound`；标题歧义立即失败，归属未知/变化、未匹配、超时、取消均不会报告成功。超时、取消和后续动作继续遵循报告状态机。
- 等待仍为只读，不点击或写设置。Catalog actions、配方实现状态与迁移门槛没有改变；当前仍为 0/38 条配方可执行，不因这项通用能力而推断任何 OEM 页面映射成立。
- 验证：相关文件 edition 2021 `rustfmt` 完成；Windows GNU 离线 `cargo check -p app-core -p app-integration -p app-cli -p app-ui --locked --offline --jobs 4` 通过。编译保留 app-ui 已有 13 条 unused/dead-code 警告。未运行测试、GUI、ADB 或 Android 设备操作；真实页面焦点稳定性仍需 OEM/设备验收。

### Android 通用 UI 开关备份与恢复缺口复核（2026-11-06）

- `AndroidBackupEntry::UiToggle` 和设备摘要绑定的清单容器已经存在。后续新增的单步事务执行器可从固定身份页面读取目标及保留项状态并持久化该记录；通用恢复规划器仍将 `UiToggle` 标为不支持，因此持久记录尚不能作为独立恢复入口使用。
- 上游 `off` 依据标签语义关闭广告/推荐项并开启保护项，使用包含匹配和坐标点击；它没有通用 UI 开关状态快照或恢复命令。不同 OEM 配方的包名、页面和同页保护项复核强度并不一致；专用通知/快应用 `on` 也不是通用 UI 开关恢复。
- 后续写入必须逐个来源动作审核：同设备复核固定型号/版本与页面 owner/component/title；唯一目标及标准控件状态已知；持久化绑定来源步骤、页面和稳定目标的原状态备份；点击前再次复核；写后复读页面/目标及来源明确要求的保护项。未知弹窗不得自动接受，状态未知不得重试或宣称成功。只有来源证明该动作可逆且页面仍唯一时，才可提供专用恢复。
- 当时仍无写入执行器，配方动作映射、安全门槛和实现状态未改变；当时仍为 0/38 条机型配方可执行。该次记录为只读源码/上游语义审查，未运行测试、构建、GUI 或设备操作。

### Google VID_18D1 USB 驱动官方包下载与安全暂存（2026-11-06）

- Android 驱动面板新增异步“下载并预检 Google 官方驱动”入口；仅对当前设备厂商 ID `18D1` 开放。下载地址、说明页面和 Google 签名者必须与固定来源清单一致；设备需在下载前仍连接且 instance/hardware IDs 未变化。
- Rust 使用共享 WinHTTP 下载器，限制 100 MiB 压缩包与 600 秒总时限。ZIP 最多 2,000 项、单文件 64 MiB、解压总量 96 MiB；拒绝路径穿越、Windows 危险路径、链接/特殊文件、大小写冲突及超限条目。文件在唯一暂存目录展开，逐项核验 INF VID/当前硬件 ID 和 CAT 的 Windows 信任状态/固定签名者，并在验签前后复算 INF/CAT 摘要；全部成功后原子移入 `downloads/android-drivers/18D1/`，失败/取消清理暂存。
- 下载只填充已预检 INF 路径并清除安装确认；不会调用 PnPUtil、安装驱动或写系统。独立复核发现设备下拉选择在下载期间仍可变化，因此完成消息绑定原设备 instance ID；选择变化时不采用旧 INF 路径，要求重新预检。之后仍由原安装流程重新检查当前设备、VID/HWID、管理员权限、用户确认、CAT 签名和文件摘要，并在安装后重扫。
- 验证：相关 Rust 文件定向 edition 2021 `rustfmt` 与 Windows GNU 离线 `cargo check -p app-platform-windows -p app-integration -p app-cli -p app-ui --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过；app-ui 保留 13 条既有 unused/dead-code 警告。未运行测试、真实网络下载、GUI、PnP 枚举或驱动安装；Google CDN 重定向、Windows WinTrust 在线撤销检查及实际驱动行为仍待隔离环境验收。该流程没有自动回滚能力，仍以用户单独确认作为唯一安装入口。

**独立复核与补充验证（2026-11-07）：** 核对了固定来源清单、Google URL/签名者二次固定、PnP instance ID 与 hardware ID 复核、ZIP 路径/类型/条目及展开体积限制、签名验证和“暂存后仍需单独安装确认”的 UI 接线。相关改动通过定向 Rust 2021 格式检查及 `cargo check -p app-platform-windows --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml`。没有下载驱动、枚举本机 PnP、启动 GUI 或安装驱动；共享帮助文档已修正为说明 Google 专用下载入口。编译与静态审查不证明真实 Windows 目录竞态、WinTrust 撤销检查、CDN 重定向链或 PnPUtil 安装行为。

### ADB 命令行替代边界复核（2026-11-06）

- 当前 Android Rust 实际通过 `adb.exe` 查询版本/设备列表、按用户选定 serial 查询状态并执行固定参数白名单内的 shell 命令；读 UI 层级通过设备 shell 执行 `uiautomator dump`、`cat` 与 `rm`。源码没有 `push/pull/exec-out/screencap/connect/disconnect/tcpip` 调用。
- 替代当前调用链至少要覆盖设备列表与状态解析、显式 serial 选择、shell v2 输出/退出码并为旧设备提供 v1 回退，同时保留取消/超时/输出限额/脱敏语义。只连到已运行 ADB server 的 Rust 客户端不能替代当前 CLI 在服务未运行时的行为，也不能独立支持 USB。
- 完全退役 bundled `adb.exe` 还要实现/验证主机服务启动、USB transport、握手与 ADB key 授权；当前代码未实现这些底层能力，本机 Cargo 缓存中也没有可复用的 ADB client/server/USB transport crate。设备枚举仍依赖用户选择及现有候选路径兼容，现阶段保留 Google Platform-Tools 和 `adb.exe`。
- 本次仅检查源码、Cargo 清单与本地缓存名称；未联网、修改 ADB 流程、运行 ADB、测试或连接设备。该项是后续 Rust 替代设计与真实设备验收门槛，不能因 shell 调用已由 Rust 编排就标记为 ADB 完成。

### 全 workspace 回归验收与剩余迁移门槛（2026-11-06）

- 按全 Rust 迁移验收要求运行 `scripts/BuildRust.ps1 -Action Test`，workspace 测试最终通过。过程中修复了测试夹具未引入实际共享模块、测试缺少类型导入、将 JSON 字段顺序当成协议，以及磁盘时间/Windows 规范路径/Win11 本地冻结资源计数过期等问题。隔离夹具只替代不属于该夹具范围的系统计划任务和任务进度服务，不代表这些系统行为经过集成验证。
- 独立复核发现驱动面板存在未接入的后台 Windows Update 自动扫描路径，与页面“只在用户手动点击时查询 Windows Update”及分类页仅自动运行本机检查的约定冲突。现移除这条孤立路径；面板构造不触发驱动库存/WU 扫描，进入页面仍读取本机驱动清单，WU 查询只由用户显式点击启动。对应“构造无扫描副作用”测试已通过。
- 本次涉及 Rust 文件的 edition 2021 定向 `rustfmt --check` 通过。workspace `cargo fmt --all -- --check` 仍因既有 UI 面板、主题和其他未改文件的格式差异失败；本轮未对这些文件做全局重排。Cargo 构建保留 app-ui 的 unused/dead-code 警告。
- Android 配方状态没有因测试验收而改变：38 条配方仍为 0 条可执行，301 个来源步骤仍需完成语义/页面身份/恢复映射；未连接 Android 设备、未执行写入或启动 GUI。Rust 全功能迁移及安全验收尚未完成，因此暂不删除 `runtimes/android-cleanad` 上游源码副本，也不开始清理其他资源。
- 根目录 `.git` 元数据当前仍不可用，无法通过 Git 状态/差异核验本轮代码与既有修改的边界；本轮只按明确涉及文件逐项审查，没有提交或推送。

### Android 通用 UI 开关单步事务执行器底座（2026-11-06）

- `AndroidRecipeRunner::apply_single_ui_toggle` 仅接收已通过 catalog 完整校验、精确机型与构建匹配、非安全模式、且仅包含一个 `SetUiToggle` 的计划；页面身份、action 来源证据、所有共享/逐配方门槛及精确用户确认仍由现有校验链约束。此入口不执行多步配方、其他动作类型、未知弹窗处理或自由文本点击。
- 写入前按上游 `keep` 的标题包含匹配语义读取同页保留开关；保留项或目标项无法唯一绑定到状态已知的标准开关时拒绝执行。执行前将目标和全部可识别保留项当前值写入设备摘要绑定的 `UiToggle` 备份；页面、目标及保护快照在备份后再次读取并复核。清单中的页面/目标标识是分域 SHA-256，不持久化页面标题、控件文本或设备 serial。
- 单步操作总预算为 45 秒，点击后复读共享该期限；失败后的补偿回滚另有 15 秒预算，所有设备命令受剩余期限约束。只点击一次目标控件。成功须在同一固定 Activity 与精确标题页面上复读目标达到目标状态、且所有保留项的标识集合与状态逐项不变。点击/复读失败或任务取消后，补偿路径不受取消令牌影响；只有原页面身份、原控件身份及当前状态都能再次确认时才点回一次并复读原状态。身份或状态不确定时停止自动点击并返回已保留备份 ID，提示人工检查。
- 独立复核发现该底座仍是单动作能力：完整多步配方的先后顺序/页面跳转仍需统一编排；UI 开关备份尚无 CLI/GUI 还原计划与应用入口；上游隐藏控件、自绘开关、滚动页、弹窗和保护项副作用未迁移。catalog 没有新增 actions 或降低门槛，当前仍为 38 条配方 0 条可执行、301 个来源步骤 301 个 unsupported；不能据此删除 `runtimes/android-cleanad` 上游源码。
- 验证：修改的 5 个 Rust 文件 edition 2021 定向格式化通过；首次离线编译因调用了未导入的进程结果校验 helper 失败，补入本模块专用退出码/取消/超时校验后，Windows GNU `cargo check -p app-core -p app-integration --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --config configs/.cargo/config.toml` 通过。未运行测试、GUI、ADB 或 Android 设备操作；类型检查不证明真实 OEM 页面的标签、控件、保留项或回滚行为。

### Task 8 增补：vivo V1986A 来源证据映射（2026-11-07）

- 按固定上游 `recipe.py` 扩展“系统广告”“阅图锁屏”“应用商店”三段的来源行范围，补全写入页标签、导航标签、目标词和已声明保留词；记录 V1986A 来源注释中的 `systemui`/`KeyguardSettings` 页面 owner 线索，以及应用商店启动包名。仅是源代码证据，不证明运行时窗口身份。
- 记录 `p.sysui` 的 try/finally 复位、锁屏装饰器每段重查、可选入口短路、应用商店底部标签坐标 fallback、固定 40% 屏宽点击副标题行，以及 `off_one()` 先点首个子串匹配后以任意匹配关闭作为成功的歧义风险。保留保护词只对服务管理 `p.off()` 生效、不会用于 `off_one()` 的差异。
- 由于来源中三段的页标签、导航标签及目标子串匹配方式现可逐项定位，移除这三类静态缺项标记；其余 owner/page title、分支等价、目标/保护集合、控件绑定、诊断、备份、回滚及写后复读门槛保持。
- 独立静态核对确认 catalog 仍为 schema v4、38 条配方、301 个步骤；本机型仍为 `diagnostic_only`、actions 为空、3/3 步骤 `unsupported`，整体仍为 0/38 可执行。JSON 解析、来源行范围、字段/文本上限和计数核验通过。未运行测试、Cargo、GUI、ADB 或 Android 设备操作；未删除上游源码。

### Task 8 增补：OnePlus PJA110 来源证据映射（2026-11-07）

- 为下拉搜索、软件商店、商店推广位和浏览器四段补入各自的操作页标签、导航标签、目标词、来源 owner 及共享 helper 行范围；商店推广位六个 target 从文件级 `PROMOTIONS` 常量取证，避免遗漏步骤前声明。
- 记录下拉搜索的 HOME/滑动/BACK 入口与焦点包检查；`app_settings()` 的精确 Activity 快路和最多三次进入设置重试；商店推广段从 PersonalRecommendActivity 返回两层的分支；浏览器启动 Activity 固定值；`close_named()` 操作前目标存在检查、执行后目标关闭与非目标状态一致性复读。
- `read_switches()` 将同名开关写入按标题索引的 map，重复标题可能合并；`p.off(only=...)` 仍是子串选取，实际行绑定和完整保护集未证明。移除能由源证据完整定位的页标签、导航标签、匹配模式缺项；保留页面标题/owner 运行时验证、目标歧义、保护集合、分支等价、动作映射、备份回滚和写后复读门槛。
- 静态核对确认 catalog schema v4、38 条配方、301 个步骤；PJA110 仍为 `diagnostic_only`、actions 为空、4/4 步骤 `unsupported`，整体仍为 0/38 可执行。未运行测试、Cargo、GUI、ADB 或 Android 设备操作；未删除上游源码。

### Task 8 增补：Xiaomi Pad 7 来源证据映射（2026-11-07）

- 按固定上游 `recipes/xiaomi-2410CRP4CC/recipe.py` 补全四个步骤的来源页标签、UI 导航入口、目标标签、目标匹配方式与可选分支。记录系统广告、应用商店、浏览器和负一屏各自的固定启动 Activity；Activity 来自源代码，不代表设备运行时身份已确认。
- 移除四步中可由来源代码直接确定的 `page_labels_incomplete`、`navigation_labels_incomplete` 和 `match_mode_unverified` 静态缺项。保留页面标题/运行时 owner、目标控件集合、保护集合、分支等价、诊断、控件行绑定、备份、写入、回滚及写后复读门槛。
- 显式记录应用商店的 `keep=["推送消息", "应用更新"]`；负一屏的“搜索框保留”只存在于注释且未传入 `keep`，不能作为执行器保护保证。浏览器搜索/功能设置入口在来源注释中允许平板缺失。
- 静态复核：catalog schema v4、38 条配方、301 个步骤；四步来源行范围与对应 `@step` 装饰器一致。Windows GNU 目标下运行本地只读命令 `cargo run --locked --offline --jobs 4 --target x86_64-pc-windows-gnu -p app-cli --bin antidefender-cli -- android recipe-coverage --recipe xiaomi-2410CRP4CC` 成功，报告 4 个仅分类映射、4 个部分来源证据、0 个可执行步骤；命令未连接 ADB。该配方仍为 `diagnostic_only`、actions 为空、4/4 步骤 `unsupported`，整体安全等价可执行映射仍为 0/38。未运行测试、GUI 或设备写入，也未删除上游源码副本。
### Task 8 增补：OnePlus PHK110 来源证据映射（2026-11-07）

- 为 PHK110 ColorOS 16 配方补齐五个步骤的来源行范围、页面/导航标签、固定 Activity、匹配方式、分支和诊断语义；软件商店目标从文件级 `STORE_PROMOTIONS` 常量完整记录 26 项，浏览器广告与个性化页分别记录其两项精确目标。
- 记录每段都重新核验精确型号与 display_id/vendor_os_version 前缀并要求设备解锁；`wait_page` 绑定固定 Activity、精确标题及连续稳定的页面/开关快照，遇到同意/允许按钮时停止而不代替用户确认。`off_exact` 仅按当前可见开关标题与固定目标求交集，并将其他可见行作为 keep；缺少目标或关闭未确认时返回不完整。
- 广告跟踪步骤单独标明其调用 `p.off(page=...)` 处理页面全部可见开关，没有显式目标清单或 keep；该来源行为保持阻断执行，不推断为安全的限定清理。其余运行时 Activity/标题匹配、控件行绑定、备份/恢复和写后复读仍未完成。
- 静态复核：catalog schema v4、38 条配方、301 个步骤；五个步骤的来源行范围均覆盖对应 `@step`，其中商店范围同时覆盖 26 项固定目标常量。Windows GNU 目标本地只读 `recipe-coverage` 命令成功，报告 5 个仅分类映射、5 个部分来源证据、0 个可执行步骤。配方仍为 `diagnostic_only`、actions 为空，整体安全等价可执行映射仍为 0/38。未运行测试、GUI、ADB 或设备写入；未删除上游源码副本。
### 全 catalog 静态迁移覆盖复核（2026-11-07）

- 使用本机只读 `android recipe-coverage` 汇总固定 catalog：38 条配方、301 个来源步骤、301 个部分来源证据、301 个未支持执行步骤；共享执行门槛仍有 3 项，逐配方门槛仍有 228 项，可执行步骤仍为 0。
- 对固定 schema v4 JSON 的逐行字段复核显示：301/301 步均未解决精确页面标题、控件行绑定、保护状态快照、变更语义、回滚和写后复读；300/301 步缺 Activity owner 证据。来源中最接近的 Vivo V2324HA 天气步骤仍缺实际页面标题、目标/保留控件集合和行绑定，不能映射到 Rust 单开关事务。需要目标机型/系统版本的页面证据后再逐步关闭门槛；来源标签或固定 Activity 字符串不能替代运行时页面和保护项证据。
- 本命令只读取应用内固定 catalog，不初始化 ADB、不连接设备、不执行配方。该计数表明来源标签审查不等于迁移完成；在页面/控件语义、分支等价、备份与写后复读 handler 及设备验收完成前，Android 上游源码副本仍须保留。

### Task 8/9 增补：固定 Activity 启动执行基础（2026-11-07）

- 在闭合配方动作集中新增 `StartActivity`：目标必须带固定包名、组件和精确标题；组件仅允许相对类名或属于同一包的完整类名，并且包/组件/标题必须与该步骤完整、已审核的来源证据一一对应。配方仍必须先通过原有全局/逐配方执行门槛。
- 集成层新增单动作 `start_fixed_activity`：仅接受精确机型与系统版本命中、非安全模式、无写入备份要求的单个 `StartActivity`；在同一设备排它锁内以固定参数执行 `am start -n`，随后要求窗口 owner 与唯一精确标题连续两次匹配。总时限 15 秒；取消、超时、命令非零退出/输出截断、标题歧义、身份不符或未知均不报告成功。原始 ADB 输出不返回、不记录。
- 只读预览对 `StartActivity` 只记录“将启动”，不会启动应用或等待后续页面；同一计划中依赖此前 Activity 的步骤也不会被误判为已检查。该 API 仍是单动作能力，尚未接入 GUI/CLI 多步编排；上游 Activity 的 OEM 可用性、运行时页面和完整配方仍需逐项验收。
- Defender 选项复核：定义更新与联合扫描的签名来源/跳过策略、默认/快速/完整/自定义类型，以及仅在 Custom 请求中生效的启动扇区/禁用自动处置选项已在 Rust UI、CLI 和 core 请求校验中接线；本轮未重复修改该逻辑。
- 验证：三个修改的 Rust 文件通过 edition 2021 `rustfmt --check`；Windows GNU 目标离线 `cargo check -p app-core -p app-integration -p app-ui -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml` 通过。存在 app-ui 既有 unused/dead-code warnings。未运行测试、GUI、ADB 或 Android 设备操作；catalog 仍为 38 条配方、301 个步骤、0 条可执行，未删除上游源码。

### Task 8 补充：Vivo V2324HA 天气步骤来源证据（2026-11-07）

- 按固定上游 `recipes/vivo-V2324HA/recipe.py:129-134` 补录单步来源：明确启动 `com.vivo.weather/.WeatherSettings`，`p.off` 传入 `only=["天气服务"]` 与 `keep=["气象预警", "异常天气", "地震预警"]`，随后返回两层。目录只新增确切来源事实，不填入推测的系统页面标题。
- 对照固定 `tool/fast.py:108-128`，`only`/`keep` 使用标题子串筛选；但 `plan_switches` 还允许额外处理命中 `TRACK_WORDS` 的反向保护开关。因此目标集合不能由 `only` 单项封闭推断，目标/保护集合和 helper 分支门槛继续保留。静态补全步骤页标签、直接 Activity 归属及匹配方式的缺项；Activity 的运行时 owner 和精确页面标题仍未在设备上核实。
- `vivo-V2324HA` 仍为 `diagnostic_only`、`actions` 为空、7/7 步骤不可执行。天气步骤没有被单动作 `StartActivity`/`SetUiToggle` 底座强行拆分成可执行流程；多动作编排、唯一控件行、保护项快照、确认/事务、回滚及写后复读仍需实现和验证。
- Defender 更新策略接线按最新确认重新复核：`UpdateThenScan` 顺序运行定义更新；“跳过 Defender 签名”只影响 Defender，ClamAV/YARA-X 更新继续；更新阶段取消则停止扫描，部分更新失败仍扫描并标记部分结果。`LocalScan` 不运行定义更新，GUI 清空/禁用签名更新参数，core 拒绝矛盾参数；本次源码已满足该语义，没有重复修改。
- 本轮只改 catalog 与本地需求/映射文档；未运行测试、GUI、ADB、设备写入或发布构建。后续使用固定本机 CLI 验证 catalog；即便验证通过，也只证明静态目录结构可解析，不证明设备页面/开关行为。

### Task 9 补充：AOSP 通知渠道深链 fallback（2026-11-07）

- `AndroidNotificationChannelProvider` 的 apply 与 rollback 共用 `open_channel_page_locked`：先用 channel ID 深链；只有深链未识别目标页且当前窗口稳定归属 `com.android.settings` 通知设置时，才启动 `APP_NOTIFICATION_SETTINGS` 并传入本次目标包名。页面 owner 必须匹配 AOSP `Settings$AppNotificationSettingsActivity`，随后只在单屏中寻找唯一、完全相等、可见的渠道名。
- 仅当标题节点的最近可点击祖先由 Settings 持有、完整包住标题、在屏内、行高不超过屏幕 1/5、宽度为屏幕 1/2–98%，且其子树不含任何开关、`Allow notifications` 或嵌套可点击项，才允许点击行中心。点击前重读窗口 owner 和层级，并要求节点与之前完全相同。无唯一匹配、需要滚动、inline switch、非 AOSP/未知 owner 均停止，不点击。
- AOSP 静态来源核对：官方 manifest 将 `android.settings.APP_NOTIFICATION_SETTINGS` 映射到 `Settings$AppNotificationSettingsActivity`，加载 `AppNotificationSettings` Fragment；Fragment 从 `android.provider.extra.APP_PACKAGE` 读取包名并按该包加载 PackageInfo/AppRow。该依据校正了此前将 Fragment 类误当作窗口 Activity 的判断。页面启动/目标包绑定仍未在实体设备验证。
- 原执行前同设备备份、显式确认、通知渠道状态复核、AppOps 副作用清理及失败即停止语义保持。此 fallback 不覆盖 Vivo 共享 Activity、其他 OEM、未知 Android 页面，也不实现列表滚动或上游自动重试。
- 验证：目标 Rust 文件 `rustfmt --edition 2021 --check` 与 Windows GNU 离线 `cargo check -p app-integration --locked --offline --jobs 4` 通过。未运行测试、GUI、ADB 或真机操作；无设备行为证明。`android recipe-coverage` 数量不受此通用通知能力影响，配方仍为 0/38 可执行。

### AOSP 通知渠道 fallback 的目标包身份来源复核（2026-11-07）

- 对照 AOSP Android 14 `Settings$AppNotificationSettingsActivity` manifest 与 `NotificationSettings` 基类：`APP_NOTIFICATION_SETTINGS` 路由到该 Activity；Fragment 从 `android.provider.extra.APP_PACKAGE` 取得目标包名，并在缺少 `app_uid` 时通过 `PackageManager.getPackageUid(package, 0)` 解析 UID，再基于该包加载通知设置数据。因此当前 fallback 传入固定目标包名即可建立源码级目标路由，不必为读取 UID 增加额外 ADB 命令。
- 该结论只证明 AOSP 源码契约与命令参数对应；OEM 改写、用户/工作资料安装差异、Activity 启动和实际渲染仍需设备验证。执行器仍同时要求 AOSP Activity owner、唯一渠道名及受限的 Settings 点击行结构；任何页面/结构不匹配都停止，不点击。
- 来源：[AOSP Android 14 Settings manifest](https://android.googlesource.com/platform/packages/apps/Settings/+/refs/heads/android14-d1-release/AndroidManifest.xml)、[AOSP NotificationSettings](https://android.googlesource.com/platform/packages/apps/Settings/+/b99222d2b83e28b1efffd5872f3dab8ebadf0cd2/src/com/android/settings/notification/app/NotificationSettings.java)。
- 未改代码；未运行测试、构建、GUI、ADB 或设备操作。

### Android 探路 TSV 草稿生成差异复核（2026-11-07）

- 上游 `adapt gen <TSV>` 会按末列人工选择和 `--pick` 标题生成 Python 待验证脚本；Rust `adapt tsv-summary` 只返回脱敏计数，`adapt gen` 则要求脱敏探路报告和人工选择 JSON，并产出不可执行 Rust 草稿。
- 两种输入目前没有可安全互连的稳定绑定：上游 TSV 行含包名/页面/标题，但不含 Rust 探路报告的 `snapshotId`、`targetId`、控件状态与设备型号/build 元数据；Rust 报告刻意不保留 UI 标签，不能按行号或文本猜测控件 ID。`AndroidToggleSelection.targetText` 也要求人工输入，不能把手机读出的标签未经用户复核直接当成确认。
- 因此本轮不把 TSV 伪装成 Rust 机型草稿，也不创建合成报告/目标 ID。后续迁移需先定义显式、可复核的“TSV 来源行 ↔ 当前报告 targetId”绑定格式和人工标签确认步骤，继续保证草稿不可执行；上游 Python 生成行为不迁移。该差异继续计入 Android 功能缺口，源码副本保留。
- 只读审查，无代码改动；未运行测试、构建、GUI、ADB 或网络。

### Vivo/iQOO 旧版快应用设置备份恢复差异复核（2026-11-07）

- 此处记录的是后续实现前的差异：上游 `quickapp_setting_backup` 会查找含当前设备 serial、固定 key `switch_quick_app_service` 及 `0|1` 原值的 JSON；当时 Rust `legacy-discover` 只盘点元数据，现代备份恢复也只接受新版设备摘要绑定 manifest。
- 该差异随后按下方“Vivo/iQOO 旧版快应用备份显式恢复接线”完成受限实现：用户显式选定文件、固定字段/key/value 与设备绑定复核、确认、创建新版执行前备份、恢复单个 secure setting 并复读；源文件保留，不扫描或自动挑选候选。该兼容范围不包含 `suspended.txt`、包清单或其他旧版备份内容。
- 本轮只做差异与安全边界审查，没有实现旧格式读取或设备写入；未运行测试、构建、GUI、ADB 或设备操作。该缺口继续计入 Android 全量迁移，不能据此清理 `runtimes/android-cleanad`。

### Vivo/iQOO 旧版快应用备份显式恢复接线（2026-11-07）

- 已在 Rust core 增加只驻留内存的旧版记录类型，仅接受精确的 `serial`、`key`、`original` 三字段 JSON；拒绝重复/额外字段、非目标 key、无效/超长设备标识、非 `0|1` 原值和超过 16 KiB 的输入。调试输出隐藏来源摘要和设备摘要。
- Windows 文件读取器仅接受用户显式提供的绝对路径，要求位于当前 `%APPDATA%\AndroidAdCleaner\backups` 下已识别的直接子目录，文件名固定为 `quickapp-setting.json`，并拒绝重解析点、符号链接、非普通文件、超限文件与读取期间文件变化。读取前校验路径和文件句柄身份，不打印或保存所选路径、原始 JSON、序列号。
- CLI `android quickapp restore` 现在要求且只允许 `--backup <ID>` / `--legacy-file <PATH>` 二选一。旧格式先在建立设备会话前读取校验；core 按该来源及设备预览绑定计划。用户确认后沿用同一执行事务：复核状态、先写入新版同设备执行前备份、写固定 secure setting、复读验证；旧来源文件保留，不自动扫描或择取其他备份。
- Defender 更新/扫描策略另行复核并按最近确认语义保持现有接线：`UpdateThenScan` 依序更新可用引擎，跳过 Defender 只跳过其签名步骤，取消停止后续扫描；部分更新失败仍执行可用扫描且结果标记部分失败。`LocalScan` 不更新定义，GUI 参数清空/禁用，core 拒绝矛盾参数。本次未重复修改该逻辑。
- 验证：core、platform、integration 与 CLI 改动已通过 edition 2021 `rustfmt --check` 和 Windows GNU 离线测试；UI 选择器随后在“Vivo/iQOO 旧版快应用备份显式恢复 UI 接线”完成，状态见下方追加记录。

### Vivo/iQOO 旧版快应用备份显式恢复 UI 接线（2026-11-07）

- Android 设备面板新增“选择旧备份恢复…”入口，文件选择器优先定位当前用户旧版备份根目录。选中的文件只在后台读取；文件路径、原始 JSON 和设备序列号不显示在面板或写入任务日志。
- 读取仍受 Windows 文件存储层的固定目录、子目录、文件名、普通文件、大小及重解析点校验约束。通过严格字段校验后，旧值与当前设备绑定并生成只读预览；UI 将旧来源与新版备份区分显示，并明确旧文件不会被改写或删除。
- 预览与旧来源在内存中配对。来源/计划不一致、设备切换、断连、预览失败、取消或执行结束都会丢弃待执行来源；旧设备的过期执行结果到达时也同时清除待执行计划和确认状态。执行前再次由 integration 层校验设备、计划摘要及来源绑定，然后复用新版设备绑定执行前备份、显式确认、固定设置写入和复读验证流程。
- Defender 签名更新策略保持已批准语义：`UpdateThenScan` 先依序更新就绪组件，跳过 Defender 只跳过其签名步骤；取消阻止后续扫描；部分更新失败仍扫描可用引擎并标记部分失败。`LocalScan` 不更新定义且拒绝矛盾设置，本轮不改此策略代码。
- 验证：5 个相关 Rust 文件通过 `rustfmt --edition 2021 --check`；`app-core`、`app-platform-windows`、`app-integration`、`app-cli`、`app-ui` 的锁定离线 Windows GNU 测试套件通过。组合测试中 `kudu_history::tests::concurrent_deletion_log_writers_are_serialized` 曾因 Windows 测试锁文件访问被拒失败；单项复跑和后续组合测试复跑均通过。既有 unused import/死代码警告与本次改动无关。
- 未启动 GUI，未连接 ADB 或真机；界面布局及 Vivo/iQOO OEM 实际设置行为仍未验证。Android 配方仍为 0/38 可执行，因此 Android 全功能迁移和旧源码清理仍未完成。

### Android CLI 设备连接状态恢复提示（2026-11-07）

- `android devices` 对 `unauthorized` 状态附加“请在手机上点允许 USB 调试”，对 `offline` 状态附加“请重插数据线或重开无线调试”；其他连接状态保持原输出。提示来自固定状态枚举，不触发修复、额外属性读取或设备写入，也不输出序列号。
- 新增纯函数测试，覆盖未授权、离线及其他连接状态不附加提示的分支。
- 定向 `rustfmt --edition 2021 --check runtimes/app-cli/src/android_cleaner_cli.rs` 通过。离线定向测试 `android_cleaner_cli::device_connection_guidance_tests::gives_recovery_guidance_only_for_unauthorized_and_offline_devices` 通过（1 passed）；首次链接因当前 PATH 未包含仓库 MinGW 而失败，随后将 `runtimes/toolchains/mingw/mingw64/bin` 仅加入当前进程 PATH 后重跑通过。测试编译显示 `kudu_malware_cli.rs` 既有 unused imports 警告，与本任务无关。
- 未连接设备、未执行 CLI/GUI、未构建发布程序；测试只验证状态到静态提示的纯函数映射，不证明不同 ADB/OEM 的运行时行为。

### 旧版 `suspended.txt` 恢复差距审查（2026-11-07）

- 固定上游的旧备份目录按型号命名，`info.txt` 不含 serial；`suspended.txt` 仅保存去重包名行。旧 `unsuspend` 未指定包时自动从按目录名排序得到的“最新”备份读取清单，同型号不同手机无法区分，`<型号>-gui` 还会优先于时间戳目录。对 MSA 包，旧流程在解除挂起后会开放网络，但清单没有挂起前联网状态，不能恢复真实旧值。
- Rust 现有现代备份恢复以当前 serial 的设备摘要匹配新版 manifest，并只对固定策略内、已安装且状态明确的已测试包生成计划；执行前创建同设备备份、复核状态、逐项写入并复读。不得把当前摘要伪装成旧文件的来源绑定，也不得按型号自动选旧文件。
- 因此旧 `suspended.txt` 的端用户恢复仍属未迁移。后续若纳入兼容，应采用显式选择、未绑定来源警告、用户确认归属、固定 allowlist、状态预览、同设备执行前备份、逐项复读及部分失败报告。MSA 联网行为需作为独立目标值明示确认；缺失的历史值不可推断。此记录为迁移缺口审查，没有新增设备写入代码，也未运行设备操作。

### Android 适配工具接入 `--pick` 标题清单汇总（2026-11-07）

- Rust CLI `android adapt tsv-summary` 新增可重复的 `--pick <TXT>`，最多 8 份清单、汇总字节最多 1 MiB、汇总有效标题最多 20,000 条。清单按上游约定读取 UTF-8（可带 BOM）、去除每行首尾空白、忽略空行和 `#` 注释；TSV 的标题精确匹配清单标题，继续按 `(package, page, title)` 去重。
- 标题只在内存中参与选择汇总；该项最初仅输出计数，不输出标题、包名、页面、输入路径或原始文件内容，也不保存输入、不连接设备、不生成脚本。后续摘要为建立逐行绑定增加了 TSV SHA-256，原有计数及不回显原始内容的行为保持不变。负向广告/隐私保护标题仍计入保护项，不能转成关闭动作；没有人工勾选的 TSV 行行为保持不变。
- 定向验证：两个 Rust 文件通过 edition 2021 `rustfmt --check`；Windows GNU 离线 `cargo test -p app-core -p app-cli ... adaptation_tsv` 中 CLI 4/4、core 5/5 通过。编译报告 `kudu_malware_cli.rs` 既有 unused imports 警告。未连接 ADB、未运行 GUI 或设备操作。
- 独立复核未发现选择语义或数据持久化问题。该复核时的剩余差异是 Rust `adapt gen` 仍要求带 `targetId` 的探路报告和人工选择 JSON；后续显式绑定实现见本节之后的“Android 探路 TSV 到 Rust 机型草稿的显式绑定”。Python 可执行脚本生成不迁入，Rust 自检保持本机离线且不访问设备。

### Android 通知渠道 payment 服务词完整边界修正（2026-11-07）

- 对照固定上游 `tool/channel_policy.py` 的 `\bpayments?\b`，Rust 将 `payment` / `payments` 排除规则从子串匹配改为完整 Unicode 单词边界匹配。`repayment`、`paymentsomething`、`payment_offer`、ASCII 字母数字相邻及 Unicode 字母相邻均不误判；正常独立 `payment` / `payments` 服务标签仍被排除。
- 规则变更仅修正扫描候选分类；营销词、保护渠道、foreground-service、Vivo 特例、用户选择/确认、备份和写后复读门槛均未放宽。
- 验证：`android_notification_channels.rs` edition 2021 `rustfmt --check` 通过；Windows GNU 离线定向测试 `payment_service_filter_matches_complete_unicode_word_boundaries` 1/1 通过。未连接或修改 Android 设备，未运行 GUI。

### 全工作区 Windows GNU 离线验收刷新（2026-11-07）

- 当前源码执行 `cargo check --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target --config configs/.cargo/config.toml`，工作区全部 crates 检查通过；存在 12 条 `app-ui` unused/dead-code 警告，另有 CLI 测试目标的既有 unused imports 警告。
- 执行同目标 `cargo --config configs/.cargo/config.toml test --workspace --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target -- --test-threads=4`，命令退出码为 0，所有输出的测试套件均通过。此次测试构建并运行测试目标，不等同于 GUI 发布构建。
- 本次未启动 GUI、未连接 ADB/Android 真机、未调用 WUA/驱动安装/Windows 清理或更新系统、未发布程序。编译和单元测试不能证明 Android OEM 页面行为、目标 Windows provider 的运行语义或实际系统变更结果；配方仍为 0/38 可执行，旧 `suspended.txt` 恢复及适配 TSV 到 `targetId` 的安全绑定仍待处理。

### Task 8 静态来源元数据补录：realme RMX3700 六步（2026-11-07）

- 对照固定上游 `recipes/realme-RMX3700/recipe.py` 与共享 `tool/fast.py`，为六步补齐静态页面/导航标签、页面标题与 Activity 来源、显式 only/target/protected 标签以及 exact/substring/dynamic 匹配语义。广告跟踪和应用建议保持动态全开关集合；商店保留九项服务白名单；浏览器显式列出三类广告目标；下拉搜索补齐四个子页面、13 个目标标签及源码明确保留的内容/数据/功能项；小布建议仅列出“资讯服务”目标。
- 对已由源码确认的完整静态字段移除六步中的 `page_labels_incomplete`、`navigation_labels_incomplete`、`match_mode_unverified`。实际页面身份、运行时控件集合和分支结果仍未由当前设备核验；子串匹配或动态页面下继续保留 `target_set_incomplete`，所有步骤仍保留页面/Activity 运行身份、分支语义、保护项快照、控件行绑定、回滚和写后复读等门槛。`metadataStatus` 保持 `surface_label_only`、`executionStatus` 保持 `unsupported`，配方 actions 仍为空。
- Rust 只读验证命令 `android recipe-coverage --recipe realme-RMX3700` 成功：6 个来源步骤均为部分来源证据、0 个可执行步骤；共享门槛 3 项、逐配方门槛 12 项。未连接 ADB、未运行 GUI 或执行设备写入；静态来源补录不证明机型页面当前仍符合上游记录。
- 全 catalog 复核命令 `android recipe-coverage` 成功：38 条配方、301 个来源步骤仍全部是部分来源证据，301 个步骤未支持执行，可执行步骤仍为 0；共享执行门槛 3 项、逐配方门槛 228 项。此次静态补录没有夸大为端用户配方迁移完成。

### Task 8 静态来源元数据补录：OPPO PKH110 七步（2026-11-07）

- 对照固定上游 `recipes/oppo-PKH110/recipe.py` 与共享 `tool/fast.py`，补录广告跟踪、软件商店、浏览器首页/广告/个性化、主题商店和下拉搜索七步的页面/导航标签、标题与 Activity 来源、目标与保护标签、条件分支及匹配模式。软件商店保留 26 项静态推广白名单；广告跟踪仍明确是动态开关集合。浏览器只针对精确广告/个性化项，保留“摇一摇广告”灰置说明及“个性化内容推荐”；下拉搜索补齐八项精确目标并明确保护“搜索范围”数据源页面。
- 仅移除已由固定源码解析的 `page_labels_incomplete`、`navigation_labels_incomplete`、`match_mode_unverified`。设备上的页面标题和 Activity owner、动态目标集、条件分支执行、控件行绑定、保护状态快照、回滚和写后复读仍未验收；所有步骤保持 `metadataStatus=surface_label_only`、`executionStatus=unsupported`、空 `actions`。
- `android recipe-coverage --recipe oppo-PKH110` 显示 7 步部分来源证据、0 可执行；全 catalog 显示 38 条配方、301 步仍全部不可执行，含共享门槛 3 项与逐配方门槛 228 项。未连接 ADB/Android 设备、未启动 GUI、未执行手机写入，也未改变远程仓库。

### Task 8 静态来源元数据补录：vivo V2361A 六步（2026-11-07）

- 对照固定上游 `recipes/vivo-V2361A/recipe.py` 与共享 `tool/fast.py`，补全六步 `p.off(page=...)` 的页面标签、全部导航标签及 `exact` / `substring` / `dynamic` 匹配线索。来源中的系统设置页标题和 Activity 仍无当前设备复核证据；应用商店、i管家和天气仅保留源码明确的启动包名。
- 共享 `plan_switches()` 对 `off(only=...)` 除标题子串外，还可能纳入命中 `TRACK_WORDS` 的开关；因此即使列出 `only` 和 `keep`，目标集也不能标记为封闭。动态分支、页面/Activity 运行身份、完整目标/保护状态、控件行绑定、备份、写入、回滚与写后复读缺口全部保留。
- 六步仍为 `metadataStatus=surface_label_only`、`executionStatus=unsupported`，配方 `actions=[]`；本次只减少由固定源码可证明的静态字段缺项，不启用任何设备动作。

### Task 8 静态来源元数据补录：vivo V2324HA 六步（2026-11-07）

- 对照固定上游 `recipes/vivo-V2324HA/recipe.py` 与共享 `tool/fast.py`，补全六步 `p.off(page=...)` 的页面标签、全部文本导航标签及 `exact` / `substring` / `dynamic` 匹配线索。天气步骤直接启动源码指定的 `WeatherSettings`，其页面和匹配字段已完整，本次保持不变。
- `off(only=...)` 除标题子串外还可能纳入命中 `TRACK_WORDS` 的开关，因此保留目标集合不完整、保护状态、分支、控件行绑定、备份/写入/回滚和写后复读门槛；来源页面标题和 Activity 仍需设备运行证据。
- 六个补录步骤仍为 `metadataStatus=surface_label_only`、`executionStatus=unsupported`；配方 `actions=[]`。这次只清除固定源码能够证明的静态字段缺项，不增加 Android 操作。

### Task 8 静态来源元数据补录：vivo V2309A 七步（2026-11-07）

- 对照固定上游 `recipes/vivo-V2309A/recipe.py` 与共享 `tool/fast.py`，为七步补齐 `p.off(page=...)` 页面标签、所有文本导航标签和匹配方式。天气直接通过固定 `WeatherSettings` Activity 打开，无文本导航标签；该项记为空导航集合，匹配仍为子串加共享动态保护。
- 所有 `off(only=...)` 都会受共享 `TRACK_WORDS` 反向保护分支影响；`only` / `keep` 不是闭合目标集。完整目标与保护状态、分支执行、当前页面/Activity、控件行绑定、备份、写入、回滚及复读仍需单独映射和设备证据。
- 七步仍为 `metadataStatus=surface_label_only`、`executionStatus=unsupported`，配方 `actions=[]`。本次只补固定源码可证明的标签与匹配元数据，不新增或执行设备操作。

### Task 8 静态来源元数据补录：OnePlus PHK110 Android 15 七步（2026-11-07）

- 对照固定上游 `recipes/oneplus-PHK110/recipe_android15.py` 与共享搜索/页面 helper，为七步补齐操作页面标签、全部导航标签、期望页面标题和 Activity 来源。匹配固定为 exact：`navigate()`、`off_exact()` 与首页选择均显式精确匹配。
- `off_exact()` 只按逐步列出的完整 exact 目标集操作：缺目标或同名不唯一即停止，每项操作后核对同一 Activity、标题及开关状态；目标集合可按固定源记录为闭合。浏览器首页的唯一变更目标为“简洁”。保护项快照和非目标联动状态并未完整证明，仍保留保护、运行时页面/Activity、分支、控件行绑定、备份/写入/回滚及写后复读门槛。
- 七步仍为 `metadataStatus=surface_label_only`、`executionStatus=unsupported`，配方 `actions=[]`。来源记录不构成当前 Android 15 设备实测或执行授权。

### Task 8 静态来源元数据补录：OnePlus PKX110 七步（2026-11-07）

- 按固定上游 `recipes/oneplus-PKX110/recipe.py` 与共享 `tool/fast.py` 核对七步页面、导航、标题和匹配方式。服务管理为来源定义的 36 项 `STORE_PROMOTIONS` 精确标签清单；`off_exact()` 只对当前可见集合中与清单精确相交的目标关闭，并保留可见非目标项。两项浏览器广告和个性化清单也按来源固定精确标签记录。
- “广告跟踪”经 `p.off(page=...)` 动态处理当前屏开关；“小布建议”通过 `only` 选中资讯服务，但共享 helper 可额外处理 `TRACK_WORDS` 反向保护开关；这两步保留 `target_set_incomplete`。其余五步的来源目标集闭合，可去除目标集静态缺项。
- 七步的 `metadataStatus=surface_label_only`、`executionStatus=unsupported` 和空 `actions` 保持不变；页面在运行时的标题/Activity owner、开关行绑定、保护状态、分支、备份、确认、回滚和写后复读仍是执行门槛；本次只补静态来源字段。

### Task 11 补充：快应用 provider 进程运行状态迁移（2026-11-07）

- 对照上游 `tool/run.py:421-450`，快应用的“运行中”状态要统计 `pidof <package>` 和 `pidof <package>:provider` 两个进程名的任一非空结果。Rust 原来只查基包，已补为仅对 `QuickApp` 类型追查 `:provider`；`SystemAds` 仍只查基包。
- 保留三态读取语义：任一进程有确认 PID 则返回运行；两个命令均成功证明无 PID 才返回未运行；任一超时、取消、输出截断、错误或无法证明结果时保持未知。
- 改动仅位于 Android 组件扫描的只读 `running` 状态；不改取消、包挂起授权、备份或恢复操作。本次做了静态源对照与三态逻辑复核；未运行测试、构建或 ADB。当前环境未找到 Cargo/Rust 工具链，因此编译验收未执行。
- 为避免把不完整命令回应误报成“未运行”，`pidof` 只有在退出码 0 且 stdout 全部为正整数 PID 时才表示运行；只有退出码 1、stdout/stderr 均为空且未超时/截断/取消时才表示未运行；stderr 有内容、非数字输出或退出码 0 但 stdout 为空均保留为未知。

### 旧版 `suspended.txt` 恢复接线（2026-11-07）

- Core 解析器只接受有界 UTF-8 包名行，支持 BOM、CRLF、空行和大小写不敏感去重；限制文件 64 KiB、唯一包名 128 个，并拒绝非法标识符。调试输出隐藏包名。
- Windows 文件读取仅接受用户明确选择、位于当前用户旧版 Android 备份目录已识别直接子目录中的普通 `suspended.txt`；检查绝对路径、目录边界、重解析点、文件句柄身份、读取上限及读取期间长度/身份。源文件不修改或删除，错误信息不输出路径和内容。
- Rust 恢复预览仅处理当前固定策略内、经验证可挂起、已安装且当前明确为挂起的非 MSA 组件。未知组件不显示其任意包名；未知当前状态会停止预览；已启用、已停用、缺失、受保护或未实测目标均跳过。旧清单没有设备绑定，计划显式标记未绑定并要求用户确认文件属于当前手机；MSA 目标一律跳过且不修改联网设置。执行层再次拒绝未绑定计划中的挂起、MSA、联网变更或新版备份来源。
- GUI 增加显式文件选择与预览入口；CLI `android cleanup restore` 支持且要求 `--backup <ID>` 与 `--legacy-file <PATH>` 二选一。旧格式 CLI 使用独立确认短语。两种入口都复用现有执行事务：设备摘要复核、执行前 Rust 备份、逐项目标状态复核、执行后复读验证；取消或失败仍按现有部分完成结果报告。
- 验证：相关五个 Rust 文件定向 `rustfmt --check` 通过；`BuildRust.ps1 -Action Test` 全工作区通过（CLI 163 项、集成层 86 项相关测试通过）；`BuildRust.ps1 -Action Build` 通过。构建保留既有 unused/dead-code 警告。本次未启动 GUI、未连接 ADB 或真机，因此 UI 实际呈现、旧机型命令行为和设备写后状态仍待设备验收。
- 该补齐只关闭 `suspended.txt` 旧格式恢复缺口，不改变配方执行边界。内置机型配方仍为 38 条、0 条可执行；Android 全功能迁移和旧源码退役仍未完成，暂不清理运行资源。

### 配方来源证据列表上限与诊断错误传播（2026-11-07）

- 工作区全测试发现内置 catalog 无法加载。精确定位为 OnePlus PKX110 的“软件商店·服务管理”来源定义 36 个 `targetLabels`，超过 Rust 原有每列表 32 项上限。将有界列表上限调至 64；每项 512 字节、catalog 总大小 2 MiB、步骤数和所有执行/确认安全门槛不变。
- 新增 core 边界用例证明 36 项通过、65 项拒绝；新增集成回归证明当前 38 条目录仍全部 diagnostic-only 且无 actions。provider 保留固定的底层校验错误，`android recipe-coverage` 只拼接固定错误前缀，不输出目录路径或配置内容；受限 JSON 状态接口仍将失败映射为不可用状态。
- 验证：两个 core 边界用例通过；内置 catalog 集成用例通过；全工作区 `BuildRust.ps1 -Action Test` 通过；CLI 错误传播修改后 CLI 测试 162/162 通过；`BuildRust.ps1 -Action Build` 通过；本轮相关五个 Rust 文件的定向格式检查通过。全工作区格式检查被既有多个未格式化文件阻断，未批量改动无关文件。
- 本次没有连接设备或执行 ADB。全 catalog 仍为 38 个配方、301 个来源步骤、0 个可执行配方；仅修正加载与证据上限，Android 端用户配方功能迁移和源码退役仍未完成。

### Android `check` 固定组件状态摘要（2026-11-07）

- CLI `android check --serial` 现在复用固定 Android 组件扫描器，追加当前已知品牌的上游固定广告组件安装/挂起状态及已安装快应用的挂起/运行状态；不并入使用统计或 Vivo 全局快应用开关。
- 广告组件仅按已识别的品牌族筛选；未知品牌明确显示未推断。缺失固定项只有在 scanner 成功读取并解析非空的用户 0 完整包清单后才显示为未安装。Xiaomi 国内/全球版 MSA 对应项按上游语义隐藏缺失的另一项。快应用只列验证为已安装的固定条目。
- 结果使用固定显示名称，不输出包名、设备序列号、完整应用清单、原始命令输出或备份路径；扫描只读，取消和清单读取失败继续报错退出，不把未知归为未安装。
- Defender 定义更新/联合扫描策略在本轮复核时已满足最近确认语义：`UpdateThenScan` 依序更新，跳过 Defender 只略过其签名步骤；取消停止后续扫描，部分失败仍扫描就绪引擎并标记部分状态。`LocalScan` 清除更新参数且 core 拒绝矛盾请求；没有重复修改该逻辑。
- 本次静态实现后进行定向格式与 app-cli 编译检查；未运行单测、GUI、ADB、Android 设备操作或发布构建。CLI 文本输出是否适配实际 Windows 终端与各 OEM 返回值仍需设备验证；上游 `input_blocked`、快应用全局开关/使用统计合并字段及机型配方写操作不由本项关闭。

### Android CLI 固定组件策略说明（2026-11-07）

- `android components --serial` 与 `android quickapp check/list --serial` 显示固定策略中的用户可读原因：策略保护/保留原因直接说明；没有保护原因但挂起行为尚未验证时标为“仅只读”；只有经验证允许时才提示“可进入预览”，并说明仍需状态复核和明确确认。
- 不输出原始包名、序列号或 ADB 输出；策略说明来自内嵌固定 JSON，未改变 `suspension_supported` 计算、计划校验、备份、执行前复核或写后验证。
- 本项只做代码静态审查、定向格式检查和 app-cli 编译检查；未运行单测、GUI 或 Android 设备操作。实际 CLI 终端呈现及 OEM 设备状态仍需独立验证。

### Android 探路 TSV 到 Rust 机型草稿的显式绑定（2026-11-07）

- `android adapt gen` 保留原 `--report --selections` 模式，并新增 `--report --input <TSV> --bindings <JSON> [--pick <TXT> ...]`。`tsv-summary` 显示输入 SHA-256，绑定 JSON 同时要求 schema 版本、报告 `snapshotId`、摘要和逐行人工 selection；行号按原文件物理行计数。
- 绑定文件形状如下；每个 `selection` 都需由人工填写，且每行必须明确设 `sourceBindingConfirmed=true`。该字段是操作者的核验声明，不是程序可独立验证的来源证据；不会从 TSV 或手机页面自动推断目标控件：
  ```json
  {
    "schemaVersion": 1,
    "snapshotId": "snapshot-id-from-report",
    "tsvSha256": "64-character-sha256-from-tsv-summary",
    "bindings": [
      {
        "lineNumber": 2,
        "sourceBindingConfirmed": true,
        "selection": {
          "targetId": "toggle-1",
          "pageLabels": ["设置", "个性化"],
          "targetText": "个性化推荐",
          "desiredEnabled": false,
          "protectedTerms": ["隐私保护"],
          "explanation": "关闭个性化推荐。",
          "confirmationText": "我已确认关闭个性化推荐。"
        }
      }
    ]
  }
  ```
- Core 只将上游语义明确且人工选择的普通功能开关转换为候选草稿步骤。保护型开关依上游 `want_state` 语义统计并跳过；未匹配标题、已选但语义不明的开关、来源标题/目标状态不一致、重复/缺失/多余绑定、TSV 状态与报告不符、报告快照或 TSV 摘要失配均拒绝生成。相同 `(package,page,title)` 的已选重复行只有在开关状态一致时才按上游去重；状态冲突拒绝生成。页面标签和目标文本由用户在绑定中填写，目标文本还必须与所选 TSV 标题精确相等。
- 报告为隐私保护而不含包名或页面标签，因此程序不能独立证明手工填写的 `targetId` 确属 TSV 行中的应用/页面；绑定是用户人工核验声明，不是自动识别证据。该草稿保持不可执行，不得将此人工绑定用于解除后续机型配方的独立执行验收门。
- 草稿继续经过既有 Rust 自检并持久保存为 `executable=false`；命令不访问设备、不验证真实页面、不生成或运行 Python，也不修改 38 条内置配方的执行状态。既有差异复核中的“待定义 TSV 行到 targetId 绑定”由此项关闭；页面身份、Activity、目标/保护集完整性、分支、回滚和设备实测证据仍未完成，不能据此退役上游 Python 源码。
- 独立复核发现相同 `(package,page,title)` 的已选重复行可能有冲突状态；草稿模式现拒绝冲突，保留一致重复项去重，并确认不同 package/page 不合并。人工手工绑定与 TSV 来源应用/页面的对应关系仍由用户核验，Rust 隐私化探路报告无法独立证明该关系。
- 验收：`rustfmt --edition 2021` 对 `android_adaptation.rs` 和 `android_cleaner_cli.rs` 完成格式化；Windows GNU 离线命令 `cargo test -p app-core -p app-cli --locked --offline --jobs 4 --target x86_64-pc-windows-gnu --target-dir outputs/cargo-target adaptation_tsv` 通过，CLI 6/6、Core 11/11。首次运行因当前 PATH 未含本地 Rust/MinGW 而失败，加入仓库工具链目录后通过；输出仅有既有 unused/dead-code 警告。未连接 ADB/真机、未启动 GUI、未执行设备变更或发布。

### Android 多步只读页面路由执行底座（2026-11-07）

- `app-core` 新增受限路由静态校验：最多 16 步，只接收固定 `StartActivity`、固定唯一标签的同应用单跳 `NavigateToPage`、与当前页面身份连续绑定的 `WaitForPage`；拒绝 unbound wait、跨应用导航、非固定包/组件、所有设置/包变更动作和 `ReturnHome`。页面标签和组件长度/形状须通过约束。
- `app-integration` 新增 `run_read_only_route`：校验设备绑定、来源计划、精确型号与 Android build、安全模式及写入/确认门槛；在单设备互斥锁内执行。固定 Activity/导航各限 15 秒，路由总限 120 秒，页面等待使用来源动作的限时；取消、超时或身份读取失败后停止剩余步骤。结果不含 serial、页面文本或 ADB 原始输出；Activity/tap 的“已尝试”标记只在 `ProcessRunner::Command::spawn()` 成功后设置，因此 ADB 路径/参数校验、暂停、取消、超时或进程启动失败不会误标为副作用未确认；已启动命令后无法复核才标记 `OutcomeUnconfirmed`。
- 该能力只允许改变当前可见页面，不写设备设置；当前没有 CLI/GUI 调用点，也没有把任何 `diagnostic_only` 配方变为可执行。固定 catalog 仍为 38 条配方、301 个来源步骤和 0/38 可执行配方；完整配方仍缺页面/控件行绑定、目标/保护集合、分支语义、确认、备份/回滚、写后复读与机型实测。不得据此移除 `runtimes/android-cleanad` 或其他运行资源。
- 独立只读审查发现并修复 Activity helper 调用参数不匹配、等待错误未形成逐步报告，以及导航状态提前标记的不确定性误报；复核了设备锁、动作 allowlist、身份验证、隐私化结果及配方门槛。`rustfmt` 已按 Rust 2021 edition 格式化五个修改文件；Windows GNU 目标 `cargo check -p app-core -p app-integration --locked --jobs 4 --config configs/.cargo/config.toml` 通过。首次检查捕获并修复上述签名错误；最终检查保留一个本次未修改的 `app-integration/src/release_package.rs` dead-code 告警。未运行单测、GUI、ADB/真机操作或构建发布程序；未清理资源。

### Android 通知渠道关闭 CLI 接入 TSV 清单（2026-11-07）

- 上游 `chan_fast.py` 的 `channels off` 可由显式 TSV 清单选择多个渠道；Rust `android channels disable` 之前只接受逐项 `--channel PACKAGE:CHANNEL_ID`，而 `enable` 与 `verify` 已有受限 TSV parser。
- 关闭 CLI 现复用 `parse_channel_verify_options` 读取 `--channel` 或 `--file <TSV>`，保持两种来源互斥；整个文件路径、普通文件/父目录、UTF-8/BOM、1 MiB 文件大小、字段与最多 512 个唯一目标校验都在创建设备会话前完成。完全相同的重复目标合并，大小写不同但可能指向同一目标的条目拒绝。解析出的渠道展示标签会丢弃，仅把 package/channel ID 传给 `plan_disable`，因此 TSV 名称不会授权关闭目标。
- 执行仍先生成完整预览；只有显式 `--apply` 并输入原精确确认短语后才执行。保留 `plan_disable` 资格筛选、全批预检、执行前备份、逐项系统设置页/目标开关复核、写后系统状态与 UI/AppOps 复读、失败回滚与失败即停。
- CLI 用法与本映射表已同步。验证：修改文件按 Rust 2021 edition `rustfmt --check` 通过；Windows GNU 目标 `cargo check -p app-cli --locked --jobs 4 --config configs/.cargo/config.toml` 通过。遵从当前工作约束，未运行测试、调用 CLI、建立 ADB 会话、连接设备或写入手机设置；故真实 TSV 用户流程和 OEM 系统设置行为仍待设备验收。未清理上游源码或运行时资源。

### Android 通知渠道候选清单 TSV 导出（2026-11-07）

- `android channels export` 新增可选 `--format json|tsv`，缺省仍为 JSON 并保留原有 schema/4 MiB 上限；TSV 每行输出包名、渠道 ID、渠道名，限制 1 MiB 以便复用已有文件输入。TSV 字段超出输入 parser 支持的长度、含控制字符或超过字节上限时，在创建文件前失败；继续使用绝对路径/普通父目录校验及 `create_new` 防覆盖。
- 独立审查发现 TSV parser 可接受部分 Rust 写入执行器不支持的 ID；TSV 现仅包含最多 256 字节且只含 ASCII 字母数字及 `_-.:` 的渠道 ID，并报告省略数量。JSON 仍保留完整扫描候选。TSV 不带表头，可直接被现有 `verify` 与 `disable/enable --file` 解析；每个操作批次仍限制 512 个唯一目标，候选数超过该值时需要用户编辑或拆分。Rust 仍未迁移上游 `applabels.dex` 的本地化应用显示名能力，故导出不含第四列应用名；不得把该项记作完整等价。
- Rust 2021 edition `rustfmt --check` 与 Windows GNU `cargo check -p app-cli --locked --jobs 4 --config configs/.cargo/config.toml` 通过；编译输出保留一个既有 `path_starts_with_name` dead-code 警告。未运行测试、CLI、ADB、GUI 或设备操作。未接触上游远程仓库，也未清理源码/运行资源。

### Android 通知渠道 TSV 导出帮助同步（2026-11-07）

- `configs/android-cleanad/help.md` 原先只说明 JSON 导出，与 Rust CLI 当前默认 JSON、可选 `--format tsv` 的行为不一致。现已同步 JSON/TSV 格式、输出上限、拒绝覆盖、TSV 三列字段、执行器不支持的渠道 ID 会被省略并报告数量，以及 TSV 可供 `verify/enable/disable --file` 使用。
- 本项仅修正文档；逐句对照 `android_cleaner_cli.rs` 的参数、ID 过滤及路径行为完成静态复核。未运行 Rust 测试、构建、CLI、ADB、GUI 或设备操作；没有修改应用代码或清理任何资源。

### Android 配方验收清单来源确认（2026-11-07）

- 用户要求以仓库现有机型清单作为 38 条配方的目标验收清单；未提供额外实体设备型号/系统版本。后续静态映射以固定 catalog 与上游每份配方源码为准。
- 目标清单不等于真机证据。页面 owner、控件行绑定、保护状态、厂商/系统分支和写后状态必须在对应设备上核实；在没有这些证据前，38 条配方继续保持 `diagnostic_only`、`actions=[]`，不能将机型名称或静态源映射作为实测通过，也不能删除 Android 上游本地副本。

### 旧版 `suspended.txt` 缺口状态回核（2026-11-07）

- 本计划第 967 节的差距审查记录的是当时尚未接线的状态；第 1042 节之后的实现记录已补齐该功能。当前 Rust core 有界解析旧包名清单；Windows provider 只接受用户显式选择的旧备份目录普通文件；CLI 与 GUI 都显示来源未绑定并要求用户确认属于当前设备。
- 恢复计划只处理固定策略中已实测、已安装、状态明确且当前挂起的非 MSA 包。执行前复核当前设备并创建 Rust 备份，之后逐项目标解除挂起并读回；旧来源文件不变。MSA 及联网策略跳过，因为旧格式不含可恢复的历史联网值。
- 因此旧版 `suspended.txt` 端用户恢复已从迁移缺口中关闭；不能沿用第 967 节“仍属未迁移”的结论。此复核是静态源码与既有定向测试记录核对，不代表 Android 真机/OEM 行为验收。
- 本次继续迁移前的清理复查发现 `outputs/` 仅 4 个文件、1,825 字节且没有根 `target/`；没有新的安全删除项。下载归档及运行库删除此前已被自动审查拦截，本次不重试。当前主要 Android 剩余工作仍为 38 条机型配方的语义/页面/控件/回滚/写后验证映射；最新 catalog 为 38/38 `diagnostic_only`、0/38 可执行，301 个来源步骤均为部分证据。未连接真机，故不将静态映射当作设备验收。
