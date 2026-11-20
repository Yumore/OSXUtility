# YARA-X 活动规则库计数校正

## 日期

2026-11-20

## 问题

本机 macOS release 打包在校验 YARA-X 活动规则库时失败，报告 `YARA-X 编译规则数与活动清单不匹配`。

## 原因与修复

当前活动版本 `e0a0be54aa1e11ccfd6854e4f19e9476f328fd84-1.22.1` 的序列化规则库 SHA-256 与清单一致，YARA-X 版本也与运行时一致；但清单的 `RuleCount` 为 310。使用锁定的 YARA-X 1.22.1 引擎反序列化同一规则库并读取 `Rules::iter().len()` 得到 1,240。将清单计数修正为 1,240，不改动规则库内容、来源、许可证或摘要。

## 验证范围

- macOS 主程序 `app-unified` 与 Finder extension 的 x86_64 release 编译通过。
- YARA-X 1.22.1 直接反序列化活动 `.yarc` 后得到 1,240 条规则；活动清单所列 `.yarc` SHA-256 匹配。
- 打包器成功生成 `dist/OSXUtility-Unified-Local-x86_64.app`；主程序、Finder extension 和菜单栏 helper 均为 x86_64，三个 `Info.plist` 校验通过，`codesign --verify --deep --strict` 通过。
- 该 bundle 为 ad-hoc 签名；打包器发现 72 个 Cargo 依赖缺本地许可证文件，并将产物标为仅本机预览、不可分发。publisher 签名与公证未执行。
- 本次没有安装或启动 app，也没有做 UI、设备或运行时验证。
