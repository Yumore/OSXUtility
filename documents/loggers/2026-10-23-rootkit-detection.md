# Rootkit 检测接入记录（2026-10-23）

## 改动

- 打包 Machunt v2.0.0 脚本及 MIT 许可；app-integration 模式禁用 Apple Events 查询和用户目录基线写入，临时报告在解析后清理。
- 在 OSXClam 安全扫描中接入 Machunt，筛选服务、启动项、运行进程、Hosts/DNS、内核扩展和系统扩展结果。
- 增加 `proc_listallpids` 与 `KERN_PROC_ALL` 连续三次清单差异检测，用于提示可能隐藏的进程。
- OSXHosts 更新成功后保存托管区块 SHA-256 指纹；扫描时单独检查该区块，避免忽略其中的篡改。
- 给扫描结果增加功能类别标识，区分信息项与需要复核的告警；在主控制台记录引擎启动、结果数和权限覆盖范围。
- Machunt 对托管 GitHub block 外的 Hosts 映射发出复核提示，OSXHosts 托管区块由指纹检查器独立校验。

## 验证

- 静态检查：`bash -n`、Xcode 项目文件 lint、`git diff --check`。
- 编译：OSXUtility Debug 构建。
- 未运行全量 Machunt 扫描、自动化测试或 GUI 实机检查；进程列表差异为启发式，系统级可见性受 macOS 权限和 SIP 限制。
