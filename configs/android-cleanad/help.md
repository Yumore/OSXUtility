# Android 功能帮助

AntiDefender 的 Android 页面需要 Windows 上的 ADB，并要求你在手机上确认 USB 调试授权。连接多台设备时，请在页面手动选择目标；应用不会自动选择第一台设备。

## 当前支持范围

- 页面可检查 ADB、Android USB 设备、固定清理策略中的组件状态，并读取通知渠道候选。只读检查不会修改手机。
- 仅对策略允许的固定组件提供预览、备份、确认、挂起/恢复和写后复核。它不是完整应用卸载器或手机病毒扫描器。
- Vivo/iQOO 快应用服务提供受限的备份、确认和复核流程；关闭时可能停止固定服务进程 `com.vivo.hybrid`。
- 通知渠道支持扫描、筛选、只读预览和多渠道关闭/恢复；每批先创建覆盖目标的同设备状态备份，再逐项要求系统设置页核对与写后复读。任一项失败或状态未知时停止后续项目。
- `android channels verify` 可只读复核命令行显式指定的渠道。它不会输出通知正文或其他渠道，也不执行设备修改；无法确认的状态会显示为未知。
- `android channels export` 默认将本次扫描的完整候选列表写入新 JSON 文件；可用 `--format tsv` 导出供 `verify/enable/disable --file` 使用的受限子集。JSON 上限为 4 MiB，TSV 上限为 1 MiB，均要求绝对路径、已有普通父目录并拒绝覆盖；TSV 只含包名、渠道 ID、渠道名三列，超出 Rust 写入入口 ID 字符集或长度限制的项目会省略并报告数量。两种格式都不含设备序列号、通知正文或原始系统响应。
- `android quickapp check`（别名 `list`）按固定策略清单显示快应用的安装、挂起和运行状态；未知状态明确显示为未知，不读取使用统计，也不输出完整应用包清单或原始包名。
- 内置 38 条机型/版本记录仅用于匹配和诊断，**当前可安全执行的配方为 0/38**。不会运行上游 Python，也不会自动点击设置页。
- `android check` 和 status JSON v6 仅从系统窗口策略中的明确布尔字段读取锁屏状态；字段缺失、冲突或输出异常时显示无法确认。状态摘要含 `stayOnWhilePluggedIn`（仅接受 0–7 数值）、`developerOptionsEnabled`（仅接受明确的 0/1）、`foldOpenLikely`（基于屏幕尺寸宽高比大于 0.8 的启发式，不代表铰链传感器状态）和 `backupAvailability`（`available_for_device`、`no_indexed_backups` 或 `unknown`）。备份字段只校验当前型号最新有效记录的设备身份摘要；JSON 不含备份 ID、路径、manifest 或 serial。无法确认的字段按 `null` 或 `unknown` 输出并列入 `unavailableSections`（折叠判断随 `screen` 一并置空）。新增 `inputBlocked`：仅在 Xiaomi/Redmi/POCO 等小米系设备上通过不触发用户按键动作的 `KEYCODE_UNKNOWN` 探测；确认结果为 true/false，无法确认时为 null 并列入 `unconfirmedFields`。JSON 消费者需识别 `schemaVersion: 6`。
- `finish` 可在有同设备插电常亮备份时恢复该值并发送 HOME 按键事件；事件已发送不代表已确认回到桌面。
- `dev-off` 按无线调试、开发者选项、USB 调试的顺序执行，USB 调试最后关闭。连接断开后无法复读时，结果会标为未知；请在手机上检查。
- `finish` 与 `dev-off` 已接入 GUI/CLI 流程，但尚未在真实设备上验证；执行结果仍需在手机端确认。
- 帮助页包含首次连接、开发者选项和 USB 调试的本地分步引导；反馈入口仅为用户主动点击打开的 AndroidAdCleaner GitHub 问题模板链接。
- 应用不会自动填表、生成或复制反馈草稿、附加设备信息或日志，也不提供远程诊断日志上报。

## ADB 与 USB 驱动

- 优先使用本机已有 ADB；需要安装时，只安装配置中固定版本且通过 SHA-256 校验的 Google Platform-Tools。
- Google/Samsung 驱动自动安装受签名发布者白名单、硬件 ID 匹配、管理员权限和显式确认限制。其他厂商只提供官方驱动来源，不会自动安装未知签名者的驱动。
- CLI `android usb scan` 可只读汇总 Windows PnP 中识别到的 Android USB 接口、ADB 接口及异常/未知状态；不输出设备标识、设备名或原始 PnP 数据，不选择设备或安装驱动。
- 驱动安装前先确认目标手机。PnPUtil 可能更新其他兼容设备；取消或断连后重新检查设备状态，不要推断安装已完整成功。
- 华为和荣耀设备若没有 ADB 接口，请确认 USB 调试已开启并接受授权，同时检查开发者选项中的“仅充电模式下允许 ADB 调试”；通过对应手机助手安装驱动后退出助手再重连。原生 HarmonyOS NEXT 5.0 及以上不在 Android ADB 支持范围内，本应用不调用 HDC。

## CLI 检查与备份命令

```powershell
.\antidefender-cli.exe android devices
.\antidefender-cli.exe android usb scan
.\antidefender-cli.exe android check --serial <SERIAL>
.\antidefender-cli.exe android ui-check --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL>
.\antidefender-cli.exe android ui-list --serial <SERIAL> --show-content
.\antidefender-cli.exe android ui-scan --serial <SERIAL>
.\antidefender-cli.exe android ui-scan --serial <SERIAL> --max-pages 20 --show-content
.\antidefender-cli.exe android channels --serial <SERIAL>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.json>
.\antidefender-cli.exe android channels export --serial <SERIAL> --output <ABSOLUTE_PATH.tsv> --format tsv
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels disable --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID> --apply
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID>
.\antidefender-cli.exe android channels restore --serial <SERIAL> --backup <ID> --apply
.\antidefender-cli.exe android channels verify --serial <SERIAL> --channel <PACKAGE:CHANNEL_ID>
.\antidefender-cli.exe android quickapp check --serial <SERIAL>
.\antidefender-cli.exe android quickapp --serial <SERIAL>
.\antidefender-cli.exe android status-json --serial <SERIAL>
.\antidefender-cli.exe android window-observe --serial <SERIAL>
.\antidefender-cli.exe android upstream-version-check
.\antidefender-cli.exe android explore --serial <SERIAL> --output <REPORT.json>
.\antidefender-cli.exe android adapt gen --report <REPORT.json> --selections <SELECTIONS.json>
.\antidefender-cli.exe android adapt draft list
.\antidefender-cli.exe android adapt check --id <DRAFT_ID>
.\antidefender-cli.exe android adapt draft show --id <DRAFT_ID>
.\antidefender-cli.exe android backup list
.\antidefender-cli.exe android backup inspect --id <BACKUP_ID> [--serial <SERIAL>]
.\antidefender-cli.exe android backup create --serial <SERIAL> --confirm
.\antidefender-cli.exe android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>
.\antidefender-cli.exe android backup delete --id <BACKUP_ID> --confirm
.\antidefender-cli.exe android backup restore components --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore quickapp --serial <SERIAL> --backup <ID> [--apply]
.\antidefender-cli.exe android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]
```

`<SERIAL>` 是本机占位符；请勿将真实设备序列号复制到公开 issue、聊天或截图。`ui-check` 只打印屏幕尺寸和节点计数，不会点击或更改设置。

`ui-list` 默认仍只显示聚合信息。只有显式指定 `--show-content` 才会在当前终端临时显示当前页可见文字和标准开关状态；内容不写入操作日志、报告或备份，不含设备序列号、资源 ID 或原始 XML。默认隐藏 `com.android.systemui` 和未提供 package 归属的文字；显式追加 `--include-systemui` 会一并显示这些内容，可能含通知或其他个人信息。自绘开关状态不猜测，未知 checked 状态显示为未知；命令不点击、不翻页、不提供坐标或变更计划。

`ui-scan` 对当前前台应用的已识别纵向列表逐屏读取标准开关，默认最多 60 屏；可用 `--max-pages 1..60` 收窄页数。此命令会滚动当前页面，但不点击开关或写入系统设置；窗口归属变化、滚动区域不明确、页面变化或出现滑块/可调节控件时会停止。扫描结束后页面停留在扫描位置。开关标签和状态默认隐藏，只有显式指定 `--show-content` 才临时输出到终端；结果限 128 项和 32 KiB，不写入本机日志、报告或备份。未知开关状态保持未知；单选框和无法唯一关联标签的控件不列入结果。

`window-observe` 默认隐藏窗口包名/组件名；显式使用 `--show-owner` 仍仅显示只读归属提示，不证明页面身份，也不授权点击或修改设备。`upstream-version-check` 访问固定的 AndroidAdCleaner 上游版本端点，与本地迁移基线比较；不检查 AntiDefender 更新，不下载/安装，也不发送设备字段。远端仍可见请求源 IP。

`explore --output` 将受限的单屏探路摘要保存到新文件。检查并手工准备选择 JSON 后，`adapt gen`（等同于 `adapt draft save`）会复核输入并在当前用户目录保存 Rust 机型草稿；草稿始终不可执行，不生成或运行 Python，也不连接或写入手机。`adapt draft list/show` 用于列出或查看本机草稿。`adapt check`（也可写作 `adapt draft check`）仅离线校验已保存草稿及其探路报告，不连接手机，不能证明配方适用于真实设备。上游会与手机界面交互的 `adapt check` 和配方执行器未开放；不要把离线自检结果当作设备兼容性确认。

`channels export` 默认生成候选 JSON（`schemaVersion: 1`），包含完整候选包名、渠道 ID、渠道名和数量；`--format tsv` 生成三列包名、渠道 ID、渠道名，可直接提供给 `channels verify|enable|disable --file`。TSV 会省略 ID 长于 256 字节或不符合 ASCII 字母数字及 `_-.:` 字符范围的候选，并报告省略数量；需要完整候选时使用默认 JSON。JSON 文件最多 4 MiB，TSV 文件最多 1 MiB；两者都要求绝对输出路径、已有普通父目录和不存在的目标文件。包名与渠道标识可能反映手机上安装的应用；分享文件前请自行检查。导出只保存本次扫描结果，不含 serial、通知正文、系统原始响应或设备写入动作。

`channels disable` 可重复提供 `--channel PACKAGE:CHANNEL_ID`，每批最多 512 项；先重新扫描并展示全部目标预览。不带 `--apply` 时绝不修改手机。追加 `--apply` 后仍需在交互终端输入程序显示的精确确认短语，非交互终端拒绝执行。执行前会创建一份覆盖全部目标渠道的本机备份，再逐项使用可识别的 Android 通知设置页；每项都须确认应用归属、目标渠道标题和唯一开关，并在写后复读检查。任一项失败、页面未知或结果不确定时停止后续项目；已完成的部分与备份 ID 会报告，不会宣称整批成功。

`channels restore` 需要显式提供当前同设备备份 ID。程序从备份确定目标，即使关闭后的渠道不在当前候选列表中也能生成预览；不会根据渠道名猜测目标。若任一备份渠道无法在当前设备安全识别，预览会失败关闭。不带 `--apply` 时仅展示预览。追加 `--apply` 并在交互终端输入精确确认短语后，执行前会先创建一份覆盖全部目标的当前状态备份，再按受支持的设置页逐项恢复备份记录中的启用/关闭状态并复读。不恢复原始重要性等级。未知页面、状态变化、应用通知权限不明或副作用会停止后续操作，并保留备份；不会发送 HOME。

关闭和恢复如无法识别页面、应用通知权限无法安全维持，或发现应用总开关/同应用其他渠道副作用，会拒绝操作或尝试撤销当前目标并停止批次。成功时输出执行前备份 ID；部分完成会说明已处理数量、备份 ID 和停止原因。GUI 与 CLI 均执行逐项事务，批次不是原子操作；无法确认的 OEM 页面不会按坐标或首个开关猜测。

`quickapp check` / `quickapp list` 只检查随应用固定的快应用策略项。包清单扫描失败时命令会以错误退出，不会把未知误报成未安装；挂起或运行状态读取不完整时显示“未知”。它不读取 `dumpsys usagestats`，也不输出原始包名或设备序列号。

设备变更必须先查看页面预览，再执行明确确认。多数现有 CLI 设备写操作使用 `--confirm`；`channels disable|restore` 和 `backup restore` 必须显式加 `--apply` 才请求执行，并在交互终端再次输入对应流程显示的完整确认短语。没有 `--apply` 时只预览；非交互终端不能执行这两类设备写入。`backup export` 是明确请求的本机文件导出；`backup delete` 不带 `--confirm` 时只预览，带 `--confirm` 后仍要求交互式精确确认。不要把断连当作变更成功证明。

`android backup create --serial <SERIAL> --confirm` 会先列出可安全记录的固定组件挂起状态；输入程序显示的确认短语后才写入本机备份目录。确认前会再次扫描，状态变化时拒绝创建。快照只含已验证支持挂起的固定组件状态，以及创建时可读取的插电常亮值（仅接受 0–7）；不会保存应用数据、通知渠道或通知正文，也不会修改手机设置。此命令需要交互终端。

`android backup export --id <BACKUP_ID> --output <ABSOLUTE_PATH>` 只导出有效索引中的已验证备份清单 JSON。导出内容包含设备型号、系统版本、应用/组件标识与状态、备份设置值及设备身份摘要；不含明文序列号。目标路径必须是绝对路径，已有文件不会被覆盖；请谨慎保存，不要公开分享。

`android backup delete --id <BACKUP_ID> --confirm` 只删除有效索引中的本机备份，不连接或修改手机。执行前必须在交互终端输入完整确认短语；非交互环境拒绝执行。删除要求备份目录只含普通 `manifest.json`，含额外文件或重解析点时拒绝，不递归删除。删除后重新读取索引确认结果。

`android quickapp --serial <SERIAL>` 是 `android quickapp check --serial <SERIAL>` 的简写，保留上游省略动作时默认只读检查的语义；仍使用固定清单，不读取使用统计或输出完整应用列表。

`android backup restore components` 只处理备份中的固定组件挂起记录，复用组件恢复预览；其他备份记录会列出跳过原因。`android backup restore quickapp` 只恢复精确匹配的 Vivo/iQOO 快应用服务设置，目标为关闭时预览还会说明是否需要停止固定服务进程。两种模式都要求显式 `--serial` 和 `--backup`，恢复计划会校验备份属于该设备；`--apply` 之后还必须通过交互确认，执行前会按原有流程备份当前状态并在变更后复核。中途取消或设备断开可能留下部分结果，请查看命令报告、设备状态和新备份。

这不是通用清单恢复器：仅支持明确实现的恢复类型。通知渠道需使用 `android channels restore` 并选择含有受支持渠道状态的同设备备份；插电常亮可通过 `android backup restore stay-awake --serial <SERIAL> --backup <ID> [--apply]` 单独恢复。插电常亮入口只修改这一项，执行前保存当前值并复读验证，不发送 HOME。`android finalize finish` 仍是另外一个收尾流程，会恢复插电常亮并发送 HOME 按键事件。对没有对应恢复类型的备份，不要尝试把某个恢复模式当作其他类型的恢复方法。

## 隐私与限制

应用不会读取通知正文，不会把设备页面内容自动发送到网络。反馈入口仅是无查询参数的 GitHub 问题模板链接；打开页面不会自动填入、复制或提交内容。应用不生成反馈草稿，也不接入远程诊断日志上报。探路报告不保存页面文字、控件 ID 或原始层级，但仍可能包含型号和系统版本；分享前请自行检查。备份位于当前 Windows 用户目录。真实 Android 设备、OEM 页面差异和 USB 驱动安装仍需要逐机验证。
