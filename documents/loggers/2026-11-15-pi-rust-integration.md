# pi-rust 接入进度记录

日期：2026-11-15

## 本次改动

- 来源固定为 `https://github.com/bigfish1913/pi-rust` commit `668d7d7b570954715f7781bf22e005ad83d51b2e`（0.24.0，MIT）。复制并校验上游 `LICENSE`、`NOTICE` 到 `LICENSES/third-party/`。
- 新增 `app-agent` facade，公开上游 11 个 Rust crate；`app-unified` 增加 AI 助手导航页。
- 模型目录在后台线程调用上游 `rpi_cli::provider::catalog_all()`，支持模型 ID、名称、provider、API 筛选，展示 API、上下文、最大输出、推理和输入模态。加载失败仅显示本地化通用错误，避免将配置诊断意外回显到 UI。
- 当前没有触发模型请求、显示凭据或运行 agent 工具；其余功能按 `documents/demands/2026-11-15-pi-rust-full-integration.md` 继续迁入。
- 因上游固定 `globset 0.4.15` 与当前 lock 中 `ignore 0.4.34` 的约束冲突，将 `ignore` 收敛到 pi-rust 上游 lock 使用的 `0.4.23`；后续依赖更新须复核此兼容 pin。

## 复核与验证

- `cargo check --locked -p app-unified`：macOS 主机通过。输出有 app-integration 已存在的 Android recovery dead-code 警告；没有 Windows/Linux 交叉构建或运行验证。
- 新增 Rust 源通过 `rustfmt`；`git diff --check` 通过；模型页引用的三语文案键检查通过。
- 上游 MIT 与 NOTICE 文件 SHA-256 与原始克隆文件一致。
- 未运行测试；没有设备或实际模型调用验证。
