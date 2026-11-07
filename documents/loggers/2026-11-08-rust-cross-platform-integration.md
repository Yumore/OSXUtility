# 2026-11-08 Rust 跨平台整合记录

- 从本机 AntiDefender 工作树迁入五个 Rust crate、Cargo 锁文件、配置、图标、许可证、脚本、需求文档与 Win11Debloat 运行资源；逐目录 `diff -qr` 确认五个 crate 与来源一致。本机下载、病毒库、已编译程序、发行包和运行报告也已在根目录保留。
- 新增 `app-unified` 共用 egui 入口。编译目标决定平台适配分支，运行时探测可选工具；应用列表与单文件 ClamAV 扫描在后台线程执行。
- macOS 主机 `cargo check -p app-unified --locked` 与 `cargo build -p app-unified --locked` 均通过。编译器仅提示上游依赖 `block 0.1.6` 未来版本兼容警告。
- 未构建 Windows/Linux 目标，未运行 GUI、ClamAV、安装包或系统修改操作。原 SwiftUI 工程未变更；完整功能迁移继续按需求文档推进。
- 后续文件迁移：合并原工程 `scripts`、`licenses` 和 `documents`，逐文件核对 2309 个非 Finder 元数据文件，缺失或内容差异均为 0；源 README 归档于需求文档。根目录已经包含用户迁入的数据库、下载、发行包、报告及 Windows 可执行文件。对比后移除本会话创建的重复 `rust/` 副本，统一使用根目录 Cargo 工作区；根目录 `cargo build -p app-unified --locked` 通过。原目录的 `.git` 和 `.DS_Store` 属于仓库/Finder 元数据，未复制；原 `.gitignore` 的生成物规则已合入本工程。大型本地运行/发行材料保留在工作区并从新仓库的 Git 跟踪中排除。
