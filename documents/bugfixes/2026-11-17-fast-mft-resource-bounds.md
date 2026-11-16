# Fast MFT 扫描器资源与路径边界复核

日期：2026-11-17

## 问题

Cleaner Plus 的可选 NTFS MFT helper 由旧 Python 扫描流程启动。helper 根据卷上的 `$MFT` 声明值直接创建记录数组，且读取缓存按“记录大小 × 16K 条”分配；异常几何、run-list 和父目录链也缺少统一上限。损坏或特制的卷元数据可能造成过量内存分配、整数回绕或不安全候选路径。

## 处理

- 限制扇区大小、簇大小、MFT 记录大小及 `$MFT` 总量；记录数量转换和偏移计算使用 checked arithmetic。
- 将 MFT 读取缓冲区限制为 1 MiB，并限制 run-list、扫描根数、排除路径数、结果数和 JSON 输出体积。
- 给 helper 明确独立 Cargo workspace，避免它被仓库根 workspace 当作未登记成员拒绝构建。
- 要求 run-list 覆盖声明的 MFT 数据长度；发现无效或超出上限的数据时以错误退出。
- 路径重建限制目录深度和 Windows UTF-16 路径长度，拒绝重解析点祖先、`.`/`..`、分隔符、控制字符和无效 UTF-16 文件名。
- 旧 Python 调用方会在 helper 失败时回退到原有 `os.scandir()` 扫描。

## 范围与验证

此次只加固可选 Rust helper；尚未将全磁盘 NTFS MFT 扫描接入统一 Rust Material 页面或 Rust 发行包。统一应用现有跨平台指定目录大文件扫描保持不变。

未运行测试或 Windows 实机扫描。格式与差异检查、可用构建验证结果记录在对应迁移日志中；macOS 主机编译不会覆盖 Windows 专属 `cfg(windows)` 实现。
