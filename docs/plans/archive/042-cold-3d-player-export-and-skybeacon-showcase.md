---
plan_id: PLAN-042
status: completed
feature_name: Cold 3D Player Export & SkyBeacon Showcase · 独立 3D `.exe` 冷运行器与「SkyBeacon」实战验收
author: [Antigravity]
created_at: 2026-12-17
updated_at: 2026-12-17
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-025, auto-forge/PLAN-038, auto-forge/PLAN-041]
supersedes_spec_components: []
new_spec_components: [docs/specs/3d-cold-player-and-skybeacon-showcase.md]
touched_goals: []
---

# PLAN-042 · Cold 3D Player Export & SkyBeacon Showcase

## 0. 变更摘要

2026-12-17 · Wave 5 第四计划（收官实战 · r1）。将 Studio 中已跑通的 3D 物理碰撞、玩法循环、水晶/守卫/灯塔动态渲染与 HUD 同源封装至 `forge-outputs` 独立打包清单与零创作依赖的 `forge-player.exe` 冷启动运行器；并通过一句中文 Prompt 端到端实战打造完整 3D 小游戏成品 **「SkyBeacon（浮空灯塔遗迹 3D 探险）」**，导出至含中文与空格的 Windows 目录并冷启动 `skybeacon.exe` 实机集齐水晶通关，完成全量 `cargo tree` 依赖审计与多张实机截图人工视觉验收。

## 1. 验收标准与执行步骤

- [x] T-01 / work 扩展 `crates/forge-outputs/src/bundle.rs`：`StandaloneBundleManifest` 新增 `gameplay_3d: Option<BundleGameplay3d>`（封装 `default.gameplay3d.json`、出生点、检查点、水晶/守卫/灯塔定义与环境光参数），并在 `build_standalone_bundle` 校验洁净导出目录（含 `.glb` 与 `gameplay3d` 资产但零 `.forge/` 与零源码泄露），继续走 `SD-WINUX-01` ASCII 临时中转逻辑兼容中文+空格输出路径。
- [x] T-02 / work 升级 `crates/forge-player/src/main.rs` 的 `Scene3dBackend`（严格保持 `forge-player` 零 `forge-*` / `ureq` / `auto-lang-cli` 依赖）：本地同源实现 3D AABB 物理碰撞、平滑跟随相机、3D 动态水晶/守卫/灯塔/粒子实例叠加、`WASD`/`Space`/`R` 键盘与鼠标视角控制、3D Play HUD 叠层、`AudioEngine` SFX，以及无头脚本 CLI（`--input-script` 支持 `w/a/s/d/space/r` 帧区间、`--smoke-frames`、`--smoke-out`、`--report` 输出 `gameplay_summary`）。
- [x] T-03 / work 在 `forge-studio` Export 弹窗验证一键打包 3D `.exe`（支持 AC / A2R 双原生后端与导出自检状态展示、`--verify` 冷校验与打开输出目录），确认 `skybeacon.exe` 在脱离源码、脱离 `AutoVM`、无网络条件下可直接运行。
- [x] T-04 / work 端到端实战打造「SkyBeacon（浮空灯塔遗迹 3D 探险）」：Launcher 一句话中文 Prompt 生成 → 进入 Studio 验证 `3D Gameplay & Atmosphere Studio` + AI Bar 微调平台与光影 + Play 模式试玩跳跃收集 → 导出到 `"导出 成品/SkyBeacon 浮空灯塔"` → 冷启动 `skybeacon.exe` 从出生台跳跃登台收集 3 枚能量水晶并踏入解锁灯塔触发 `VICTORY!`（Score / Relics / HP 验证）与 `R` 键重开。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan042_skybeacon_3d_showcase.rs`（串联上述全链路与 `plan014`/`plan019`/`plan025` 冷 3D 运行回归），审计 `cargo tree -p forge-player --depth 1` 零禁用依赖，并将 Launcher/Studio Play/冷启动奔跑/冷启动 `VICTORY!` 全部 PNG 截图保存至 `D:\autostack\plan-artifacts\plan-042\auto-forge\screenshots\` 逐张人工 `read_file` 审片清零视觉瑕疵。
- [x] T-06 / merge 运行 `cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -j 2 -- -D warnings`、`forge-runtime --lib` 与 App/2D/3D 三栖综合回归（`plan036`、`plan037`、`plan038`、`plan039`、`plan040`、`plan041`、`plan042`），沉淀 `docs/specs/3d-cold-player-and-skybeacon-showcase.md`（`SD-SKYBEACON-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理开发工作树、归档本计划并更新 `docs/plans/README.md` 与 `docs/strategy/roadmap.md`，在隔离 `main` 工作树（`CARGO_INCREMENTAL=0`）完成干净复验，正式完成 Wave 5 收官。

## 2. 复审记录

- 2026-12-17 · stage: new · PLAN-042 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-17 · stage: close · PLAN-042 r1 · outcome: pass（`cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -j 2 -- -D warnings` 零警告、`cargo tree -p forge-player --depth 1` 18 项直接依赖零 `forge-*`/`ureq`/`auto-lang-cli`、`forge-runtime --lib` 17/17、`plan025` 2/2、`plan036` 2/2、`plan037` 2/2、`plan038` 2/2、`plan039` 2/2、`plan040` 2/2、`plan041` 2/2、`plan042` 1/1 全绿；5 张实机截图 `read_file` 审片通过；规范 `SD-SKYBEACON-01` 已沉淀并归档）。
