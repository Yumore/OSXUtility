# 2026-11-04 主程序本地构建记录

## 构建方式

- 执行 `scripts/BuildDefenderExe.ps1 -MainOnly`，由项目本地 Rust/MinGW 工具链构建 `app-ui` 与 `app-cli` release 二进制，复制到仓库根目录并更新 `Sha256Sums.txt`。
- 没有运行完整维护引擎构建，没有生成或修改发行 ZIP，也没有发布版本。

## 构建结果

- `AntiDefender.exe`：21,173,248 字节；SHA-256 `ABEC30C3AF8E5FB49C75C5266CDC978D206338DEC827134A4F265496CB0E85BD`。
- `antidefender-cli.exe`：6,216,192 字节；SHA-256 `03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。
- 两个文件的实际 SHA-256 均与根目录 `Sha256Sums.txt` 对应条目一致。
- `releases/` 中仍只有原有 `AntiDefender-1.0.6beta.zip`（2026-10-29）；本次未创建新的发布包。

## 构建中发现并修复

第一次编译因 `app.rs` 调用了不存在的 `KuduRegistryCleanerPanel::reset_expansion_entry()` 而失败。已在该面板增加方法，将六个卡片展开状态恢复到构造器默认值；这只改变面板展开状态，不启动扫描或系统操作。再次构建成功。

## 验证边界

- Cargo release 编译成功；成功构建仍有既有警告，包括 app-integration 的两个未使用函数和 app-ui 的 25 条未使用/兼容性警告。
- 未运行测试，未启动 GUI，未执行系统功能或网络请求；编译成功不代表 UI 运行和功能行为已验证。

## 天蓝主题布局后的重新构建（2026-10-30）

- 按用户要求再次执行 `scripts/BuildDefenderExe.ps1 -MainOnly`。第一次编译发现 `app.rs` 性能监控页两个响应式字段行闭包未闭合；补上闭包后重新构建。
- release 编译成功，用时约 6 分 37 秒。根目录 `AntiDefender.exe` 为 21,320,704 字节，SHA-256：`010AC852F40F4DFC2F103B99CB365984E9998C97DA610FA49B0CFB2B08DBD577`。
- 根目录 `antidefender-cli.exe` 为 6,216,192 字节，SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。两个根目录文件的哈希均与 release 构建目录产物一致，也与 `Sha256Sums.txt` 对应条目一致。
- 当前 app-integration 报告 2 条未使用函数警告，app-ui 报告 26 条未使用/兼容性警告；未将警告当作构建失败处理。
- `releases/` 仍只有原有 `AntiDefender-1.0.6beta.zip` 与其 SHA-256 文件，时间为 2026-10-29；未生成新压缩包或发布包。
- 未运行测试或启动 GUI；窗口视觉效果与运行时行为仍未验证。

## 1.0.6beta 主程序构建（2026-11-02）

- 执行 `scripts/BuildDefenderExe.ps1 -MainOnly`，Rust release 构建成功，用时约 4 分 46 秒；版本仍为 `1.0.6beta`。
- `AntiDefender.exe`：21,340,160 字节；SHA-256：`8928502949BEA8410A30D3F7FF07306E7F6744698868F011F876106247FB1E04`。
- `antidefender-cli.exe`：6,216,192 字节；SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。
- 根目录两个 EXE 的 SHA-256 均与 `outputs/cargo-target/x86_64-pc-windows-gnu/release/` 对应产物及 `Sha256Sums.txt` 条目一致。
- 构建成功但有警告：app-integration 有 2 条未使用函数警告，app-ui 有 31 条警告，其中包含未使用代码和未来兼容性提示；未作为构建失败处理。
- `releases/AntiDefender-1.0.6beta.zip` 及其 `.sha256` 仍为 2026-10-29 的原文件；本次未生成发布包，也未发版。
- 未运行测试或启动 GUI；本次结果仅证明 MainOnly release 构建成功及产物哈希一致，不代表运行时界面或功能已验证。

## 天蓝主题全页面统一后的 MainOnly 构建（2026-11-03）

- 按用户继续全量推进要求执行 `scripts/BuildDefenderExe.ps1 -MainOnly`，Rust release 构建成功，用时约 9 分 16 秒；没有生成发布 ZIP 或发布包。
- 根目录 `AntiDefender.exe`：21,419,008 字节；SHA-256：`DEDFFF1A44280D1B096EB6535EBBFA243271FE2A37B0EE1BD49B008B6DF8EFEF`。
- 根目录 `antidefender-cli.exe`：6,216,192 字节；SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。两个文件当前哈希均与 `Sha256Sums.txt` 条目一致。
- 构建成功但仍有警告：`app-integration` 有 2 条未使用函数警告，`app-ui` 有 13 条未使用代码、字段、方法、变体及可变性相关警告。
- 未运行测试或启动 GUI。实际窗口布局尚未目测验收；computer-use 技能禁止自动化反恶意软件应用，因此未通过 UI 自动化启动或操作 AntiDefender。构建和哈希核对不代表运行时视觉或业务行为已验证。

## 功能区与字体设置调整后的 MainOnly 构建（2026-11-03）

- 最终执行 `scripts/BuildDefenderExe.ps1 -MainOnly`，Rust release 构建成功，用时约 7 分 14 秒；未生成发布 ZIP 或发布包。
- `AntiDefender.exe`：21,467,648 字节；SHA-256：`D889058CD52FE724860FD0B7E1D5F40FAF33657F5F5CD8018872EFCF1B41E351`。
- `antidefender-cli.exe`：6,216,192 字节；SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。两项根目录文件当前 SHA-256 均与 `Sha256Sums.txt` 匹配。
- 编译成功但有警告：`app-integration` 2 条未使用函数警告，`app-ui` 13 条未使用代码/字段/方法/变体及可变性相关警告。
- 未运行测试或启动 GUI。实际字体和布局仍需人工目测；computer-use 技能禁止自动化反恶意软件应用，因此没有通过 UI 自动化操作 AntiDefender。本构建证明编译和哈希一致，不证明运行时显示效果。

## UX 首批调整后的 MainOnly 构建（2026-11-04）

- 执行 `scripts/BuildDefenderExe.ps1 -MainOnly`。首次编译发现 `CCleanerSpaceUsagePanel` 停止操作引用了不存在的 `log_messages` 字段；改为把取消请求状态写入任务中心进度消息后，release 构建成功，用时约 4 分 45 秒。
- 根目录 `AntiDefender.exe`：21,450,752 字节；SHA-256：`EF2AF879FED1F439B55A33611FF7F0F1BB7EA06F8005B93C6E3E06D51EB6A6C3`。
- 根目录 `antidefender-cli.exe`：6,216,192 字节；SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。两项根目录文件哈希均与 Cargo release 产物和 `Sha256Sums.txt` 对应条目一致。
- 构建成功但仍有警告：`app-integration` 2 条未使用函数警告，`app-ui` 20 条警告，包含未使用代码和浮点类型兼容性提示。
- `releases/` 中的 `AntiDefender-1.0.6beta.zip` 及其 `.sha256` 时间戳未改变；本次未生成发布 ZIP，也未发版。
- 未运行测试或启动 GUI。此结果仅证明 Release 编译和文件哈希一致，不代表运行时 UI 已验证。

## 阶段 45 分类工作台后的 MainOnly 构建（2026-11-04）

- 最终执行 `scripts/BuildDefenderExe.ps1 -MainOnly` 成功，release 编译用时 10 分 58 秒；构建脚本将 GUI、CLI 复制到根目录并更新 `Sha256Sums.txt`。
- `AntiDefender.exe`：21,446,144 字节；SHA-256：`7788E578FC28EBE1577502D2EC2A16EEB14ACC3CF0445E635034631B8DCCAEBE`。
- `antidefender-cli.exe`：6,216,192 字节；SHA-256：`03AB52A1E2000816B43A18FD4B8B71B0D8CFEB10883BE9958B92F96F69C6BF5E`。构建后两项根目录哈希均与清单对应条目一致；清理前也与 Cargo release 产物一致。
- 编译成功但仍有警告：`app-integration` 2 条、`app-ui` 15 条未使用代码/兼容性警告。阶段 45 新增卡片模块的浮点兼容警告和 `app.rs` 未使用导入已修正。
- 构建过程中一次后续重编译曾因错误移除 `RichText` 局部导入而失败；恢复 Win11 面板所需导入、仅精简 `render_activity` 导入后，最终 release 构建成功。
- 未运行测试或启动 GUI；未制作 ZIP、未发布。构建只证明 Release 编译成功，不证明实际运行或视觉效果。
