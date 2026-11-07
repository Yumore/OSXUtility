# 2026-11-04 GitHub 源码首次推送记录

## 推送结果

- 远端：`https://github.com/Yumore/AntiDefender.git`
- 分支：`main`
- 新初始提交：`d9554874fb80b7a75cfbbfa145d33d301477ad91`（`Initial source snapshot`）
- 推送后执行 `git ls-remote --heads origin main`，远端哈希与该提交一致。
- 用户接受创建新初始提交，并明确表示不需要审核。

## 推送范围

- 从当前工作树创建隔离源码快照，共 2,613 个文件，约 37.2 MiB。
- 包含 Rust workspace 源码、构建脚本、项目配置、图标资源和许可证/上游源码。
- 未包含本地 `documents/`、`outputs/`、`downloads/`、`databases/`、`reports/`、`releases/`，以及根目录构建 EXE 和生成的 `AntiDefenderEngineRelease.ps1`。
- `releases/AntiDefender-1.0.6beta.zip` 为 779,426,175 字节；GitHub 普通 Git 文件超过 100 MiB 会被拒绝，因此未作为源码推送。若要在线分发，应作为 GitHub Release 资产或另行配置 LFS。
- 对常见 GitHub token、AWS access key 和私钥头做了文件名级结果扫描，没有匹配文件；该扫描不是完整秘密审计。

## Git 与传输边界

- 原工作树的 `.git/objects` 不存在，Git 无法读取其现有分支历史或状态；远端当时为空。因此新提交从当前源码快照开始，不包含不可用的旧本地历史。
- 原工作树 `.git` 未改动。有效的推送仓库保留在临时路径 `D:\Temp\AntiDefender-push-preflight-20261104`，并跟踪远端 `origin/main`。
- 全局 `http.sslVerify=false` 导致 TLS 安全警告。没有修改全局设置；隔离仓库使用 `http.sslBackend=openssl` 且 `http.sslVerify=true` 完成推送和远端核对。
- 本次只推送了源码快照；未构建、运行测试或启动 GUI。
