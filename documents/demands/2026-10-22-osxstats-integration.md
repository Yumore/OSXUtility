# OSXStats 系统统计与内存监控整合（2026-10-28）

## 需求

在左侧菜单增加 OSXStats 页面，集成 BeagleX 的内存和进程统计逻辑及 XStats 的系统监控能力，并保留 OSXUtility 当前菜单栏状态监控。

参考项目：[vegadrift007-arch/beaglex-mac](https://github.com/vegadrift007-arch/beaglex-mac)、[ysicing/XStats](https://github.com/ysicing/XStats)。仅迁移系统统计能力到 OSXStats 页面，不引入 XStats 独立应用。

## 功能范围

- 展示物理内存总量、已用与可用内存、活跃/固定/压缩内存、内存压力和交换速率。
- 展示 CPU、GPU、磁盘、网络、温度、风扇数据，以及按内存排序的前十个进程。
- 展示逐核 CPU 使用率、用户态/系统态占用、系统负载均值和热状态；页面打开期间绘制最近 CPU 使用趋势。
- 展示启动磁盘总量和可用空间；在支持的 Mac 上显示电池电量、充电状态、循环次数、电池健康度和预计时间。
- 展示 Mac 型号、处理器、macOS 版本、逻辑核心数和运行时间；进程排行可按 CPU 或内存切换。
- 提供用户主动触发的 `/usr/sbin/purge`，使用 OSXUtility 现有管理员授权流程。
- OSXStats 复用 `SystemMetricsMonitor` 的采样器；页面打开时临时启用完整采样，关闭后释放会话。现有菜单栏指标的偏好设置、布局和采样路径继续保留。
- 若菜单栏监控被关闭，打开 OSXStats 时仍会为页面启用采样。

## 变更补充（2026-10-28）

- 侧栏中的 `Launch Items` 更名为 `OSXLaunch`，并同步页面导航标题和页内标题。
- OSXStats 不再显示 `System Stats` 与 `Memory Monitor` 两个顶部页签。两组能力合并到同一滚动页面。
- 保留单一内存概览、单一进程列表、刷新和内存清理入口；将内存压力历史与智能结束进程建议并入系统统计内容区，避免重复展示内存卡片及进程列表。
