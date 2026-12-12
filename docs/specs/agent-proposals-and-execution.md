# AutoForge V2 · Agent 变更提案与可观察应用（`docs/specs/agent-proposals-and-execution.md`）

2026-12-13 · 由 [PLAN-002](../plans/archive/002-agent-proposals-preview-and-observed-apply.md) 实证交付（AV 桌面范围，Windows `x86_64-pc-windows-msvc`）。

## 1. 上下文冻结与范围约束（`forge-agent`）

- **`ContextSnapshot`**：包含 `project_id`、`base_revision`、`request_id`、`page_or_scene`、`selection`、`TargetScope`、授权工程源码（显式排除 `.forge/`、密钥与外部路径）、`diagnostics`、`confirmed_preferences` 与 SHA-256 `context_hash`。任意源码字节变更均改变 `context_hash`。
- **`TargetScope`**：支持 `SingleInstance`、`ExplicitCollection { keys, confirmed }`、`ProjectWide { confirmed }` 与 `EmptyBaseline`。未确认集合/全局范围在调用模型或写入前返回 `NeedsClarification`，回答澄清须校验原工程与修订号。

## 2. 策略闸门、密钥脱敏与预算（`policy.rs`、`secret.rs`）

- **`ProposalPolicy`**：默认单次提案上限 `max_files = 16`、`max_patch_bytes = 256 KiB`；工具白名单与最小预览 grant（`graphics`、`input`）不可由模型文本扩大。
- **`SecretString`**：`Debug`/`Display` 固定输出 `[REDACTED]`；`AgentOrchestrator` 对日志、错误与持久化 `.forge/jobs/<job_id>.json` 执行密钥脱敏。
- **`validate_proposal`**：复验 `base_revision` 与 `context_hash`，通过 `check_path_within_root` 拒绝越根与 symlink/junction，单实例范围禁止改写无关文件。

## 3. Provider 与受控执行状态机（`provider.rs`、`runner.rs`）

- **`AgentPort`**：
  - `RealHttpProvider`：读取环境变量或 `~/.arkcli/config.yaml`（`text.default` 与 profile `api_key`），通过 HTTPS SSE 流式发射 `StreamEvent` 并支持 `CancelToken`。未配置凭据时返回 `ProviderNotConfigured`（不得用 mock 替代真实模型验收）。
  - `ReplayProvider`：仅用于确定性回归（坏源纠错、stale、cancel、policy、recover、scope、create）。
- **`AgentOrchestrator`**：
  - 状态机：`Queued → Planning → (NeedsClarification → Planning) → Proposed → Validating → PreviewReady → Applied | Rejected | Cancelled | Failed`。
  - 编译失败（`LanguagePort`）在 `max_repair_attempts` 预算内携原诊断回传模型修复，始终不写作者根。
  - 预览通过隔离 `PreviewSession` 执行；仅 `accept_job` 时经 `ForgeProject` 事务日志发布。
  - `cancel_job` 回收预览句柄并保证迟到输出零发布；已 `Applied` 任务拒绝晚 `cancel` 且不回滚已接受修订。
