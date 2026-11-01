# 2026-10-20 MacPorts 应用目录调整与 rev-upgrade 告警修复

## 问题与根因

执行 `port upgrade outdated` 后，MacPorts 的自动链接扫描对以下两个注册文件输出 `Error parsing file`：

- `/Applications/MacPorts/pinentry-mac.app/Contents/MacOS/pinentry-mac`
- `/Applications/MacPorts/Python 3.14/Python Launcher.app/Contents/MacOS/Python Launcher`

本机 MacPorts 2.12.7 的 `applications_dir` 配置为 `/Applications/MacPorts`。`port contents pinentry-mac` 和 `port contents python314` 仍将上述路径列为已安装文件，但升级前这两个可执行文件及 `/Applications/MacPorts` 目录均不存在。两个 port 在注册表中仍处于 active 状态，因此 `rev-upgrade` 扫描到文件记录时无法打开文件。MacPorts 手册说明 `rev-upgrade` 会在安装或升级后自动扫描已安装的二进制文件。

## 修复

以管理员权限执行：

```sh
port upgrade --force pinentry-mac python314
```

强制升级恢复了两个 port 注册的应用文件。MacPorts 将强制升级扩展到依赖树，本次共处理 42 个 port，范围超过两个直接目标。

## 应用目录调整

按用户要求，将 `/opt/local/etc/macports/macports.conf` 中的 `applications_dir` 改为 `/Applications`，并备份原文件到 `/opt/local/etc/macports/macports.conf.codex-2026-10-20.bak`。MacPorts 配置项控制 ports 安装应用包的根目录。

应用包尚未迁移：当前 `pinentry-mac.app` 与 Python 3.14 应用仍在 `/Applications/MacPorts`。MacPorts 源码重建需要管理员权限；当前授权调用未启动 port 进程，因此已停止。完成授权后运行：

```sh
sudo /opt/local/bin/port -s -n upgrade --force pinentry-mac python314
```

`-s` 让这两个 port 从源码按新的 `applications_dir` 生成文件；`-n` 限定只处理目标 port，不强制重装整个依赖树。pinentry 目标为 `/Applications/pinentry-mac.app`；python314 的 Portfile 会保留其版本子目录，目标为 `/Applications/Python 3.14/`。

## 验证

- 两个可执行文件现已存在，权限均为 `root:admin`、可执行。
- `pinentry-mac @1.3.1.1_0` 与 `python314 @3.14.8_0+lto+optimizations` 仍为 active。
- 随后再次执行 `port upgrade outdated`，命令退出码为 0；扫描输出为 `No broken files found` 和 `No broken ports found`，未再出现 `Error parsing file` 告警。
- 当前 `port outdated` 仍显示 `nmap @7.991_0 < 7.992_0`；`port installed nmap` 显示 7.991 仍 active、7.992 已安装但未 active。这是独立状态，不影响上述链接扫描告警已消失的结论。
- MacPorts 官方配置将 `applications_dir` 定义为 ports 应用的安装目录；本次设置已生效，但应用包迁移需在管理员授权后完成。

## 参考

- [MacPorts port-rev-upgrade 手册](https://man.macports.org/port-rev-upgrade.1.html)
- [MacPorts port-upgrade 手册](https://man.macports.org/port-upgrade.1.html)
