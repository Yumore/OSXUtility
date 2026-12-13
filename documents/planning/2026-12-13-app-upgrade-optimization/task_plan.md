# Task Plan: 全平台应用升级逻辑优化

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

State the intended end result in one clear sentence.

梳理并优化 macOS、Windows、Linux 桌面软件升级流程，补齐主工程通过 ADB 更新已安装的官方 Android CleanAD 的完整可确认流程，并用工程文档记录实现边界。

## Next Step

Record the single action that should happen next. Update it whenever the active phase or immediate action changes.

仅暂存本任务源码和文档，确认暂存区排除已有用户改动后创建本地提交。

## Current Phase

Name the phase currently being worked on.

Phase 5

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Understand user intent
- [x] Identify constraints and requirements
- [x] Document findings in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Map all current upgrade flows and their ownership
- [x] Decide shared orchestration boundaries versus platform behavior
- [x] Confirm Android upgrade source/install/rollback semantics
- **Status:** complete

### Phase 3: Implementation

- [x] Optimize existing upgrade flows without changing unrelated installs
- [x] Connect official Android CleanAD manifest, installed-package preflight, APK verification/download and install UI
- [x] Update project documentation for behavior and limitations
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Review every desktop and Android upgrade path changed
- [x] Run only task-appropriate validation permitted by project instructions (format only; no build or tests)
- [x] Check staged changes exclude pre-existing user modifications
- **Status:** complete

### Phase 5: Delivery

- [x] Independently review implementation and upgrade safety boundaries
- [x] Commit only this task's changes locally
- [x] Report validation levels and remaining platform/device gaps
- **Status:** complete

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. “Android 应用升级”范围已确认：仅升级明确选中的 ADB 设备上已安装的官方 Android CleanAD；不支持任意本地 APK 或商店目录。
2. “优化所有应用升级逻辑”覆盖哪些域？盘点所有 `update/upgrade` 入口，包括产品自更新、应用商店/包管理器、应用内更新及 Android 设备 app 更新，分开列明各自 owner。

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| 先盘点再定实现边界 | 仓库已有多个独立升级渠道，不能仅统一按钮或状态标签 |
| 保留具体包管理器与签名 updater 的职责 | 安装来源、提权、签名和原子替换语义不同，应统一编排与结果模型而非抹平底层规则 |
| macOS 应用页保留分来源检查，并新增一次检查所有可用来源的入口 | Sparkle、Homebrew Cask、App Store 的安装方式、确认和失败语义不同；汇总触发检查即可减少操作而不混淆执行器 |
| Android 主工程只升级官方 CleanAD，绑定包名 `com.ahuamiao.adcleaner` 和官方固定清单 | 该应用已有自更新机制与完整发行清单；不应把主工程设备管理器扩展成无来源边界的通用侧载工具 |
| Android 安装前确认设备已装该包；用 `adb install -r` 执行并保留数据和设备签名检查 | 防止意外安装新应用或清除数据；Android 官方说明 `-r` 为重装已有应用并保留数据，ADB 以 `-s` 指定设备 |
| 不修改 `runtimes/android-cleanad` 子模块 | 当前工作区的 gitlink 有既有用户改动，且该模块已包含 Android 应用内更新；主工程只补齐设备端升级流程 |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Web open could not fetch the official manifest endpoint directly. | 1 | Cross-checked schema and source construction against the checked-out official updater and generator; retained fail-closed validation for manifest, asset, URL, size, digest, APK package and version. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
