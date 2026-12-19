# SD-AIPIPE-01 · 一句话 AI 生成链路、Wave 4 DSL 提示词与后台自修复规范

> `PLAN-035` 规范沉淀 · 2026-12-16 · 确立 AutoForge V2“一句话 Prompt → 完整生产级工程 → AI Bar 迭代”底座协议。

## 1. 画像感知 System Prompt 与流式协议（`forge-agent`）

- `RealHttpProvider::build_system_prompt_for(ctx)` 按 `ContextSnapshot` 自动切换提示词画像：
  - **App（`UiWidget`）**：完整约束 `// @theme`、`widget App`、Wave 4 控件（`tabs`/`page`/`card`/`scrollable`/`list`/`input`/`button`/`checkbox`/`switch`/`select`/`slider`/`progress`/`image`）、`@page:`/`@list:`/`@kv:` 声明式动作、以及 `#{kv.*}` 与 `${.field}` 严格隔离规则；支持直接编辑 `app_data.json`。
  - **2D Game（`Scene2D`）**：约束 `node <Name> { view-2d { ... } }`、`use resources`、`use target: Lantern`、32px 像素对齐以及 `assets/maps/default.tilemap.json` / `assets/fx/default.fx2d.json`。
  - **3D Scene（`View3d`）**：约束 `node <Name> { view-3d { camera3d / directionalLight / primitive3d } }`。
- 流式 SSE 解析支持 `reasoning_content -> ContentBlockDelta::ThinkingDelta`，请求时限见 §2。`extract_json_object` 自动剥离 Markdown 代码块围栏。
- 依照 [PLAN-043 数据与授权规范](safe-publishing-and-data.md)，JSON 补丁与素材声明都要通过范围和结构校验。原有许可按内容保留，缺少明确来源的生成资源记为 `NOASSERTION`。

## 2. 统一 Provider 解析与中文 Prompt 处理（`forge-studio` / `forge-app`）

- HTTP 总时限包含连接和整个流式响应。环境密钥入口默认 90 秒，Ark CLI 或 Studio 显式配置入口默认 120 秒。长响应可用进程环境变量 `AUTOFORGE_LLM_TIMEOUT_SECS` 指定 1 至 600 的整数秒数，缺失或无效时沿用入口默认值。此设置不更换模型、放宽校验或触发自动重发。
- `Prefer Remote AI` 默认关闭。关闭时 Launcher 使用本地模板，Studio 拒绝远程提案。开启后 `settings::resolve_remote_provider` 依次检查完整的显式设置、环境变量与本机 Ark CLI 配置。无法解析时 Launcher 仍可用本地模板创建，Studio 提示配置错误。
- Launcher 对中文与 Unicode Prompt 保留可读显示标题（`derived_display_title`），并在无 ASCII 命名时基于 Prompt 哈希生成稳定可区分目录 Slug（`<kind>_<6hex>`），避免多工程覆盖退化。
- `TemplateRegistry` 保留旧版 `app-notes-mit` / `game-2d-home-mit` / `game-3d-home-mit` 兼容，同时新增面向用户的默认生产级模板 `app-workbench-mit`（多页/滚动列表/`app_data.json`/`assets/logo.png`）与 `game-2d-adventure-mit`（完整 `Scene2D` + `assets/atlas.png` + `assets/maps/default.tilemap.json` + `assets/fx/default.fx2d.json`）。

## 3. 后台多线程异步自修复循环（`jobs.rs` / `prototype.rs`）

- `PrototypeCoordinator::run_offthread_propose_with_repair` 与 `BackgroundJobManager::spawn_ai_proposal` 均在 8 MB 后台线程中运行最多 `2` 轮“JSON 提取/策略校验 → `ace-core` 编译校验 → 诊断回喂模型自修复”闭环，UI 实时展示 `Thinking...` / `Streaming` / `Verifying syntax` / `Auto-repairing (1/2)`，彻底不阻塞桌面事件循环。
- Studio 接受 AI 提案（`accept_ai_proposal`）后自动按变更文件重载 `app_data.json`、`tilemap` 与 `fx_studio` 文档状态并即时刷新画面。
