---
plan_id: PLAN-035
status: archived
feature_name: One-Sentence AI Pipeline, Wave 4 DSL & Async Self-Repair · 一句话 AI 生成链路、Wave 4 DSL 提示词与后台自动修错
author: [Antigravity]
created_at: 2026-12-16
updated_at: 2026-12-16
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-028, auto-forge/PLAN-033, auto-forge/PLAN-034]
supersedes_spec_components: []
new_spec_components: [docs/specs/one-sentence-ai-pipeline.md]
touched_goals: []
---

# PLAN-035 · One-Sentence AI Pipeline, Wave 4 DSL & Async Self-Repair

## 0. 变更摘要

2026-12-16 · Wave 4.5 首计划（r1）。对照代码核查发现，当前 `forge-agent` System Prompt 仍停留在早期基础 UI 控件、`settings.rs`/`launcher.rs` 默认离线且未复用 `~/.arkcli`、内置 2D 游戏原型仍是文字占位面板、且 Studio 异步提案缺失编译错误自动回喂修错。本计划端到端重塑“一句话 Prompt → 完整工程 → AI Bar 迭代”底座，补全 Wave 4 DSL 约束、中文 Prompt 标题/Slug 映射、生产级起始模板与后台多线程自修循环。

## 1. 验收标准与执行步骤

- [x] T-01 / work 升级 `crates/forge-agent/src/provider.rs`：按项目画像（`App`/`Scene2D`/`View3d`）注入完整 Wave 4 DSL 与 `ace-core` 语法约束 System Prompt（含 `PLAN-034` 控件/`@page:`/`@list:`/`@kv:`/`#{...}` 与 `Scene2D` + `assets/*.json`）；流式解析 `reasoning_content` 为 `ContentBlockDelta::ThinkingDelta`；请求超时提升至 `120s` 并支持多文件与资产 JSON 补丁。
- [x] T-02 / work 统一 Provider 解析与中文 Prompt 处理：`settings.rs`、`launcher.rs`、`studio_app.rs` 统一走 `env -> ~/.arkcli/config.yaml -> 离线增强 StarterTemplateAgent` 解析链；Settings 增加 `Prefer Remote AI` 开关与当前模型状态展示；修复中文 Prompt 标题提取与可读工程目录名生成，升级 `StarterTemplateAgent` 支持按中英文关键词定制 App/2D 内容。
- [x] T-03 / work 新增生产级默认模板 `app-workbench-mit`（多页/动态列表/`app_data.json`/Logo）与 `game-2d-adventure-mit`（真实 `Scene2D` + `tilemap.json` + `fx_input_audio.json` + `atlas.png`），保留旧模板 ID（`app-notes-mit` / `game-2d-home-mit` / `game-3d-home-mit`）兼容；更新 `build_prototype_model_prompt` 移除禁止生成 2D 实体的旧限制。
- [x] T-04 / work 在 `BackgroundJobManager` 与 `studio_app.rs` / `compositor.rs` 实现后台线程异步自修循环：将 `ace-core` 校验与最多 `2` 轮诊断回喂模型自动修复移入后台工作线程（覆盖 `CreatePrototypeTrial` 与 `AiProposal`），UI 实时显示阶段（`Thinking` / `Streaming` / `Compiling` / `Auto-repairing 1/2`）且绝不阻塞主线程。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan035_ai_pipeline.rs`：包含确定性离线/回放全量测试与可选真实 LLM 烟测开关，覆盖中英文一句话生成 App & 2D 游戏、首轮语法错误自动修复成功与既有用例全绿。
- [x] T-06 / merge 沉淀 `docs/specs/one-sentence-ai-pipeline.md`（`SD-AIPIPE-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理工作树、归档计划并在隔离 `main` 工作树干净复验。

## 2. 复审记录

- 2026-12-16 · stage: new · PLAN-035 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-16 · stage: closeout · PLAN-035 r1 · outcome: pass（画像感知 Wave 4 DSL Prompt、`reasoning_content` 流式与 120s 超时、`~/.arkcli` 与中文标题/Slug、`app-workbench-mit` / `game-2d-adventure-mit` 生产级模板、Launcher 与 Studio 后台异步诊断自修闭环均已实现；确定性全套测试与 `AUTOFORGE_RUN_LIVE_LLM_TEST=1` 真实在线生成 `FocusBuddy` 烟测一次全过，沉淀 `SD-AIPIPE-01`）。
