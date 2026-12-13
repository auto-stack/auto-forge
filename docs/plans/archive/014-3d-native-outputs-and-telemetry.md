---
plan_id: PLAN-014
status: completed
feature_name: AutoForge 3D Native Outputs & Telemetry · 3D 原生产物三端闭环与体验基线
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-011, auto-forge/PLAN-012]
supersedes_spec_components: [docs/specs/product-acceptance.md]
new_spec_components: [docs/specs/3d-native-outputs-and-telemetry.md]
touched_goals: []
---

# PLAN-014 · 3D Native Outputs & Telemetry · 3D 原生产物三端闭环与体验基线

## 0. 变更摘要

2026-12-13 · Wave 2 收官计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

在 `PLAN-011`（原生 `view-3d` GPU 视口）与 `PLAN-012`（独立 `.exe` 封装）的基础上，将 `forge-outputs` 与 `FORGE-OUTPUTS-3/1` 验收矩阵扩展到 **3D 场景的 AC（Wave2）与 A2R（Wave3）冷环境原生输出与三端 GPU 像素一致校验**；同时建立从创建提交到首次交互、首个场景、关键可玩循环的真实设备/模型/缓存耗时遥测基线。

## 2. 架构方案

原生 `view-3d` 源包 → `forge-outputs::ProductShape::Scene3d`（调用 `PreparedLightingEnv::prepare_ac`/`load_ac` 与 `prepare_a2r`/`load_a2r`）→ 冷环境 `LightingEnvSession` 离屏 GPU 渲染对照（AV vs AC vs A2R `capture_png` + `compare_png`）→ 升级 `docs/specs/product-acceptance.md` + `crates/forge-app/src/telemetry.rs` 耗时基线报告。

## 3. 技术栈

Windows `x86_64`、`autographics-auto-driver`（`PreparedLightingEnv`, `LightingEnvSession`, `Wave2Module`, `Wave3Module`）、`agp::renderer::capture::{capture_png, compare_png}`、`forge-outputs`、`forge-app`（`RealHttpProvider` 真实模型测时）。

## 4. 需求分析与背景调查

依据 [路线图 §004 / Wave 2 014](../strategy/roadmap.md)、[产品验收台账](../specs/product-acceptance.md)、[交互 §5 性能观测](../design/interaction-model.md#5-恢复性能和发布)。`PLAN-004` 与 `architecture.md` §7 明确要求：“007/011 的 3D 成果需另行通过原生 3D 输出与三端对照，不能直接以 2D 收据代签 3D”；并且体验耗时目标（1–3s / 3–10s / 10–30s）须在真实设备与真实模型下建立实测日志。

## 5. 详细设计

1. **`forge-outputs` 支持 `ProductShape::Scene3d`**：
   - `load_verified_package_sources` 识别含 `view-3d` 的源包归类为 `ProductShape::Scene3d`；
   - AC 出口复用 `PreparedLightingEnv::prepare_ac` 生成原生 `ac.mod/1` 状态根模块，A2R 出口复用 `PreparedLightingEnv::prepare_a2r` 经真实 `rustc` 编译原生 DLL，并均执行 `uses_av_fallback == false` 与 `assert_clean_output_tree` 检查。
2. **三端 GPU 帧对照（AV / AC / A2R）**：
   - 冷加载导出的 AC 与 A2R 3D 模块，在隔离目录中挂载 GPU 渲染同一场景并采集 PNG，调用 `agp::renderer::capture::compare_png` 验证与 AV 参考帧在容差内一致（零黑帧、零丢失灯塔/光源）。
3. **体验耗时遥测基线（`crates/forge-app/src/telemetry.rs`）**：
   - 采集并序列化 `TelemetrySample { project_kind, device, model, network_mode, cache_state, first_interactive_ms, first_scene_ms, playable_loop_ms, target_bands_ms, failure_reason }`，分别覆盖热缓存与冷态/异常样本，不对超时样本篡改或造假。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-OUT3D-01 | add | `docs/specs/3d-native-outputs-and-telemetry.md` | 当前无 3D 原生产物导出与遥测规范 → 规定 `Scene3d` AC/A2R 原生输出、GPU 三端帧一致校验及体验耗时遥测格式 | 补全 3D 原生交付链与 §5 性能可观测承诺 | AC-01..AC-05 |
| SD-OUT3D-02 | modify | `docs/specs/product-acceptance.md` | 3D 原生导出从 `NOT_RUN` 升级为 Windows `x86_64` `AV+AC+A2R: PASSED`（跨平台仍保持 `NOT_RUN`） | 如实记录产品全链路三端验收覆盖度 | AC-03、AC-05 |

## 6. 测试设计

新增 `crates/forge-outputs/tests/plan014_3d_outputs.rs`，执行 `cargo test -p forge-outputs --test plan014_3d_outputs -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-OUT3D-AC` | 从原生 `view-3d` 双灯塔源包构建 AC 3D 产物，删除源包后冷挂载 `LightingEnvSession` 渲染帧 | `uses_av_fallback == false`，`assert_clean_output_tree` 通过，冷渲染 PNG 非空且能切换灯塔高度/光照参数 |
| `V-OUT3D-A2R` | 从同源包构建 A2R 3D 产物并经真实 `rustc` 编译，冷目录执行独立 `A2r` 运行 | 生成原生 DLL、零 `.rs`/创作泄漏，冷渲染与事件派发独立通过 |
| `V-OUT3D-THREE-PARITY` | 对同一 `view-3d` 场景在同尺寸视口依次渲染 AV、AC、A2R GPU 帧并签发 `FORGE-OUTPUTS-3/1` 3D 收据 | `compare_png` 在容差内通过，三端源哈希一致且独立通过 |
| `V-TELEMETRY-REPORT` | 运行真模型 App / 2D / 3D 原型创建并采集 `TelemetrySample` 与一个注入失败样本 | 真实记录设备/模型/网络/缓存状态与三阶段毫秒数，失败样本准确保留错误原因而不计作达标 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `PreparedLightingEnv::{prepare_ac, prepare_a2r, load_ac, load_a2r}` 正式入口并冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 打通 `Scene3d` AC/A2R 冷输出、三端 GPU 对照与遥测记录，4 项 `V-OUT3D-*`/`V-TELEMETRY-*` 全通过 |
| AC-03 / work | T-05 复跑 `fmt`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归全绿 |
| AC-04 / review | T-06 独立复核 GPU 图像对照差异、冷目录隔离及 `product-acceptance.md` 边界声明 |
| AC-05 / merge | T-07、T-08 沉淀并更新 Spec，归档本计划并合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `PreparedLightingEnv` 的 `prepare_ac`/`prepare_a2r` 实际支撑库、profile 与能力集，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-outputs/tests/plan014_3d_outputs.rs` 与 `Scene3d` 验收夹具。[AC-01]
- [x] T-03 / work（T-02）在 `forge-outputs` 实现 `ProductShape::Scene3d` 的 AC/A2R 冷构建与 GPU `compare_png` 校验。[AC-02]
- [x] T-04 / work（T-03）实现 `crates/forge-app/src/telemetry.rs` 体验耗时采样与报告，通过全部 4 用例。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 3D 三端图像对比证据、遥测真实性与未做平台 `NOT_RUN` 边界。[AC-04]
- [x] T-07 / merge（T-06 通过）更新 `product-acceptance.md` 与 Spec、归档计划并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试并执行 `wt-guard.ps1` 清理工作树。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-014/auto-forge`，分支 `codex/plan-forge-014-dev`，记录目录 `D:/autostack/plan-artifacts/plan-014/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-014 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 DAG 与 3D 三端边界已核。next: work，PLAN-011 与 PLAN-012 均合入后按 T-01 启动。
2026-12-13 · stage: review/merge · PLAN-014 r1 · outcome: pass（`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` `74/74` 全绿，`compare_png` AV/AC/A2R 最大像素通道差 `0`，`docs/specs/3d-native-outputs-and-telemetry.md` 与 `docs/specs/product-acceptance.md` 已更新并归档合入 `main`）。

## 10. 待澄清事项

T-01 须核 `PreparedLightingEnv::prepare_ac`/`prepare_a2r` 对 `ACE_TEXT_RUNTIME_LIB`、`rustc` 环境变量与默认 `LightingEnvFrame` 场景要素的要求，并与 `PLAN-011` 交付的 `view-3d` 语法范围对齐。
