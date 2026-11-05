# macOS 开源功能接入范围（2026-11-05）

## 目标

核对并完善 OSXUtility 中五类 macOS 功能的 GitHub 开源项目接入：杀毒、清理、压缩、解压缩和 App Store。继续使用当前侧栏与业务流程，不为每个上游项目另建入口。

## 现有模块映射

| 功能 | 继续沿用的入口与实现 | 开源项目及边界 |
| --- | --- | --- |
| 杀毒 | OSXClam 的 ClamAV 扫描和 TwinClams 社区规则；BeagleX 的 Machunt 威胁狩猎结果 | ClamAV CLI 由用户通过 Homebrew/MacPorts 单独安装；Machunt 与 TwinClams 的来源、修订及许可证记入第三方声明 |
| 清理 | OSXClear 合并本机缓存规则与 Mole dry-run 预览，用户逐项审阅后移入废纸篓 | 缺少 Mole 时，从官方固定版本安装独立 CLI；不调用 Mole 的删除命令，不把 Mole 源码打包进应用 |
| 压缩 | OSXUnzip 的现有页面创建 ZIP/TAR.GZ | 复用已锁定 MIT 版 MacZipCore；归档在后台创建并校验结果，输出使用唯一文件名 |
| 解压缩 | OSXUnzip 的现有解压流程 | 复用 MacZipCore、LiteZipCore；扩展格式调用用户已有的 7zz/7z，不捆绑受限的 iLab-zip 应用或二进制 |
| 应用商店 | Applications 中的现有 App Store 软件发现、安装、升级和卸载 | 使用用户安装的 mas CLI，应用元数据仍来自 Apple iTunes Search API；不新增独立商店入口 |

## 交互及安全边界

- 不增加侧栏、顶层导航或重复的同类业务入口；将归档创建放入现有 OSXUnzip 工作区。
- 清理和安全检查保持预览/扫描优先，破坏性清理由用户确认；Mole 的自动安装只发生在用户主动启动扫描时。
- 压缩任务不覆盖已有归档，也不把输出写进待压缩目录；TAR.GZ 限定为同一父目录的输入和输出，避免上游 `tar` 引擎对工作目录和相对路径的假设造成失败。
- 许可证、上游地址、固定版本或外部运行时版本边界统一记录在根目录 `ThirdPartyNotices.md`，已有上游许可文本继续随工程保留。

## 相关模块文档

- [OSXClam 与 Machunt 接入](2026-10-22-beaglex-security-integration.md)
- [OSXClear 清理工作区](2026-10-23-osxclear-unified-cleanup.md)
- [OSXUnzip 压缩包工作区](2026-11-05-osxunzip-archive-workspace.md)
- [Applications 与混合软件来源](2026-10-23-mixed-application-sources.md)
