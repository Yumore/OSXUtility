# 2026-10-31 Applications 软件流程与卸载入口约定

## 需求

将侧栏改为一级功能入口，不使用可展开的二级菜单。Applications 是软件查找、安装、更新和卸载的真实工作区；OSXClear 不重复提供 App Uninstaller 入口或第二份应用清单。

## 实现约定

- Applications 是单一一级侧栏入口，也是启动页，使用现有来源筛选和软件行操作。
- 普通已安装应用的 Uninstall 会先重新发现应用及其已知用户 Library 残留，再打开审阅与确认流程；Finder 右键目标切换到同一工作区。
- MacPorts、Homebrew Cask 和 App Store 软件继续走各自已存在的来源卸载命令；Homebrew 包管理与最近卸载历史从 Applications 工具菜单打开。
- OSXClear 只提供 Cleaner、Storage 和 Leftover Scanner。
- MacPorts 未安装时，端口相关操作仍受 MacPorts 提示限制。

## 列表与详情交互调整

- 移除独立的 Check Updates 按钮，将检查更新与应用刷新合并到列表页的刷新按钮。
- 刷新时重新获取已安装应用并检查更新；存在搜索词时，也重新查询当前筛选来源并更新结果列表。
- 应用列表占用完整内容区域，不常驻显示右侧详情栏。
- 点击应用条目后，在相同内容区域显示该应用详情；详情页提供返回按钮以回到列表。
