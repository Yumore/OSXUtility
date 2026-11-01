# Beaglex 与 Rootkit 安全扫描集成（2026-10-23）

## 需求

在 OSXUtility 左侧菜单新增 Beaglex 入口，集成 BeagleX 的本地安全扫描能力。

参考项目：[vegadrift007-arch/beaglex-mac](https://github.com/vegadrift007-arch/beaglex-mac)。BeagleX 使用 GPL-3.0。OSXUtility 中按其公开功能范围实现独立扫描页面，没有复制其源文件或特征库。

## 功能范围

- 使用现有 ClamAV 服务扫描用户及系统常见启动项目录和 `/tmp`；未安装 ClamAV 或缺少病毒库时显示引导信息。
- 检查 LaunchAgents 和 LaunchDaemons 的可执行文件路径、代码签名。
- 检查有已建立 TCP 连接的未签名用户进程。
- 在系统允许访问 TCC 数据库时，检查未签名且拥有多个敏感权限的应用。
- 结果可在 Finder 中定位；扫描不自动移动或删除文件。
- Beaglex 页面不依赖 MacPorts 已安装状态，结果和 ClamAV 执行日志写入主控制台。

## Rootkit 检测扩展

- 将 MIT 许可的 Machunt v2.0.0 只读 macOS 审计脚本打包进应用，扫描可疑服务、登录/后台启动项、运行进程、Hosts/DNS 配置以及内核和系统扩展。
- 比较 `proc_listallpids` 与 `KERN_PROC_ALL` 的进程清单，连续三次发现相同 PID 不一致时显示隐藏进程启发式告警。
- 检查 OSXHosts 管理区块完整性；Hosts 更新成功后保存区块指纹，扫描发现区块被改写或标记不完整时提示复核。
- 将新增检测结果按隐藏进程、服务、启动项、Hosts/DNS、驱动分类显示在 OSXClam 安全扫描结果中，并写入控制台日志。
- 嵌入运行不触发 Apple Events 权限弹窗、不保存 Machunt 基线或报告；结果解析后删除临时目录，不请求提权。OSXHosts 仅在成功更新映射后保存自身区块指纹。
- 未以管理员身份运行时显示系统级服务和扩展检查范围可能受限。所有结果均是复核信号，不等于确认感染。

未授予 Full Disk Access 时，TCC 权限检查会显示不可用提示。未签名项目、进程清单差异、Hosts 自定义映射和第三方扩展只作为人工复核信号，不代表恶意软件。
