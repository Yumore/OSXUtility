# 应用升级逻辑优化工作记录

日期：2026-12-13

## 处理记录

- 盘点第三方应用、包管理器、产品自更新、Repo Store、安全定义数据和 Android CleanAD 更新的 owner，保留各来源安装边界。
- macOS Applications 页增加并行检查 Sparkle、Homebrew Cask 与 App Store 更新的入口；清理本次不可用来源的旧报告。
- Android Devices 页增加仅面向已连接设备官方 CleanAD 的更新闭环：本机已装包检查、用户确认、固定官方清单、APK 大小/SHA-256/二进制 manifest 包名和版本校验、显式 serial ADB `install -r`、安装后版本回读。
- 检查工作区差异时保留已有 `.DS_Store` 和 `runtimes/android-cleanad` gitlink 改动，不纳入本次更改。

## 复核与验证

- 初次整文件格式化触及多个无关旧模块；已恢复这些路径，并恢复大文件的无关格式变化，仅保留任务代码差异。
- 已运行定向 `rustfmt` 格式化本次涉及的 Rust 源文件。
- 未运行测试、编译、APK 打包、真实 ADB 安装或设备 UI；Windows/Linux 平台运行行为也未验证。
- 已通过独立审查，仅将本任务源码与文档提交到本地；未推送远程。
