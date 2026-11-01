# 2026-10-23 Applications 侧栏重组记录

## 修改内容

- 将 Search、Installed、Updates 从独立侧栏项移入可展开的 Applications 分组，并标明端口管理用途。
- 将应用库、应用更新和应用卸载器拆为侧栏子入口；原卸载器视图从 Applications 页内分段控件迁出。
- 将启动默认页设为 Applications；保留端口页面的 MacPorts 依赖提示和已有数量提示。
- 更新 README、端口空列表提示和页面标题。

## 验证与复核

- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' -derivedDataPath build/DerivedData CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 未运行测试。
- 独立复核范围：导航枚举及其穷尽 switch、侧栏分组与计数提示、路由目标、应用更新初始筛选、页面标题和 README 描述。

## 2026-10-23 一级侧栏入口与功能合并

### 修改

- 移除 Applications 可展开侧栏分组，改为单一一级入口。
- 在 Applications 工作区内用一排分段标签整合 App Library、App Updates、App Uninstaller、Port Search、Installed Ports 和 Port Updates。
- 其他工具继续作为一级侧栏入口；应用更新计数显示在 Applications 行，端口计数显示在工作区标签。
- 更新 README 和需求描述，记录扁平导航结构。

### 验证与复核

- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath build/DerivedData CONFIGURATION_BUILD_DIR=build/Debug CODE_SIGNING_ALLOWED=NO -jobs 6 build`。
- 未运行测试或原生界面交互验证。
- 独立复核范围：侧栏路由穷尽性、Applications 工作区六个标签路由、应用和端口计数展示、Xcode 工程文件注册、README 及需求记录。

## 2026-10-23 Applications 来源筛选与统一操作

### 修改

- 移除 Applications 工作区中的六段式入口，主界面使用单一应用列表。
- 将 Filter 改为 All、MacPorts、HomeBrew、App Store、Repo Store 五个来源。
- 空搜索显示本机应用并按来源归类；有关键词时混合搜索所选来源。All 并行查询 MacPorts、Homebrew Cask、App Store 与 GitHub Releases。
- 每行按本机或来源包状态显示 Install / Uninstall；Homebrew Cask 使用 brew 安装和卸载，App Store 与 GitHub Releases 打开相应商店或 Release 页面。
- 保留应用更新检查，在列表展示更新标记并于详情页提供更新操作。

### 验证与复核

- Debug 构建通过：`xcodebuild -quiet -project OSXUtility.xcodeproj -scheme OSXUtility -configuration Debug -destination 'platform=macOS' CODE_SIGNING_ALLOWED=NO build`。
- Xcode 工程文件通过 `plutil -lint`，改动通过 `git diff --check`；未运行测试或原生界面交互验证。
- 独立复核范围：来源筛选与空搜索归类、混合搜索去抖与取消、安装状态及操作路由、App Store / GitHub Release 链接、Homebrew 命令校验、Xcode 工程文件注册和既有更新入口。
