# 卸载后残留 MacPorts 缓存修复（2026-10-15）

## 问题

应用原来的卸载流程只执行 `port uninstall <portname>`，并清空应用内的搜索、分类和详情缓存。MacPorts 为已卸载端口保留的构建产物、下载文件、日志和归档文件并未被删除，因此磁盘空间不会随卸载释放。

## 原因

`invalidateCache()` 仅操作 `PortsManager` 的内存缓存，不能清理 `/opt/local/var/macports` 中由 MacPorts 管理的缓存文件。MacPorts 需要通过 `port clean --all <portname>` 清理对应端口的构建目录、下载文件、日志和临时归档。

## 修复方案

卸载命令成功后，在同一条具有管理员权限的 shell 命令中为每个已卸载端口执行 `port clean --all <portname>`。使用 `&&` 保证卸载失败时不会触发清理；清理步骤通过固定标记回传结果，避免将“卸载成功但缓存清理失败”误报成卸载失败。该实现只清理本次卸载端口的缓存，不会遍历全部未安装端口。

## 验证要点

1. 卸载端口后，控制台应显示 `Cleared cached files for uninstalled port(s)`。
2. 卸载命令失败时，不应执行缓存清理。
3. 缓存清理失败时，已成功卸载的端口仍会从已安装列表移除，界面会明确报告清理失败。
