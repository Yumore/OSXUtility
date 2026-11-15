# 2026-11-16 Applications 来源筛选、混合搜索与安装兼容

## 需求

Applications 使用单一列表和 Filter 选择来源：All、MacPorts、HomeBrew、App Store、Repo Store。软件源只作为筛选和搜索来源，不再单独占用左侧或二级入口。

- 搜索框为空时，显示本机命令行包管理器关联的应用和 `/Applications`、`~/Applications` 中已安装的应用。
- 搜索框有内容时，按所选来源查询后显示结果；All 并行混合查询 MacPorts、Homebrew Cask、App Store 和 Repo Store。
- 已安装且有可执行更新的结果显示 Uninstall 和 Upgrade；已安装但没有可用更新时只显示 Uninstall；未安装结果只显示 Install。
- App Store 搜索继续使用 iTunes Search API 获取商店元数据；安装、更新和卸载通过 `mas` 命令执行。免费应用用 `mas get`，已领取或已购买的应用用 `mas install`。Repo Store 安装操作从最新 GitHub Release 选择 macOS 安装包并自动下载、安装。
- 移除独立的 Check Updates 按钮；进入 Applications 时自动检查软件更新，15 分钟内的检查结果可复用，刷新按钮会重新扫描并检查更新。
- 更新检查发现新版本后，支持静默更新的来源在后台下载并安装，不阻塞列表交互；下载进度仅显示百分比。
- Sparkle 自动安装必须使用 HTTPS 下载，并验证应用内 EdDSA 公钥、归档签名、Bundle ID、版本和代码签名；只支持 ZIP 与 DMG 应用归档。成功后清理下载包和临时文件。
- Homebrew Cask 由 brew 后台升级，并在成功后删除该 Cask 对应的下载缓存；MacPorts 仅在钥匙串已有管理员凭据时后台升级，并清理该 port 的下载及构建文件。
- 不自动替换正在运行的应用或写入不可写目录；此类更新保留为待处理并记录原因。App Store 公共查询只提供版本信息，不自动安装。
- Install、Uninstall 与 Upgrade 的手动操作仍调用对应来源的本地包管理器或更新来源。
- Applications 内容固定为可拖动调整的左右两栏，初始宽度比例为 1:3；左栏显示列表，首次进入时右栏不展示应用详情。
- 点击列表项后在右栏打开详情页；详情页左上角提供返回按钮，标题右侧展示操作状态和对应操作按钮，下方展示大小、开发者、来源、简介、版本及可取得的其他信息。返回后清除当前选择并显示原列表。

## 实现约定

- MacPorts 应用通过本地 port registry 归属和 `port search` 查询识别。
- HomeBrew 通过 Homebrew Cask 公共目录查询和本地 Caskroom 安装状态识别。
- App Store 通过 iTunes Search API 查询，使用 ADAM ID 和价格判断 `mas` 的操作参数；安装状态通过应用收据和 Bundle ID 匹配。`mas` 命令从 Homebrew、MacPorts 或用户 PATH 的标准位置发现，安装/更新/卸载复用应用的管理员授权流程，并在结束后刷新应用及更新状态。缺少 `mas` 时提示使用 `brew install mas` 或 `sudo port install mas`。
- App Store storefront 支持美国、中国大陆、台湾、日本、英国、加拿大和澳大利亚；偏好默认美国并持久化。macOS 首次迁移时兼容导入 `applicationUpdateStoreRegion`，目录搜索将所选地区传给 iTunes Search API 的 `country` 参数。
- Repo Store 使用 Komi Store 的 `/v1/search` 接口并指定 `platform=macos`，只展示带 macOS 安装包的仓库；安装时通过 GitHub Releases API 下载 macOS 资产。本机带 GitHub Sparkle feed 的应用也归入该来源。统一 Rust 实现位于 `runtimes/app-unified/src/features/packages/repo_store.rs`，界面接入 `packages_ui.rs`。
- Repo Store 安装根据下载资产判断 ZIP、TAR、DMG、PKG 或 MPKG：ZIP/TAR 解压后继续识别唯一的 `.app`、DMG 或 PKG/MPKG；`.app` 安装到 `/Applications`，PKG/MPKG 通过 macOS `installer` 命令安装，DMG 只读挂载后再安装其中的 `.app` 或包。支持系统 `tar` 可读的 gzip、bzip2、xz、lzma 和 compress TAR 变体。安装成功后删除本次临时下载源文件及解压目录；清理失败要明确记录“安装已完成、源文件未清理”，并仍刷新已安装应用列表。安装流程失败时也尽力清理本次临时工作区。
- 未能归属具体来源的本机应用仍显示在 All 中。
- `mas` 操作在 IO 线程执行，界面显示现有忙碌状态；操作命令、输出、开始/完成/失败和耗时均记录到操作日志文件，并由控制台按现有每秒缓冲刷新。App Store 更新不纳入后台自动安装。
- `mas` 要求 App Store 已登录 Apple Account；命令行管理操作要求管理员权限，且需 Spotlight 正常索引应用。付费应用需先在该 Apple Account 下购买，应用内仅调用 `mas install` 安装已购应用，不发起购买。
- 搜索请求延迟触发并响应来源变化，避免每次键入都立即请求网络。
- HomeBrew 搜索覆盖 Homebrew Cask 公共目录，支持多词前缀匹配和相关度排序；使用缓存目录中的 SQLite FTS5 索引，网络请求失败时保留过期目录供离线搜索。
- 搜索目录包含完整 Cask 数据，不限于声明了 `.app` artifact 的条目；只有具有应用 Bundle 标识或文件名的 Cask 用于本机应用更新匹配。
- 安装优先调用本机现有 Homebrew；未检测到时，仅在用户点击 Install 后从 Homebrew `main` tarball 按需准备 Application Support 内的独立 Homebrew。
- 内置 Homebrew 下载、解压和命令输出在 IO 线程流式处理；下载百分比、操作开始/完成/失败写入应用日志，由控制台每秒合并刷新。
- 更新或卸载按已安装 Cask 所属 Caskroom 选择对应 brew，避免系统 Homebrew 与内置 Homebrew 之间交叉操作。损坏的内置目录若包含已安装 Cask，不自动删除或覆盖。
- 内置 Homebrew 使用 Cask API 模式和 Git 版本 shim，不需要用户先安装 Homebrew 或 Command Line Tools；依赖 Git 仓库下载的特殊 Cask 不保证可用，系统 Homebrew 可用于该类 Cask。
- Repo Store 自动解包不覆盖 7z、RAR 或任意外部自解压程序；此类归档需要明确可用的解压器或其自身安装流程，不能仅因扩展名将其作为普通 ZIP/TAR 执行。

## 2026-11-16 Rust 迁移状态

- Repo Store 搜索和 GitHub Release 安装现由统一 Rust Packages 提供；界面使用三语文案、展示资产与格式确认、下载/解压进度、取消和安装活动。管理员授权执行期间不提供误导性的取消操作。
- Release 下载有大小和请求时限；解压有展开体积上限，compress TAR 解码有输出上限，载荷枚举限制条目数与目录深度，外部系统命令设有超时。`.app` 安装到 `/Applications` 时不覆盖已有同名应用。PKG/MPKG 仍按用户确认执行系统安装程序。
- 原 Swift `ApplicationsSourceSearchService.swift` 和 `ApplicationPackageInstaller.swift` 已清理。其余 Applications 源实现及 Cleaner Plus Python 文件仍按功能缺口单独迁移，不由本条状态推断为整体完成。
