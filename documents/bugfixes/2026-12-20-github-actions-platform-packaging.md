# 2026-12-31 GitHub Actions 多平台打包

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
| macOS Apple Silicon | macos-15 | aarch64-apple-darwin |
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
