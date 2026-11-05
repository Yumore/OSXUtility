# OSXUnzip 压缩包工作区需求（2026-11-05）

## 目标

- 沿用现有 **OSXUnzip** 工作区，不增加新的侧栏或顶层入口。
- 可从界面选择压缩包，也可通过 Finder 双击已关联的归档文件进入解压流程。
- 将文件解压到用户选择的父目录下新建的唯一子目录，避免默认覆盖已有文件。
- 在同一工作区中创建 ZIP 与 TAR.GZ 压缩包，选择多个文件或文件夹后生成不覆盖现有文件的归档。
- 声明常用归档 UTI，并允许用户通过 macOS 系统确认流程将 OSXUtility 设为默认打开工具。

## 引擎边界

- 使用 MacZipCore 处理 ZIP/JAR 和常见 TAR 压缩格式，并复用其冲突重命名与路径检查。
- 使用 LiteZipCore 的安全清单校验和格式路由处理扩展格式；7Z、RAR 等高级格式从 MacPorts 或 Homebrew 查找现有 `7zz`/`7z`，不在应用中捆绑外部可执行文件。
- Apple Archive (`.aar`) 由 LiteZipCore 使用系统 Apple Archive 支持处理，不要求 7zz。
- ZIP 和 TAR.GZ 创建复用 MacZipCore；TAR.GZ 使用系统 `tar`，因此输出位置和所有所选项目必须位于同一父目录。输出使用唯一文件名。
- MacZip 固定到 `f41d40b9dbfa86e4fd2ab25e4418a89ee49abb8f`，MIT；LiteZip 固定到 `ea3ad1242a6ab44e1099aca0520b84383dc3c4e8`，MIT。完整说明和许可文本放在 `ThirdPartyNotices.md` 与 OSXUnzip 随包许可文件中。
- `kadevin/ilab-zip` 当前仓库是完整 macOS 应用，未提供独立 Swift Package library。其使用的 7zz 是 LGPL-2.1 且带 unRAR 限制；本次不复制其源码或二进制，仅复用相同的 7zz 命令行兼容方式。参考 revision：`bbb3af4d1dfafc99d8e6ca256396ae6bd157b207`。

## 默认打开方式

- Info.plist 使用 `CFBundleDocumentTypes` 声明归档类型并设置 `LSHandlerRank=Owner`。
- 工作区提供“设为默认解压工具”操作，通过 `NSWorkspace.setDefaultApplication(at:toOpen:)` 请求系统将已支持格式关联到 OSXUtility。是否更改由 macOS 确认；用户此前选定的其他应用不会被静默替换。
- ISO 作为可选打开类型保留系统磁盘映像默认处理方式；DMG 不注册为解压格式。

## 安全与限制

- 每次解压使用一个新建输出目录。
- 创建归档时移除重复选择和已被所选父目录覆盖的嵌套路径；拒绝将输出写进待压缩的目录，避免把正在写入的归档再次纳入输入。归档过程在后台执行并显示进度，只有确认输出文件存在后才显示完成。
- LiteZipCore 默认限制总展开大小为 100 GB；MacZip ZIP/JAR 路径在写入前预检中央目录总展开大小，同样限制为 100 GB。
- 没有系统 7zz/7z 时，ZIP/JAR/TAR 常见路径仍可用；需要该引擎的类型应显示安装提示。
- 本次不捆绑 7zz、RARLAB 私有工具或 iLab-zip 的完整 UI、Finder Extension、XPC 服务、密码库及压缩功能。
