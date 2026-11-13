# Google USB 驱动预检与签名安装面板迁移记录（2026-11-14）

## 改动

- 在 Windows 统一 Android USB 面板中，为选中的 Google VID `18D1` 设备提供固定 Google USB 驱动包下载与预检按钮。
- 复用既有 `WindowsAndroidUsbDriverInstaller::download_google_official_package`：先复扫确认同一 PnP 实例及硬件 ID，再将固定 HTTPS 包下载到本地隔离目录，检查 ZIP/内容，并核验 Google CAT 签名者；不调用 PnPUtil、不安装驱动、不写系统。
- 复扫、下载与解压步骤接收取消令牌；页面离开会取消并以代次丢弃旧结果。只有设备选择仍匹配时才保留预检 INF 路径；路径只在当前页内存中供后续安装使用，不显示或写入 Automation 历史。
- 预检成功明确标注“尚未安装”。签名 INF 安装按钮只接收这个预检产生的路径；每次安装都要求显式勾选确认。后台通过既有安装器复核管理员权限、同一 PnP 设备、VID/HWID、INF 目录边界、CAT 签名者与文件哈希，然后执行 PnPUtil 并复查设备状态。
- 安装进行时禁用设备选择及其他 Android 设备操作，提供取消；完成、取消或后台意外结束后只展示通用状态，不显示路径、实例 ID、硬件 ID 或原始系统工具输出。取消和未确认成功均提示系统可能已有部分变化并要求重新扫描。
- 仅 Google 有已核实的签名者白名单，其他厂商仍拒绝安装；统一页不开放任意 INF 文件路径。旧 `app-ui` 入口保留。
- 新增简体中文、繁体中文、英语的范围、进度、成功、失败、取消和显式确认提示。

## 验证

- 定向 `rustfmt --check`、`git diff --check`、USB 面板 43 个引用键三语审计及锁定离线 macOS `cargo check --jobs 6 -p app-unified` 通过；既有 Android recovery helper dead-code 警告与 `block 0.1.6` future-incompatibility 提示仍在。
- 未运行测试、GUI、实际网络下载、Windows 目标编译、CAT 校验或驱动安装。

## 限制

- 本机没有 Windows Rust 目标；Windows USB 预检、安装路由和 CAT 验证未编译或运行。
- 本轮未运行 PnPUtil；确认后的签名 INF 安装及结果复扫逻辑已接入，但需在 Windows 上验证实际行为。
