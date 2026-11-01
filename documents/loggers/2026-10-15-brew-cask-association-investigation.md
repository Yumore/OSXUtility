# 2026-10-15 /Applications 应用更新实现日志

## 调查

- 查阅 MacPorts `port-contents`、`port-provides`、`port-outdated` 本机帮助。
- 验证本机 MacPorts 管理的 `pinentry-mac.app`、`IDLE.app` 与非 MacPorts 管理的 `ChatGPT.app` 的归属输出。
- 确认 MacPorts 默认应用目录为 `/Applications/MacPorts`。

## 变更

- 新增应用模型与后台扫描服务。
- MacPorts 归属查询按 100 个应用文件分批执行。
- 新增 Applications 页面与侧边栏入口，提供筛选、详情、单个及批量升级。
- 现有 port 刷新流程同时刷新应用关联；功能说明保存在 `document/bugfixes/`。

## 验证结果

- Debug 构建通过，扫描服务并发标注警告已修正。
- `ApplicationCatalogSmoke` 模拟目录测试通过；本机扫描到 50 个应用，其中 2 个受 MacPorts 管理。
- 未签名 Release 构建通过，生成 `build/Release/MacPortsUtility.app`。
- 未进行真实软件升级，避免改变当前系统安装状态。
