# 2027-01-01 GitHub Actions 多平台打包

## 问题

仓库根目录没有 GitHub Actions 工作流，三个桌面平台没有统一的 CI 打包入口。既有本地脚本依赖各平台工具链，Windows 发行部署还要求项目内本地工具链和发行资源准备，不适合作为标准 GitHub runner 上的直接打包流程。

## 修改

- 新增 `.github/workflows/package-platforms.yml`，在 macOS、Ubuntu 和 Windows 原生 runner 上并行构建，支持 main 分支推送、拉取请求和手动触发。
- macOS 使用现有 `.app` 打包器并关闭本地预览许可模式，打包器遇到缺失依赖许可时会失败。
- Linux 安装 GTK、Wayland、X11、ALSA 等原生构建依赖，再使用现有 Linux tar.gz 打包器。
- Windows 安装 UCRT64 GNU linker，并调用既有 Rust FinalizeRelease 流程，由它准备资源、验证发行暂存并生成带 SHA-256 sidecar 的完整发行 ZIP。
- 检查打包输出非空并输出 SHA-256，作为独立 GitHub Actions artifact 保存，不创建 GitHub Release。

## 验证范围

本地可检查 YAML 结构、diff 和 Windows 打包入口。Windows 构建脚本允许 CI 显式使用 runner 安装的 Cargo/Rustup 目录，同时保留本地工具链默认路径。实际 Cargo 打包需由 GitHub 原生 runner 执行。本地 macOS 主机无法证明 Windows/Linux runner 的工具链安装和 GUI 运行行为，artifact 上传和用户界面运行也不由静态检查覆盖。

## Windows 输入与校验（2026-12-31）

在仓库根目录使用 Python 3.11+ 运行 `python scripts/release/verify_windows_lfs.py --pull` 可按 HEAD 拉取并检查发行运行时。省略 `--pull` 仅核对本地内容。构建器读取 MSYS2 安装输出和实际 Rustup 位置，发行工具二次构建继承相同路径。上传前将 ZIP 哈希和文件名与 .sha256 内容逐字比对。

## 原生架构与产物复核（2026-12-31）

| 平台 | runner | Rust host |
| --- | --- | --- |
| macOS Intel | macos-15-intel | x86_64-apple-darwin |
| macOS Apple Silicon | macos-26 | aarch64-apple-darwin |
| Linux x64 | ubuntu-24.04 | x86_64-unknown-linux-gnu |
| Linux ARM64 | ubuntu-24.04-arm | aarch64-unknown-linux-gnu |
| Windows x64 | windows-2022 | x86_64-pc-windows-gnu |

- main 推送、PR、手动触发均跑五项。保留原有 x64 作业和包名称，ARM 使用独立名称。CI 关闭全程序 LTO，设置 16 个代码生成单元以降低链接峰值，仍按 release 构建。仓库本地默认优化配置不变。
- Linux runner 补充 PipeWire、Clang 和显示依赖，外层与内层 Cargo 统一使用默认源。macOS 先按目标预取离线许可收集所需依赖，禁用预览模式。
- `scripts/release/verify_desktop_package.py` 在临时目录解包，检查 Mach-O 主程序、菜单栏助手及 Finder 扩展，或检查 ELF64、Windows GUI 与 CLI 的 PE 机器类型。逐包校验 YARA-X 摘要和必需资源，拒绝用户快照、备份和 LFS 指针。
- 主程序新增只读 `--version` 分支，捕获进程退出状态、系统和架构。通过后才上传对应的应用包。每项的 `-verification` 独立上传已有证据，失败时可能只有部分文件。GUI 交互、安装、Developer ID、公证和 Android 设备操作仍需单独验收。

## Windows 发行链接复核（2026-12-31）

标准 FinalizeRelease 一次构建 GUI、CLI 和发行工具，确保 Cargo 特性和输出目录一致。发行工具继续执行原有的输入检查、Cargo 增量构建、事务部署、外部资源准备与校验。仅验证和单独 BuildMain 保留原工具入口。二次调用仅在当前目录规范化后匹配仓库根目录时复用该路径，配置与目标目录使用仓库相对路径，避免将 Windows 扩展路径直接传给 GNU 工具。失败摘要保留链接器诊断和最后几行输出，过滤 URL。

## Windows YARA-X 规则许可

[ReversingLabs 上游 LICENSE](https://github.com/ReversingLabs/reversinglabs-yara-rules/blob/e0a0be54aa1e11ccfd6854e4f19e9476f328fd84/LICENSE) 从版权声明开始，没有独立的 MIT License 标题。Windows 发行校验按已复核原文的 SHA-256 对照完整文件，兼容 CRLF 和末尾换行。校验不改写原始文件，Win11Debloat 仍使用原有规则。上游如变更版权或许可正文，先核对版本、条款及随包文件，再更新固定摘要。

## Windows ZIP 归档

发行工具只对完整的卷根及其下级路径查询文件属性，从父目录到子目录逐级拒绝重解析点。归档复核按解压流实际返回的字节数从原文件读取相同长度，并检查两端同时结束。不同读取边界不会被误判为内容变化，长度不同或任意字节不符仍会失败。

## 包内 GUI 与核心功能冒烟（2026-12-31）

原有 `--version` 在创建窗口之前就会返回。五个任务现统一在清单、签名或摘要、资源、版本校验后，从独立临时工作目录运行解包所得的主程序。冒烟失败时仍上传验证记录，停止上传对应应用包。

| 阶段 | 成功条件 |
| --- | --- |
| Overview | 原生事件循环进入总览，平台可识别且能力列表非空 |
| Scan | 清理页通过后台任务扫描临时样本，准确找到唯一空目录且没有跳过项 |
| Hosts | 从系统 Hosts 文件完成只读完整性检查并在页面显示结果，未托管也属于有效检查结果 |
| Inputs | 归档页压缩预览得到一个 32 字节文件 |
| Preview | 创建 ZIP 再打开，核对条目名称、声明大小和解压预览 |
| zip-roundtrip | 解压到新目录，逐字节核对二进制内容，清理样本后关闭窗口 |

- `--internal-gui-smoke` 复用主程序窗口、页面渲染、业务任务与回调。前五个阶段分别读取根窗口的 OpenGL 帧缓冲，要求至少 640 × 400 像素、16 种颜色，且五帧 SHA-256 各不相同。只记录尺寸和摘要，不保存图像或 Hosts 内容。
- `scripts/release/verify_desktop_package.py` 限时 120 秒，核对顺序、退出码和崩溃信息。重复帧、缺步骤和异常退出都会失败。执行 `python -B scripts/release/test_verify_desktop_package.py` 可单独复核判定逻辑。每项的 `-verification/gui-smoke.log` 保存进程输出。
- Linux 使用 D-Bus 会话、Xvfb 和 Mesa 软件渲染，macOS 使用 runner 桌面会话。Windows 使用 [pal1000/mesa-dist-win 26.3.3](https://github.com/pal1000/mesa-dist-win/releases/tag/26.3.3) 的 release-msvc 构建，[发行脚本许可证为 MIT](https://github.com/pal1000/mesa-dist-win/blob/26.3.3/LICENSE)。工作流固定并验证 7z 摘要，仅在清单校验后向临时副本添加原版 x64 DLL，不修改上游或将其装入发行 ZIP。
- 测试使用临时用户配置与独立样本，关闭自动更新、计划任务启动、登录项迁移和托盘交互等副作用。程序内切换页面并调用界面使用的任务入口，未模拟鼠标点击，不包含首次引导、管理员写入、真实清理、外部服务、设备或安装升级验证。

### Linux X11 初始化（2026-12-31）

[首次 GUI 运行](https://github.com/Yumore/OSXUtility/actions/runs/52931138051) 的 Ubuntu x64 和 ARM64 均在创建窗口时报告 `Library libxkbcommon-x11.so could not be loaded`。锁定的 `xkbcommon-dl 0.4.2` 动态加载 X11 模块，基础 `libxkbcommon-dev` 未提供该库。两个任务都安装 `libxkbcommon-x11-0`，并在编译前加载 `libxkbcommon-x11.so.0` 检查可用性。Linux 包内 README 也标注该运行依赖。冒烟失败时，Actions 优先显示 GUI 日志末尾，缺少 GUI 日志时保留构建诊断。

## 包内原生鼠标键盘端到端测试（2027-01-01）

保留渲染冒烟，随后由同一验证脚本启动第二个进程 `--internal-gui-e2e`。在五个原生 runner 上，交互测试和独立文件检查全部通过后才上传应用。单个控件等待上限 12 秒，端到端进程上限 120 秒。每个任务的 `-verification` artifact 包含 `gui-e2e.log`，失败摘要优先显示该日志。

| 平台 | 原生输入路径 |
| --- | --- |
| macOS Intel 和 Apple Silicon | 通过 AppKit 给本应用窗口投递 NSEvent，按视图翻转及屏幕缩放换算坐标。不控制其他应用的系统指针。 |
| Windows x64 | 检查前台窗口、客户区坐标和鼠标命中窗口，通过 SetCursorPos、SendInput 移动指针、点击和敲键。 |
| Linux x64 和 ARM64 | 在 Xvfb 独立显示器上按进程与标题定位窗口，核对焦点后用 XTEST 输入。Ubuntu 24.04 安装原版 [xdotool](https://github.com/jordansissel/xdotool)，[BSD-3-Clause](https://github.com/jordansissel/xdotool/blob/main/COPYRIGHT)，版本随任务保存至 `xdotool-version.txt`，工具不进入发行包。 |

交互驱动从现有控件响应获取位置，必要时将导航及清理、Hosts 等目标滚动到可见区域。驱动只读检查业务状态，页面跳转、文本修改和任务启动全部由控件处理。三个输入框都先输入一个字符并退格，再键入相对路径。日志按顺序记录 48 个控件操作、原生输入后端、鼠标释放次数及退格次数。

1. 点击清理页和空目录选项，输入扫描目录，核对唯一空目录及跳过数量。取消移除后再确认移除，等待自动重扫归零。切换到大文件页，对默认阈值 100 MiB 的文件重复扫描、取消、移除和重扫。
2. 点击 Hosts 页检查初始状态。预览离线映射，验证一条冲突和一条可应用映射。取消后再确认写入，等待指纹匹配。打开备份管理并刷新，预览更新前的备份。取消一次，再确认恢复，等待指纹被移除、状态回到未托管。手动备份，预览该份备份，取消删除再确认删除，核对只保留更新前和恢复前的两份快照。
3. 切换到归档压缩页，输入文件名，预览后取消创建，确认没有启动任务或生成文件。重新打开确认窗口并创建 ZIP。
4. 切换解压页，输入 ZIP 路径，检查预览条目并确认解压。Python 在进程退出后独立读取 ZIP 和解压文件，逐字节与随机样本比较，并检查源文件。

本地复现请在独立桌面会话运行现有解包验证脚本，Linux 使用工作流中的 Xvfb 启动方式。测试使用临时配置，未覆盖管理员写入、系统回收站接口、首次引导、文件选择器、外接设备或安装卸载。

### Windows 鼠标命中同步（2026-12-31）

[首轮 Windows 任务](https://github.com/Yumore/OSXUtility/actions/runs/52942796061/job/163912930465) 的第二次鼠标释放已到达窗口，但空目录选项卡没有报告点击。系统光标位置更新和窗口处理移动消息可能发生在不同帧。现在 Windows 先移动光标，等同一控件报告悬停、应用感知的坐标与中心匹配、系统指针仍在目标窗口指定位置后才发送按下和释放事件。超时报告控件中心和窗口指针位置，保留 19 步顺序和业务结果校验。

### macOS 窗口焦点同步（2026-12-31）

本机重复启动时，已有可见画面的窗口偶尔尚未取得键盘焦点。端到端模式在等待期间对应用自身可见且能接收键盘输入的窗口请求激活，等 AppKit 返回键盘焦点窗口后再投递事件。普通启动和渲染冒烟不启用该逻辑。

### Apple Silicon 调度（2026-12-31）

[第一次](https://github.com/Yumore/OSXUtility/actions/runs/52942796061/job/163912930131)和[第二次](https://github.com/Yumore/OSXUtility/actions/runs/52946749746/job/163926118819)的 Apple Silicon 作业均在未获取 `macos-15` 托管 runner 后被取消。仅将此项切换为 [GitHub 列出的 macos-26 ARM64 runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)。原生 Rust host、Mach-O 架构、应用包、GUI 及输入验证要求不变。Intel 仍使用 macos-15-intel。

### Windows 解压按钮可达性（2026-12-31）

[第二轮 Windows 任务](https://github.com/Yumore/OSXUtility/actions/runs/52946749746/job/163926119219) 通过 ZIP 预览后在定位解压按钮时停止。当时的合并错误不能确定是坐标转换、命中窗口还是光标查询失败。Windows 端到端测试现在先最大化应用，在同一控件与可见区域的交集内检查候选位置。没有可用位置时在原有时限内等待，不点击其他窗口。坐标转换和光标查询有独立诊断。普通启动和其他平台保持原样。

### 隔离写入和复核边界（2027-01-01）

- 仅 `--internal-gui-e2e` 在启动工作线程之前锁定临时目录。要求工作目录匹配，样本路径规范化后仍位于预定位置，备份、指纹、回收目标及 ZIP 输出均未存在。必需样本缺失或重定向时启动失败。脚本先放入一份占位备份，要求包内程序拒绝启动且不修改备份和临时 Hosts，再移除占位文件运行正常交互。普通入口不读取测试路径。
- 清理复用原扫描、确认、路径、修改时间、大小及空目录复核。最终移动限定在 `case/empty`、`case/large.bin` 到 `isolated/trash`。Python 比对大文件移动前后 SHA-256、空目录、保留文件及两个目录的完整清单。临时目录随测试销毁。
- Hosts 复用异步任务、解析和更新规划、预览与确认、指纹保存和检查。隔离文件替代下载、系统授权写入和 DNS 刷新。写入前复核预览和原文，独占创建备份及暂存文件，回读后替换。隔离环境和正式版共用备份存储、预览、确认、恢复前校验和删除流程，隔离模式将最终替换限定在临时文件。
- Python 核对带来源和摘要的文件名，逐字节比较更新前、恢复前的两份快照和最终 Hosts，检查 CRLF、原有冲突项、托管区块与临时文件残留。在交互进程前后只读比较系统 Hosts 摘要，超时也执行，不把系统内容和摘要写入日志。五个任务继续以包内验证为上传前置条件。

### 正式版备份管理与安全复核（2027-01-01）

更新前、恢复前以及手动快照共用 `app_core::hosts_backup`，使用 `hosts-时间戳-来源-SHA256.bak`。目录来自平台配置或程序目录，不接收界面输入的任意路径。仅识别本工具的快照及旧版命名。目录逐级拒绝符号链接和 Windows 重解析点，文件限普通文件和 1 MiB，Unix 额外拒绝多硬链接。独占创建后同步和回读校验，Unix 新目录和文件分别使用 0700 和 0600。已有备份不批量改名或迁移。

预览展示原文件和备份摘要、目标及内容。旧格式没有历史摘要，单独警告。摘要只能检测内容和文件名不一致，无法认证来源。空白、控制字符、无效 IP 或主机名、异常托管标记等阻止恢复。确认时重读当前 Hosts 与快照，核对路径及预览字节，相同内容不重复写。删除需二次确认并重新比对选中的快照，不提供批量清空。

恢复按整文件原始字节执行。Windows 通过系统 API 定位系统目录，保留现有管理员检查、ReplaceFileW、属性恢复、写后校验与回滚，复用 UTF-8、UTF-16 和 GB18030 解码。macOS 和 Linux 复用授权写入，提权端在替换前复核受保护临时文件和原目标摘要。写后更新托管指纹并重新检查状态。DNS 刷新失败或指纹无法持久化时保留提示。替换失败时检查保留的恢复前快照。

工作流验证正式版界面及业务流程。隔离测试不会验证实际管理员授权、系统文件权限、系统 DNS 刷新或 Windows 文件属性回滚。该部分需在可回滚的独立系统上另行验证。
