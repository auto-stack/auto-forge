---
plan_id: PLAN-041
status: completed
feature_name: Production 3D Starter & One-Sentence 3D AI Pipeline · 生产级 3D 起始模板与一句话 AI 3D 流水线
author: [Antigravity]
created_at: 2026-12-17
updated_at: 2026-12-17
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-035, auto-forge/PLAN-040]
supersedes_spec_components: []
new_spec_components: [docs/specs/3d-ai-pipeline-and-starter.md]
touched_goals: []
---

# PLAN-041 · Production 3D Starter & One-Sentence 3D AI Pipeline

## 0. 变更摘要

2026-12-17 · Wave 5 第三计划（r1）。彻底替换 Launcher 选择「3D Game」时的静态文本占位体验：新增生产级默认模板 `builtin_game_3d_adventure_template`（`game-3d-adventure-mit`，预置浮空遗迹主场景、阶梯平台、双光源氛围与 `default.gameplay3d.json`），将 `TemplateRegistry::launcher_default_id_for(PrototypeKind::Game3D)` 切换至该模板（同时保留旧 `game-3d-home-mit` 兼容既有测试）；全面升级 `VIEW3D_SYSTEM_PROMPT` 与 Launcher 中文标题/Slug 提取、后台 `0..=2` 次自修及可读 3D Trial 摘要。

## 1. 验收标准与执行步骤

- [x] T-01 / work 在 `crates/forge-app/src/prototype.rs` 新增生产级模板 `builtin_game_3d_adventure_template()`（`game-3d-adventure-mit`）：生成可直接被 `LanguagePort` 编译为 `ProjectProfileKind::View3d` 的多平台/阶梯/灯塔建筑 `src/front/app.at` 及配套 `assets/gameplay/default.gameplay3d.json`；将 `TemplateRegistry::launcher_default_id_for(PrototypeKind::Game3D)` 更新为 `"game-3d-adventure-mit"`，同时保留 `"game-3d-home-mit"` 以零回退兼容 `plan005`–`plan015`。
- [x] T-02 / work 升级 `crates/forge-agent/src/provider.rs::VIEW3D_SYSTEM_PROMPT` 与 `forge-app/src/prototype.rs::build_prototype_model_prompt`：完整教授模型 `node ... { view-3d { camera3d ... hemisphereLight ... directionalLight ... pointLight ... primitive3d ... } }` 语法、平台地面布局安全规则及 `assets/gameplay/default.gameplay3d.json`（水晶/巡逻守卫/灯塔）协同修改与自修约束。
- [x] T-03 / work 打通 Launcher「3D Game」一句话生成闭环（`launcher.rs` / `compositor.rs`）：中文 Prompt 派生可读工程 Slug 与标题，后台 `run_offthread_propose_with_repair` 进行 `0..=2` 次诊断自修；`summarize_observation` 与 Trial 卡片展示 3D 场景原语/相机/水晶数量可读摘要，点击「Try Interaction」即在离屏预览中触发真实视角与 3D 玩法试算，点击「Open in Studio」直接进入可玩 3D 视口。
- [x] T-04 / work 在 Studio 顶部 `AI Bar` 验证对 3D 场景与 `default.gameplay3d.json` 的增量自然语言编辑（如调整光源色温/增设浮空台柱或额外水晶）通过 `TargetScope` + `ace-core` 校验并热重载至 `View3dGpuSession` 与 `Play3dWorld`。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan041_3d_ai_pipeline.rs`（验证旧 `game-3d-home-mit` 兼容、一句话中文 Prompt 生成 3D 工程、首轮语法出错后台自修恢复、AI Bar 增量改光影与关卡、以及 Launcher Trial & Studio 3D 视觉 PNG 在 `D:\autostack\plan-artifacts\plan-041\auto-forge\screenshots\` 的人工 `read_file` 审片）。
- [x] T-06 / merge 运行 `cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -j 2 -- -D warnings` 与关联回归（`plan015`、`plan035`、`plan040`、`plan041`），沉淀 `docs/specs/3d-ai-pipeline-and-starter.md`（`SD-AI3D-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理开发工作树、归档本计划并更新 `docs/plans/README.md` 与 `docs/strategy/roadmap.md`，在隔离 `main` 工作树（`CARGO_INCREMENTAL=0`）完成干净复验。

## 2. 复审记录

- 2026-12-17 · stage: new · PLAN-041 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-17 · stage: close · PLAN-041 r1 · outcome: pass（Option A 将 `game-3d-adventure-mit` 入口对齐为 `src/front/app.at`；`cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`forge-runtime --lib` 17/17、`plan015` 4/4、`plan035` 4/4、`plan040` 2/2、`plan041` 2/2 全绿；4 张 PNG 视觉审片通过；规范 `SD-AI3D-01` 已沉淀并合入 `main`）。
