# 2026-12-20 GitHub Actions 多平台打包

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
