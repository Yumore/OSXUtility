# 模块复核验证记录（2026-12-20）

源码基线 `c5b17ddd3`，主机 `x86_64-apple-darwin`，Cargo 1.99.0，rustc 1.99.1。对应[问题与验收清单](../bugfixes/2026-12-20-module-risk-review.md)。

## 静态核对

- `cargo metadata --no-deps --format-version 1 --offline --locked` 成功。按成员目录核对 18 包、766 个受 Git 跟踪的 Rust 文件，统一端 features 下有 15 个一级目录。
- 从 `enum Page` 提取变体并按 cfg 筛选，对照 macOS 分组导航、其他目标侧栏与中央 match。36 个变体，macOS 20、Linux 20、Windows 35，未见缺少导航引用或渲染分支。此处是源码名称比对，未运行窗口。
- 对照各成员 Rust 文件的字面量 include 和 path 引用，缺件与下方 12 处编译错误一致。另查 macOS/Linux 打包器内按路径复制的文件，两者依赖的旧图标目录均已删除。
- 检索 AndroidRecipeRunner、run_read_only_route、apply_single_ui_toggle、start_fixed_activity、navigate_to_page，仅在 integration 的实现文件和导出中命中。未用模拟设备或 ADB 验证执行路径。

## 离线检查与测试

按顺序运行，以下为命令及结果摘要。

```sh
cargo check --locked --offline -p app-unified -j 4 --message-format short
cargo test --locked --offline -p app-core --lib -j 4 --quiet
cargo check --locked --offline -j 4 -p app-platform-posix -p app-integration \
  -p app-agent -p app-material -p finder-uninstall-extension -p app-license-collector \
  -p app-macos-packager -p app-linux-packager -p app-macos-iso-packager \
  -p app-htcondor-installer -p app-fast-ntfs -p build-orchestrator --message-format short
```

| 检查 | 结果 |
| --- | --- |
| app-unified | 退出 101，12 处文件不存在。language.rs 9610–9664 引入 en、it、es、fr、de、pt、ja、ko、zh-Hans、zh-Hant 的 Localizable.strings，about_panel.rs 第 6 行和 application_tray.rs 第 128 行分别引入 128px、32px 图标。修复后仍需重跑以排查后续错误。 |
| app-core 库测试 | 退出 0，451 通过，0 失败，0 忽略。未执行独立集成测试目标。 |
| 12 个指定包 | 退出 0。app-integration 报 3 条未使用代码警告，涉及 android_device_session.rs 第 295 行及 android_page_identity.rs 第 51、170 行的恢复辅助函数。调用这些函数的配方运行器受 Windows 编译条件限制。 |

未启动产品、执行系统维护、访问实际更新源、生成发行包或接入 Android 设备。主机检查只覆盖本机目标的条件分支，例如 app-fast-ntfs 在本机未验证 Windows MFT 实现。

## 修复跟踪（2026-12-20）

以上为修复前基线。以下按问题编号记录增量。

- **R1**　macOS 离线 cargo check 覆盖 app-unified 和两个打包器，退出 0。iconutil 成功从新目录生成 ICNS，未修改原始 PNG。

- **R2**　cleanad_confirmation_binds_device_versions_and_artifact 通过，覆盖相同计划、换设备、已装版本变化、目标变化、同版本摘要变化。静态核对安装只在校验之后执行。未连接 ADB。

- **R3**　switching_channel_detaches_old_request_and_invalidates_status 通过。模拟 Nightly 切至 Stable 后旧响应无法送达。未请求实际更新源或执行替换。

- **R4**　主程序、Finder 和打包工具在 x86_64 macOS 完成离线 dev 构建。补齐 Cargo 缓存后实际采集 Intel 578、ARM 573 项，均含 rpi-cli、lz4_flex 及 objc2-finder-sync，各有 72 项缺少可采集文本。严格模式拒绝发布，预览模式生成 .app，三份 plist 与 codesign --verify --deep --strict 通过，图标及 Machunt 许可已入包。未做公证或 ARM 运行。

- **R5**　内嵌目录测试逐份预览 38 份配方，核对步骤数量且可执行步骤为零。没有向设备写入，未运行 Windows CLI。

- **R6**　两队列各 101 条并模拟跨页重复，去重后 202 个任务。新增即完成和失败各提示一次，首次历史和重复快照不重播。下载模块测试通过。

- **R7**　用 sleep、超量输出、模拟耗时事务和 5,000 轮活动事件验证超时、后台继续、取消、完成及失败。修正 ProcessRunner 测试对 Windows COMSPEC 的依赖。未实测图形帧耗时或 Linux 提权。

- **R8**　用目录占据预期文件路径模拟写入失败，验证 Beta 通道等值保留，解除阻塞后重试并反序列化比对成功。未模拟真实磁盘耗尽或 Windows 注册表导入。

- **R9**　编排器单测覆盖默认、绝对路径覆盖、拒绝相对路径。检查脚本、编排器、CLI 环境传递和 bash -n scripts/build-release.sh。本机没有 Windows 执行环境，未生成 EXE 或发行清单。

- **R10**　静态比对 36 个变体的平台条件、侧栏顺序、13 个进入回调、离页分支和中央渲染。macOS 20 个入口逐一唯一，模拟更新源断开、成功和延迟并存及清空旧报告均通过。10 包合计 536 项通过。重新链接主程序、扩展及打包工具，复测严格拦截和预览包签名通过。
