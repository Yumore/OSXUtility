# 2026-10-15 /Applications 应用更新与 MacPorts 关联修复

## 问题与根因

原工程只展示已安装的 port，不扫描 `/Applications` 的应用包，因此用户无法看到应用与 MacPorts port 的归属关系，也无法从应用入口发起升级。

## 方案

1. 扫描 `/Applications` 及其子目录下的 `.app`，跳过应用包内部，读取名称与版本。
2. 使用 `port provides <app>/Contents/Info.plist` 查询本机 MacPorts 注册表，确定应用归属。符号链接先解析到实际应用路径。
   查询按每批最多 100 个路径执行，避免应用数量多时单次命令输出过大。
3. 使用既有 `port outdated` 结果判断归属 port 是否可升级。应用包版本只作为展示信息，不参与 MacPorts 更新判定。
4. 新增 Applications 页面，展示全部应用、MacPorts 归属、可更新筛选、单个更新及批量更新。升级复用既有 `port upgrade <portname>` 管理员授权流程。
5. 在安装、卸载和更新后的 port 刷新流程中同步刷新应用列表。

## 边界

MacPorts 默认将应用放在 `/Applications/MacPorts`，也允许配置其他应用目录。当前页面覆盖 `/Applications` 树；未由 MacPorts 注册的应用会显示，但不提供更新按钮，因为 `port upgrade` 无法升级其他安装方式创建的应用。扫描和升级过程不调用 Homebrew。

## 验证

- 本机 `port provides /Applications/MacPorts/pinentry-mac.app/Contents/Info.plist` 返回 `pinentry-mac`。
- 本机 `port provides /Applications/ChatGPT.app/Contents/Info.plist` 返回未由 MacPorts 提供。
- 模拟目录测试通过：识别两个归属 port、一个未归属应用，且不会扫描应用包内部的嵌套 `.app`。
- 本机扫描共找到 50 个应用，2 个归属 MacPorts。
- Debug 与未签名 Release 构建通过；尚未执行会修改本机软件的真实升级操作。
