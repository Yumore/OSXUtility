# 2026-10-26 OSXMotrix 下载管理

## 目标

在左侧 OSXHosts 下方新增 OSXMotrix，参考 [MotrixMac](https://github.com/ShawnRn/MotrixMac) 的 aria2 引擎工作流，为 OSXUtility 提供本地下载任务管理。

## 接入范围

- 通过 aria2 JSON-RPC 添加 HTTP、HTTPS、FTP、BitTorrent magnet 和 `.torrent` 下载。
- 展示活动、等待、暂停、完成及失败任务的进度、速度、文件名和保存目录；支持暂停、继续、移除任务和打开保存目录。
- 每秒异步刷新任务列表，允许选择下载目录；保存下载会话以便应用重启后由 aria2 恢复。
- 使用 `Process` 启动本机 `aria2c`，仅监听 `127.0.0.1`，为 RPC 使用随机密钥。会话及配置存放在 `~/Library/Application Support/OSXUtility/OSXMotrix/`，RPC 配置文件权限为用户独占。
- 从 MacPorts/Homebrew 常用路径查找 `aria2c`；缺少时提示安装，可通过现有 MacPorts 安装流程安装。

## 边界

- 不复制 MotrixMac 源码或二进制；JSON-RPC 客户端由 OSXUtility 自行实现，不新增 Swift 第三方依赖。aria2 由用户通过系统包管理器独立安装，不随 OSXUtility 分发。
- 首版不包含 MotrixMac 的自动 tracker 更新、UPnP/NAT-PMP、浏览器扩展、peer 明细、全局限速设置和自动清理偏好。
- `.torrent` 文件最多读取 8 MiB；HTTP、HTTPS、FTP 和磁力链接直接交给 aria2 处理。
