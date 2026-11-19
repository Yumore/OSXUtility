# Rust 迁移 Batch 68：Kudu 性能诊断

**日期：2026-11-20**

## 变更记录

- 迁移 Kudu Performance Diagnostics 的模型、采样、加密存储、云端生命周期和统一 Material 页面。
- 为 POSIX Kudu 云凭据接入 Keychain/Secret Service，并保留 Windows safeStorage 行为。
- 添加固定 HTTPS 云端传输、三语 UI 文案、进程明细表和本地化的默认记录标题。
- 修复审查发现的云端状态被清除、损坏记录删除、POSIX 并发创建覆盖和后台 UI 操作重叠问题。
- 将重置或离开页面时的预览令牌销毁接入服务层。
- 录制写入与结束需要后台 worker 独占的不可克隆 lease；历史刷新会先恢复失去 worker 的录制，详情页也会重载已恢复记录，避免失败记录卡在“录制中”。新建记录拒绝携带已有云端状态。

## 验证

- `rustfmt` 检查本批新增或修改的 Rust 模块。
- `git diff --check` 通过。
- 修复失败恢复后，`cargo check --locked --offline --jobs 6 -p app-unified` 在 macOS 主机通过。
- 未运行测试、release 构建、实际采样、GUI 运行或云端请求。Windows/Linux 目标尚未编译。

## 迁移边界

- Windows 磁盘计数器与 `sysinfo` 回退、以及 macOS/Linux `sysinfo` 磁盘计数器和内存指标，与上游实现可能存在定义差异。
- 本地云端账号指纹采用 HMAC-SHA256（以 API key 为密钥），只用于本地记录关联，不会上传；与上游 scrypt 算法不同。
- 上游 Kudu 源码保留，待各目标平台验证及功能可达性复核后再考虑清理。
