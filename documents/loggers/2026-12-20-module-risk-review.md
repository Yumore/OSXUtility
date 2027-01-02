# 模块复核验证记录（2027-01-02）

## R14–R16 修复复核（2027-01-02）

### R14

在临时 HOME 和 TMPDIR 下执行 `cargo test --offline --locked -j 6 -p app-unified --bin osxutility-unified hosts::`，Intel macOS 10 项通过。子进程专用 sandbox 验证空白、非法行、残缺标记阻止覆盖，原件及指纹不变，手动原件可归档，正常更新和反向恢复逐字节一致。Windows 编码用例由原生任务执行。

### R15

Intel macOS 使用与 R14 相同的测试目标，追加 `-- archives:: hosts:: --test-threads=1`，合计 17 项通过。覆盖等长改写、替换归档、压缩读取时内容变化、文件与目录竞争、短写、取消和正常往返。短写用有限容量的内存写入器模拟，未填满真实磁盘。

### R16 与五平台接入

本机隔离执行统一端 hosts::、archives::、shutdown:: 共 20 项通过。通过通道控制模拟任务在备份前、替换前、回执前暂停，核对拒绝新任务、取消、超时、异常、重启提示只消费一次和不重放。真实 Hosts 业务层在子进程隔离目标验证摘要匹配和差异。未强杀真实系统进程。

复用本文件下方 10 包离线命令，559 项通过，Python 打包校验 10 项通过。actionlint 1.7.12 与 git diff --check 通过。五个原生任务在打包后按名称检查隔离回归结果，Windows 额外检查调度器的暂停结算和中断防重放。日志随 verification/isolated-regressions.log 上传，保留随包原生交互验证。实际运行状态请按 GitHub Actions 的提交号核实。

## 2027-01-02 全工程复核

本次查验的源码提交为 `df7ccf6c841acda7dc335ba2a0f46bffb6375a98`，本机为 x86_64-apple-darwin，rustc 1.99.1，Cargo 1.99.0。对应[业务地图](../demands/2026-12-13-工程业务逻辑总览.md)与[当前问题及验收条件](../bugfixes/2026-12-20-module-risk-review.md)。下方另有历史记录，文件数、测试数以各次基线为准。

### 成员与证据范围

通过 `cargo metadata --offline --locked --no-deps --format-version 1` 确定成员。按成员所在目录统计 `git ls-files` 跟踪的 .rs，包含测试和构建脚本，合计 779 个。仓库外部依赖、独立 vendor 和子模块内部源码不计入。表内数字仅统计本机 lib / bin 测试，“未选”表示未作为本次 cargo test 的目标包，不能据此推断其构建结果。

| 工作区成员 | .rs | 作用与接入位置 | 本机测试 |
| --- | ---: | --- | ---: |
| app-unified | 302 | 默认桌面入口，组装路由、交互、任务和平台能力 | 69 |
| app-core | 144 | 共享模型、预览计划、校验与执行契约 | 451 |
| app-integration | 46 | 串接核心、设备备份、命令和发行流程，按目标引用 Windows 实现 | 23 |
| app-platform-posix | 17 | Unix 的清理、处置、计划、历史与密钥存储等实现 | 1 |
| app-platform-windows | 134 | Windows 服务、策略、文件系统和设备能力，接入 core、备份库和 NTFS | 未选 |
| app-fast-ntfs | 1 | 为 Windows 大文件搜索提供快速候选 | 未选 |
| app-android-backup | 4 | 基于 core 的本地备份清单、验证、导出与删除 | 2 |
| app-agent | 25 | Pi 会话、工具和项目授权 | 2 |
| app-material | 2 | 统一端样式与基础视觉组件 | 未选 |
| app-cli | 33 | 命令行运维与独立发行入口，直接引用 Windows 库 | 未选 |
| app-ui | 64 | 旧 Windows GUI，对照业务入口 | 未选 |
| finder-uninstall-extension | 1 | Finder 卸载请求转给主程序审查 | 未选 |
| app-htcondor-installer | 1 | 独立计算节点安装器 | 未选 |
| build-orchestrator | 1 | Windows 工具链校验与构建、发行分派 | 1 |
| app-license-collector | 1 | Darwin 主程序及扩展依赖许可采集 | 1 |
| app-macos-packager | 1 | macOS 应用包与辅助组件组装 | 1 |
| app-linux-packager | 1 | Linux ELF 与资源打包 | 0，用例为空 |
| app-macos-iso-packager | 1 | 从已有应用包制作 ISO | 未选 |

- 统一端 features 目录含 15 个一级目录、300 个 .rs 文件。对照 `pages!`、`show_navigation`、macOS 分组和 `show_current_page`，定义与中央分派均为 36 个不同页面。排除 `Page::ALL` 后通用侧栏源码涵盖 36 个，按条件编译后 Windows 为 35 个，Linux 为 20 个，macOS 分组为 20 个。此项是静态路由核对。
- 统计 `UnifiedApp` 结构体中以 `pending_` 开头的字段，共 85 个。按目录检索 `track_shutdown_worker` 的实际调用，集中在 Cleaner Plus 相关面板。另查 Windows 与 POSIX 运行器、Hosts 与归档独立线程的退出路径。
- `git submodule status` 显示 android-cleanad 在 `730f8df696a988883c778733508f94b7673451c1`。Git 跟踪的 runtimes/backups/hosts 文件数为 0。未读取用户实际备份。

### 本次执行的测试

在临时 HOME 与 TMPDIR 下保留已有 Cargo 和 Rustup 工具缓存，运行下列 Rust 测试。Python 测试另行执行。

```sh
cargo test --offline --locked -j 6 \
  -p app-core -p app-unified -p app-integration -p app-macos-packager \
  -p app-linux-packager -p app-license-collector -p app-android-backup \
  -p app-platform-posix -p app-agent -p build-orchestrator \
  --lib --bins --no-fail-fast --message-format short
python3 -B scripts/release/test_verify_desktop_package.py
```

10 个包共计 551 项通过、0 失败、0 忽略，9 个包实际有测试。统一端有 5 个未使用函数警告，block 0.1.6 有未来兼容性提示。Python 验证脚本的 10 项用例全部通过。未执行全 workspace、文档测试或全平台本地编译。

### 临时样本复现步骤

在仓库外创建独立 Rust 调用程序，按源码路径加载当前业务模块，链接本机 Cargo test 产出的依赖。每组使用新的临时工作目录。以下为函数级观察，未添加持久测试，也未操作真实 GUI、系统 Hosts、用户文件或设备。

| 项目 | 输入与步骤 | 观察结果 |
| --- | --- | --- |
| R14 正常对照 | 创建 sandbox 所需目录，指定 `OSXUTILITY_E2E_DIR`，在 `sandbox::install` 成功且备份目录断言为夹具子目录后，用 `127.0.0.1 localhost` 依次调用 `hosts::preview`、`apply`、`backups::list`、`Preview::load`、`restore` | 更新和恢复均成功，恢复后与原始 19 字节一致，并生成恢复前快照 |
| R14 异常原件 | 同一流程分别以 0 字节和 7 字节 `invalid` 开始 | 两次更新均成功。快照均可载入，但分别报告空内容和首行映射错误，恢复拒绝，目标仍为更新后字节 |
| R17 摘要不符 | 将夹具的更新前备份内容改成 `# test` 后重新列举、载入，再用修改前的预览尝试删除 | 名称仍在列表，打开和删除均报告 SHA-256 验证失败。未绕过保护 |
| R15 长度对照 | 对内容为 `1111` 的 demo.txt 调用 `preview_compression_inputs`，再改成 `longer` 并执行 `compress_with_progress` | 拒绝过期计划，目标 ZIP 未创建 |
| R15 等长改写 | 在同一计划下把 demo.txt 改成 `2222` 后压缩，重新打开 ZIP 检查首项 | 压缩成功，实测 ZIP 内容为 `2222` |
| R15 替换 ZIP | 对上一步 ZIP 调用 `preview_with_password`，另建包含同名 4 字节 `3333` 的 ZIP 并替换原路径，使用原预览调用 `extract_with_password_progress` | 解压成功，实测输出为 `3333` |

### 原生验证证据

通过 [GitHub Actions 运行记录](https://github.com/Yumore/OSXUtility/actions/runs/53128898158)的 jobs API 核对 5 个任务的 head_sha、结论与包内 GUI 验证步骤。macOS x86_64 和 arm64、Linux x86_64 和 arm64、Windows x86_64 GNU 全部成功。该记录是源码基线已有运行，本次未推送或触发新工作流。

[冒烟检查](../../scripts/release/verify_desktop_package.py#L107)包含 Overview、Scan、Hosts、Inputs、Preview 五个画面阶段和 ZIP 往返。[原生交互流程](../../runtimes/app-unified/src/features/platform/gui_e2e.rs#L72)有 48 步，另核对 3 次退格，涉及 Cleanup、Hosts、Archives。隔离替换和隔离回收不能证明系统级授权、DNS、真实回收站或管理员权限下的失败恢复。未测试安装、公证、真实硬件与线上模型服务。

---

## 早期基线与历史验证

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

## 修复后复核（2026-12-20）

使用本机 x86_64 macOS 和锁定依赖。以下命令关闭调试符号以控制构建体积，使用 dev/test 配置。

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --offline --locked -j 6 -p app-unified -p finder-uninstall-extension \
  -p app-macos-packager -p app-license-collector -p app-linux-packager
cargo test --offline --locked -j 6 -p app-core -p app-unified -p app-integration \
  -p app-macos-packager -p app-linux-packager -p app-license-collector \
  -p app-android-backup -p app-platform-posix -p app-agent -p build-orchestrator \
  --lib --bins --no-fail-fast --message-format short
cargo test --offline --locked -j 6 -p app-core --test ccleaner_download_organizer_contract \
  --test kudu_privacy_shield_isolated --message-format short
```

| 验证项 | 已取得的证据 |
| --- | --- |
| 十包库及二进制测试 | 541 通过，0 失败，0 忽略。core 451、unified 62、integration 21、Agent 2、Android 备份 2、POSIX 1、macOS 打包 1、构建编排 1。Linux 打包与许可采集两个目标没有内嵌单测，另做实物验证。 |
| core 两个隔离测试目标 | 下载整理契约 7 项、隐私保护 8 项通过。与库测试复用部分用例，单列计数。 |
| 补充测试 | 临时目录内验证备份导出拒绝覆盖、删除前检查和非法 ID。按两种计划定义核对历史和到期基准。验证 Agent 新建与读取授权目标及 Unix 路径替换。不写用户的计划、备份和信任配置。 |
| Linux 归档 | 用本机 Go 交叉编译的 amd64、arm64 最小样本分别调用 package-unified-linux，两个 tar.gz 各 121 个条目。解包比对样本内容和 0755 权限、图标、桌面入口、架构、声明与 Machunt 许可。未编译 Linux GUI。 |
| 其他边界 | 未运行 Windows 工具链或真实设备任务，未进行 GUI 操作、公证或外部发布。现有 Homebrew 未使用函数警告和 block 0.1.6 未来兼容警告仍在。 |

<details>
<summary>R4 许可文本缺件明细，两个 macOS 目标的 72 项完全相同</summary>

下列版本和许可表达式来自当前锁文件对应的 Cargo 元数据。缺件表示采集器未取得随包文本，需按相应上游版本核对。

```text
alloc-stdlib 0.3.0 (BSD-3-Clause)
ascii_tree 0.1.1 (MIT)
asn1-rs-impl 0.2.0 (MIT/Apache-2.0)
block 0.1.6 (MIT)
block2 0.5.1 (MIT)
burnout-wim 3.4.1 (MIT)
cranelift-assembler-x64 0.135.8 (Apache-2.0 WITH LLVM-exception)
cranelift-assembler-x64-meta 0.135.8 (Apache-2.0 WITH LLVM-exception)
cranelift-bitset 0.135.8 (Apache-2.0 WITH LLVM-exception)
cranelift-isle 0.135.8 (Apache-2.0 WITH LLVM-exception)
cranelift-srcgen 0.135.8 (Apache-2.0 WITH LLVM-exception)
crc-catalog 2.5.0 (MIT OR Apache-2.0)
dispatch 0.2.0 (MIT)
dispatch2 0.3.1 (Zlib OR Apache-2.0 OR MIT)
egui_extras 0.33.3 (MIT OR Apache-2.0)
enum-map 2.7.3 (MIT OR Apache-2.0)
enum-map-derive 0.17.0 (MIT OR Apache-2.0)
eventsource-stream 0.2.3 (MIT OR Apache-2.0)
hadris-common 2.5.0 (MIT)
hadris-fixed 2.5.0 (MIT)
hadris-io 2.5.0 (MIT)
hadris-iso 2.5.0 (MIT)
hadris-macros 2.5.0 (MIT)
hadris-part 2.5.0 (MIT)
hadris-path 2.5.0 (MIT)
jsonschema 0.18.3 (MIT)
mac-notification-sys 0.6.15 (MIT/Apache-2.0)
malloc_buf 0.0.6 (MIT)
objc-foundation 0.1.1 (MIT)
objc-sys 0.3.5 (MIT)
objc2 0.5.3 (MIT)
objc2 0.6.5 (MIT)
objc2-app-kit 0.2.2 (MIT)
objc2-av-foundation 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-avf-audio 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-cloud-kit 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-audio 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-audio-types 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-data 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-foundation 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-graphics 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-image 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-media 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-text 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-core-video 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-encode 4.1.0 (MIT)
objc2-finder-sync 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-foundation 0.2.2 (MIT)
objc2-foundation 0.3.2 (MIT)
objc2-image-io 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-io-kit 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-media-toolbox 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-metal 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-open-directory 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-quartz-core 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc2-service-management 0.3.2 (Zlib OR Apache-2.0 OR MIT)
objc_id 0.1.1 (MIT)
profiling 1.0.18 (MIT OR Apache-2.0)
pulley-interpreter 48.0.8 (Apache-2.0 WITH LLVM-exception)
pulley-macros 48.0.8 (Apache-2.0 WITH LLVM-exception)
tinyzip 0.4.0 (MIT)
wasm-encoder 0.245.1 (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT)
wasmparser 0.245.1 (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT)
wasmtime-internal-component-util 48.0.8 (Apache-2.0 WITH LLVM-exception)
wasmtime-internal-core 48.0.8 (Apache-2.0 WITH LLVM-exception)
wasmtime-internal-jit-icache-coherence 48.0.8 (Apache-2.0 WITH LLVM-exception)
wasmtime-internal-versioned-export-macros 48.0.8 (Apache-2.0 WITH LLVM-exception)
yara-x 1.22.1 (BSD-3-Clause)
yara-x-macros 1.22.1 (BSD-3-Clause)
yara-x-parser 1.22.1 (BSD-3-Clause)
yara-x-proto 1.22.1 (BSD-3-Clause)
zune-inflate 0.2.54 (MIT OR Apache-2.0 OR Zlib)
```

</details>

## R4 许可缺件补齐（2026-12-20）

初始 Intel/Apple Silicon 许可采集分别报告 72 个缺件且名单一致。逐条读取 Cargo metadata 的版本、SPDX、authors、repository 和 `cargo_vcs_info.json` 提交。上游 Cargo 发布包不含许可正文的旧 crate，使用 [SPDX License List](https://github.com/spdx/license-list-data/tree/main/text) 对应标准许可并把 Cargo authors 写入 MIT 文本。egui 0.33.3 和 objc2 上游许可明确提供 MIT 选择项，复用已随仓库登记的 MIT 文本。全部依据记录于 `LICENSES/third-party/cargo-missing-SOURCES.tsv`。

| 复核 | 结果 |
| --- | --- |
| 缺件版本与许可来源表 | 83 条含 72 个先前缺件，另含此前采集器已有 egui/objc2 特例，避免替换为新规则后产生回归。 |
| 许可采集器回归 | 新增 pinned provenance 完整性测试，核对版本、来源依据、路径及文本存在，1 项通过。 |
| x86_64 / aarch64 metadata + tree 采集 | 分别输出 578、573 项依赖和完整 manifest，无 missing-license-files.txt。 |
| macOS 严格打包 | `OSXUTILITY_LOCAL_PREVIEW=0` 实际组装主程序、menu bar helper 和 Finder 扩展，成功；3 份 Info.plist 校验通过，codesign --verify --deep --strict 通过。 |

注意，一份合法许可文本不替代依赖声明要求的全部许可证选项。各目录按锁定 SPDX 选择上游提供或明确允许的许可全文。字体附加许可继续由采集器从 epaint 字体目录收集。实际预览/正式包已置于临时测试路径，未纳入仓库。未公证或上传发行。

## 后续全工程复核

按用户后续要求复核 Cargo workspace 以外的 `configs`、`assets`、`scripts`、runtime、Git LFS 和 `android-cleanad` 子模块边界。源码目录和模块职责摘要更新到[工程业务逻辑总览](../demands/2026-12-13-工程业务逻辑总览.md)第 10 节，风险复核见[模块风险复核](../bugfixes/2026-12-20-module-risk-review.md) R11–R13。

- `actions/checkout` 未配置 LFS。Windows FinalizeRelease 会复制受 LFS 管理的 ClamAV、WinGet 等文件。通过 `.gitattributes`、`git check-attr` 和 `release_package.rs` 调用点确认这是明确的 CI 输入缺口。未访问远程 workflow runs，也未运行 Windows 打包流程。
- `runtimes/backups/hosts` 有 5 个 Git 跟踪备份文件。只读取文件名和 tracked 状态，没有读取内容。来源、隐私敏感性和是否为合成样本仍未判定。
- 当前平台工作流只有 macOS Intel、Linux x86_64、Windows x86_64。Apple Silicon、Linux AArch64、平台安装后行为、签名/公证和 Android 真机操作没有新的运行证据。

本次复核是静态盘点和文档更新。未修改运行代码，未触发构建、测试、外部资源准备或第三方发布。

## 2026-12-31 逐项修复复核

### R11

- [修复前运行](https://github.com/Yumore/OSXUtility/actions/runs/52870538719)的 Windows、macOS、Linux 打包步骤分别退出 1、101、1。公开注解显示 macOS 有未使用函数警告，完整日志请求返回 403，无法确认唯一根因。
- 本机运行 `python3 scripts/release/verify_windows_lfs.py --pull`，按 HEAD 复核 ClamAV 26、WinGet 7、字体 16，共 49 个对象。现有工作区含本地 LFS 缓存。临时文件模拟指针、等长摘要错误及空文件，均被拒绝。
- 比对 Git 索引和工作区 AndroidAdCleaner 许可，仅换行不同，两个版本的固定 SHA-256 均匹配。对照 21 个受控配置文件，18 个属于发行清单，另 3 个为 Cargo 配置和源码存档。actionlint 1.7.12、两个 Rust 文件的 rustfmt 与差异检查通过。当前主机为 Intel macOS，未在本机执行 Windows FinalizeRelease。

## R12 复核（2026-12-31）

- 对照 `hosts_update.rs`、Git 引入记录及 5 份文件，逐行剔除注释并用 ipaddress 检查有效映射。每份 37 个名称，均含 GitHub 字样并使用公网地址。此统计不确认设备所有者或注释来源。
- 移除索引后，`git ls-files runtimes/backups/hosts` 为空，5 份原文件均命中忽略规则，统一 CRLF/LF 后逐字节匹配原 Git 对象。
- macOS 上将 Windows 专用模块的实际白名单函数、常量及新增测试临时提取后运行 `rustc --test`，1 项通过。rustfmt 检查通过。未操作系统 Hosts，未在本机运行 Windows 全量测试。

## R13 复核（2026-12-31）

- actionlint 1.7.12、`bash -n scripts/build-release.sh` 和差异检查通过。核对 5 个 Rust host 与独立产物名称。
- 临时样本覆盖 Linux x86_64/AArch64 ELF 头、Windows x64 PE 头与实际 YARA-X 资源。反向架构、截断 PE、规则篡改、LFS 指针、备份、报告与用户目录样本均被拒绝。样本不作为原生编译成功的证据。
- 各架构真实构建结果以对应提交的 [Actions 运行](https://github.com/Yumore/OSXUtility/actions/workflows/package-platforms.yml) 和独立验证 artifact 为准。启动检查仅覆盖加载主程序并返回版本。

### 原生矩阵首次复跑

[运行 52893748322](https://github.com/Yumore/OSXUtility/actions/runs/52893748322)，提交 `ace7c2589`。

- Windows 的 LFS 预检、工具链安装与目标识别通过，编译在通知快捷方式模块中断。编译器报告未导入 `ComInterface`，并指出 `number_of_links` 使用了不稳定的标准库接口。诊断文件 ID 的四处同类错误另在本机用 Windows GNU 目标复现。
- 两个 Linux 任务在 `secret_store.rs` 相同的两个读取点报 E0308。将清零缓冲区显式借用为切片，保留读取上限和销毁时清零行为。在本机隔离编译 Linux 分支，新增缓冲区回归测试通过。
- Apple Silicon 已通过打包、解包验证、启动及 artifact 上传。本机 Apple Silicon 目标离线许可清单有 573 项，未生成缺件报告。
- 本机 Intel macOS 使用默认 release 优化构建 GUI、Finder 扩展和两个打包器。严格模式打包后生成 ZIP，复核 1,130 个文件、578 项依赖许可、三个 Mach-O、plist、签名完整性和 YARA-X。主程序和助手分别返回 `OSXUtility 0.1.0 macos x86_64`。构建有 8 条主程序警告。未进行 Developer ID 签名、公证、图形界面或系统设置写入。
- 本机另用 Go 生成两个 Linux 目标 ELF 样本，已有 Linux 调试打包器分别输出 171 个文件。逐包比对执行权限、二进制摘要和资源清单通过。

- Intel macOS 原生任务最终也通过打包、验证和上传。初轮结果 2/5，三个失败任务均保留了验证日志。
- 修复后，Mac 主机 `cargo test --offline --locked -p app-integration --lib` 22 项全部通过，包括诊断记录边界测试。macOS 的 `cargo check --offline --locked -p app-unified -p app-integration` 与 Windows GNU 的 `cargo check --offline --locked --target x86_64-pc-windows-gnu -p app-cli -p app-unified` 均通过。后者使用临时 Zig 0.14.1 C/C++ 编译器及 LLVM windres，仅验证类型与构建脚本，不证明 Windows 原生链接、资源准备或启动成功。

### Windows 发行链接

[运行 52901015391](https://github.com/Yumore/OSXUtility/actions/runs/52901015391) 中两个 Linux 架构与 Apple Silicon 完成打包和启动。Windows 通过第一阶段编译，发行工具调用第二次 Cargo 时，`getrandom` 构建脚本和 `bytemuck_derive` 的链接器返回 1。公开注解没有 ld 的详细原因，无法断言路径是唯一根因。

改动后用 `cargo --config configs/.cargo/config.toml check --offline --locked --target x86_64-pc-windows-gnu` 核对 GUI、CLI 和编排器全部二进制，使用隔离输出目录。编排器本机测试 1 项通过，actionlint、rustfmt、Git 差异检查通过。

### Windows 规则库随包许可

[运行 52904103344](https://github.com/Yumore/OSXUtility/actions/runs/52904103344) 的 macOS 和 Linux 四项均成功。Windows 已通过编译和链接，在 YARA-X 规则许可检查失败。核对上游提交 `e0a0be54aa1e11ccfd6854e4f19e9476f328fd84`、上游 master 和本地活动库的 LICENSE，三者字节一致。SHA-256 为 `8ac378a5a6716e1aef984c2ea50cbeb28d9a2f0a871846875245f71a02d023fc`。

修复后 `app-integration` 库测试 23 项通过，覆盖完整原文、CRLF、只有标题和缺失各关键条款的样本。使用 Windows 项目 Cargo 配置交叉检查 GUI、CLI、发行工具和编排器全部二进制通过。

### Windows 归档路径与 ZIP 内容比较

[运行 52908039907](https://github.com/Yumore/OSXUtility/actions/runs/52908039907) 的 macOS 和 Linux 四项通过，Windows 已越过许可与暂存校验。归档入口返回“检查发行路径失败，os error 1”。原遍历将 Windows 盘符前缀作为独立目录查询，修正为从完整卷根开始检查。复核还发现 ZIP 和原文件两端单次读取长度可能不同，已改为按实际字节对齐比较。

macOS 上提取实际归档检查函数，使用本项目 app-core 编译隔离测试。路径穿越、规范目录与未创建的子路径、符号链接父目录、分段短读与内容差异共四项通过。Windows GNU 三个包的全部二进制通过交叉检查。实际原生打包以[后续工作流](https://github.com/Yumore/OSXUtility/actions/workflows/package-platforms.yml)对应提交为准。

## 五架构包内冒烟扩展（2026-12-31）

- 以 `d1b086071` 为基线。actionlint 1.7.12 与 Python 验证器测试 4 组通过，包含步骤缺失、异常或重复帧、错误退出码、工作线程 panic 等负例。
- Intel macOS 上 `cargo build --offline --locked -p app-unified -j 6` 通过，保留 8 条未使用函数警告。将本次 dev 主程序与本机已有的 release Finder 扩展交给严格模式打包器，使用 ditto 创建 ZIP 并用 `verify_desktop_package.py` 解包复核。plist、架构、签名完整性、资源和版本校验均成功。
- 包内 GUI 返回五个互异的 2240 × 1440 帧摘要，完成空目录扫描、Hosts 只读检查及 ZIP 的 32 字节逐字节比对，进程正常退出。五个 release 构建以对应提交的 Actions 任务及其验证 artifact 为准。覆盖范围与复现入口见[打包说明](../bugfixes/2026-12-20-github-actions-platform-packaging.md)。

### Linux 原生冒烟复核（2026-12-31）

- [x64](https://github.com/Yumore/OSXUtility/actions/runs/52931138051/job/163873983406) 和 [ARM64](https://github.com/Yumore/OSXUtility/actions/runs/52931138051/job/163873983250) 的验证 artifact 摘要与 GitHub API 一致，两份 GUI 日志均指向 `xkbcommon-dl-0.4.2/src/x11.rs:59`。核对 crate 下载摘要与 Cargo.lock 后确认其加载的两个文件名。
- 补齐运行库与预检后，用两份失败日志分别回放 GUI 摘要和缺少 GUI 日志时的构建摘要，两条路径都按预期工作。actionlint 与本机 `cargo check --locked --offline -j 6 -p app-linux-packager` 通过。实际 X11 加载和窗口渲染由新提交的两个 Linux 任务复核。

## 包内原生输入与端到端验证（2026-12-31）

- 以 `ef971235f` 为基线。复核原有渲染冒烟仍过滤交互事件，新模式由原生窗口接收鼠标和键盘事件。观察器只读取得控件位置和状态，未调用扫描、压缩、解压等业务方法。普通模式不启用输入驱动。
- Intel macOS 离线编译 dev 主程序成功，保留 8 条未使用函数警告。使用严格打包器与已有 release Finder 扩展生成临时 ZIP，重新解包通过签名完整性、架构、资源、版本、五帧渲染及独立 AppKit 交互流程。收到 19 次鼠标释放及 3 次退格，检查扫描目录、源文件、ZIP 和解压内容成功。
- 验证器单测 6 组及 actionlint 1.7.12 通过。缺少取消步骤、错误后端、输入次数不符、崩溃以及源文件、归档、解压结果或扫描目录损坏均会阻断成功。临时工程分别对 Windows 输入模块做 GNU 目标类型检查、对 Linux 输入模块做本机类型检查。原生 release 验证以同提交五项 Actions 任务及各自的 `gui-e2e.log` 为准。

### 第一轮原生交互复核（2026-12-31）

[运行 52942796061](https://github.com/Yumore/OSXUtility/actions/runs/52942796061) 的两份 Linux 验证记录均为 XTest 19 次释放、3 次退格及独立文件核验通过。Windows 在 EmptyFolders 等待超时，第二次释放已收到，未确认点击。Apple Silicon 任务在未分配到 hosted runner 后被取消，未执行应用。Windows 调整后在临时工程重新检查 GNU 输入模块类型，继续通过原生任务验证。

Intel macOS 首轮原生任务通过，验证记录包含 AppKit 19 次释放、3 次退格。另在本机重复运行时发现启动阶段可能没有焦点窗口。增加焦点等待后，使用新编译的 dev 主程序重新严格打包和解包，渲染与交互通过。对同一应用再运行三次独立交互，每次都通过完整步骤和随机样本检查。

### Apple Silicon 调度复核（2026-12-31）

检查运行 `52942796061` 和 `52946749746` 的 ARM64 macOS 任务，均在运行任何步骤前被取消。两份 GitHub 检查注释均为 `The job was not acquired by Runner of type hosted even after multiple attempts`。对照官方架构表更换 ARM64 镜像，核对矩阵仍为五项，目标和产物名称保持一致。

### Windows 解压交互复核（2026-12-31）

第二轮 `52946749746` 中 Linux 两项和 Intel macOS 的交互流程通过，Windows 从原来第二步超时推进至完成前 16 步，解压前的指针定位失败。复核调整仅在 Windows 交互测试分支生效，保留前台窗口、系统指针、控件悬停及操作顺序约束。临时工程 Windows GNU 目标输入模块类型检查通过。

## 隔离 Hosts 与清理操作验证（2027-01-01）

- Intel Mac 本地执行 `cargo test --offline --locked -j 6 -p app-unified -- hosts:: gui_e2e:: cleanup::tests::`，11 项通过，涵盖托管标记、过期预览、备份损坏、已有回收目标、越界及扫描后变化。Python 验证脚本 8 项通过，actionlint 1.7.12 和变更差异检查通过。
- 本机 dev 二进制拒绝缺失测试根目录、工作目录不匹配、Hosts 符号链接、预先存在备份四组输入。严格打包器使用 dev 主程序和现有 release Finder 扩展生成本地应用，ditto 压缩再解包。资源、签名完整性、架构、启动、5 个渲染画面和 ZIP 往返均通过。占位备份保护、37 次 AppKit 鼠标释放及 3 次退格通过，独立检查两份备份、恢复后内容、清理项和保留项，系统 Hosts 内容摘要未变。
- 本地验证不涉及系统授权、DNS 刷新或真实回收站。五平台 release 以同一提交的 Actions 各任务及其 `-verification` 日志为准。

## 正式版 Hosts 备份管理与手动恢复（2027-01-01）

- 本机 Intel Mac 的 `cargo test --offline --locked -j 6 -p app-unified -- hosts:: gui_e2e:: cleanup::tests::` 通过 15 项。独立进程在临时目录执行更新、恢复、拒绝重复恢复、手动备份及删除。另测旧版文件名、非法内容、超限、预览后变化、目录及文件链接。Python 验证脚本 10 项、actionlint 1.7.12、变更模块格式和 Git 差异检查通过。
- 本地 dev 主程序构建通过，保留既有未使用函数与依赖兼容性警告。严格打包、解包校验、软件版本、五个渲染画面、ZIP 往返、拒绝已有备份均通过。本机处于锁屏状态，AppKit 在首个目标 Cleanup 等待键盘焦点超时，未发送点击。未绕过焦点检查，完整 48 步交互由原生 Actions 任务验证。
- 测试只在隔离目录写入，不操作本机既有备份。真实系统授权、替换与 DNS 刷新未在本地执行。
