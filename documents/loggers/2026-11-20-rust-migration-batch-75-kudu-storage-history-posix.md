# Rust 迁移 Batch 75：POSIX Kudu Storage History

**日期：2026-11-20**

## 变更记录

- 新增 `PosixKuduStorageHistory`，实现索引/快照持久化、校验和、保留、告警、取消、比较、导出、打开和删除。
- 使用目录描述符、`openat`、`O_NOFOLLOW`、文件锁、限量读写、临时文件原子替换和 fsync；扫描器拒绝符号链接并检查目录和普通文件挂载身份。
- macOS 使用 Core Foundation 的持久卷 UUID 属性；Linux 通过挂载设备 major/minor 匹配唯一 `/dev/disk/by-uuid` 块设备。无法确认持久 UUID 时失败关闭。
- 接入统一 egui Material Storage History 页面到 Unix Cleanup 导航与操作互斥；补充后台轮询、自动化事件和简中/繁中/英语每日采集不可用文案。
- POSIX 每日采集保持关闭，直到有可验证的空闲和电源状态探测。

## 验证

- `rustfmt --edition 2021`（两个新增 POSIX 存储模块）通过。
- `git diff --check` 通过。
- `cargo check --locked --offline --jobs 6 -p app-platform-posix` 在 macOS 主机通过。
- `cargo check --locked --offline --jobs 6 -p app-unified --bin osxutility-unified` 在 macOS 主机通过；仅有已有 dead-code 和 `block 0.1.6` future-compatibility 警告。
- Linux 目标检查尝试失败，因为 Rust sysroot 没有 `x86_64-unknown-linux-gnu` 的 `core`；Linux 编译和运行时行为未验证。
- 未运行测试、Release 构建、GUI 运行或设备验证。

## 限制

- Linux 文件系统 UUID 可能因克隆而重复；同时挂载时唯一设备映射不成立会失败关闭，但仅先后挂载的克隆无法完全区分。
- macOS/Linux 运行时 UI、真实卷扫描、挂载竞态和导出交互仍需在对应系统验证。
- Windows 实现未修改；全工程仍有大量非 Rust 组件，本批只关闭 POSIX 存储历史这一项平台迁移差距。
