# 清理与应用管理引擎模块接入（2026-10-27）

## 功能映射

| 参考项目能力 | OSXUtility 现有模块 | 本次接入方式 |
| --- | --- | --- |
| Adieu：应用卸载残留、后台项和开发缓存审阅 | Applications、OSXClear、Launch Items | 残留按 Bundle ID 关联并逐项审阅；开发缓存进入规则目录；后台项复用现有管理页 |
| MacAegis：浏览器缓存、应用卸载、孤儿容器、大文件与状态监控 | OSXClear、Applications、OSXStats | 浏览器缓存和容器元数据进入候选审阅；大文件和监控复用现有扫描器/采样器 |
| AIMacCleaner：规则化缓存、开发工具与依赖缓存、应用管理 | OSXClear、Applications | 按类别、规则来源和风险等级组织规则，补充可再下载的包缓存路径 |

## 引擎约束

- 每条清理规则具有稳定 ID、路径范围、功能类别、适配模块、风险级别和说明；合并 Cache 与 Mole 结果时保留来源与最高风险。
- 扫描仅遍历当前用户目录，跳过符号链接、应用包、系统路径和废纸篓。预览不删除；执行前复查文件仍是扫描时的普通文件且大小和修改时间未变，再移入废纸篓。
- 下载附件、聊天数据库、模型/SDK本体、配置、凭据和无法准确归属的目录不作为默认清理候选。需要重新下载依赖的目录标为“先审阅”。
- Applications 基于 Bundle ID 识别卸载残留，名称匹配只作展示用途；容器元数据产生的孤儿候选标为手动审阅，避免自动推断所有权。
- AI 分析不在本次默认路径内，不向远端发送本地路径、文件名或会话数据。
- AI Agent 会话、聊天记录、提示词和 dotfile 配置不作为清理候选；这类内容可能包含个人资料或凭据，沿用现有 Automation/应用页面时也不读取正文。
- 已有的大文件/重复项扫描、系统状态采样、应用源搜索和后台项目管理继续由 OSXClear、OSXStats、Applications、Launch Items 现有服务负责，本次不建立重复导航模块。

## 第三方代码与许可

- 这次只实现功能映射，不复制上述仓库源代码。
- Adieu 和 AIMacCleaner 仓库标注 MIT。MacAegis README 将扫描/清理核心描述为 GPL-3.0，并声明 Privacy Vault 不在公开源码中；但同一仓库的 LICENSE 标注 MIT。许可信息不一致，因此不复用其代码；Privacy Vault 也不属于可接入的公开模块。

## 验证范围

- 编译与静态检查结果在对应的实现日志中记录。
- 文件系统扫描覆盖真实设备权限和不同应用目录布局；功能需保留用户确认，且不把编译结果表述为删除行为验证。

## 上游功能参考

- [Adieu](https://github.com/lijunyu726/adieu)
- [MacAegis README](https://github.com/meowvia/MacAegis) 与 [LICENSE](https://github.com/meowvia/MacAegis/blob/main/LICENSE)
- [AIMacCleaner](https://github.com/AI-Scarlett/AIMacCleaner)
