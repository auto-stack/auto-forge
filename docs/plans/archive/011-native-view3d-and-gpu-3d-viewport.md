---
plan_id: PLAN-011
status: completed
feature_name: AutoForge Native view-3d · 原生 3D 场景解析、GPU 实时渲染与同帧拾取
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-010]
supersedes_spec_components: [docs/specs/age-3d-interactive-creation.md]
new_spec_components: [docs/specs/native-view3d-gpu-viewport.md]
touched_goals: []
---

# PLAN-011 · Native `view-3d` · 原生 3D 场景解析、GPU 实时渲染与同帧拾取

## 0. 变更摘要

2026-12-13 · Wave 2 新计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

升级第一波中基于 `widget App` 模型字段的 3D 代理表达，让 `LanguagePort` 与 `forge-runtime` 直接编译并验证原生 AGE `view-3d` 语法（`camera3d`、`directionalLight`/`pointLight`、`primitive3d` 等），驱动真实 `wgpu` GPU 3D 渲染管线（`LightingEnvSession` / `MeshPipeline`），并保证 `agp::render3d::raycast` 射线拾取与实际 GPU 渲染帧的相机及变换严格同步。

## 2. 架构方案

原生 `.at` 源（`node Scene { view-3d { ... } }`）→ `LanguagePort` (`compile_age_package` `view-3d` profile) → `forge-runtime::view3d_gpu::View3dGpuSession`（挂载 `LightingEnvSession` / `SurfaceRuntime` + `GpuDevice`）→ 真实 GPU 帧渲染与离屏 PNG → 同步冻结帧相机与实例表 → `agp::render3d::raycast` → `(node_id, instance_name) -> SourceKey` 编辑。

## 3. 技术栈

Windows `x86_64`、`ace-core` (`age_package` / `view-3d`)、`autographics-auto-driver` (`LightingEnvSession`, `PreparedLightingEnv`)、`agp` (`GpuDevice`, `SurfaceRuntime`, `render3d::raycast`, `capture_png`)。不另造 3D 解析器或着色器。

## 4. 需求分析与背景调查

依据 [V2 架构 §6](../design/architecture.md#6-创作会话与职责)、[路线图 011](../strategy/roadmap.md)。参考 `../auto-ui/crates/autographics-auto-driver/src/lighting_env_scene.rs` 与 `tests/plan170_w1_three_backend_parity.rs` 中的 `view-3d` 语法与 `LightingEnvSession::mount` / `step` / `resize` / `close` 接口。第一波 `PLAN-007` 已验证 `raycast` 与单实例 `SourceKey` 隔离语义，但画面与语法尚停留在代理字段阶段，本计划将其落地为真正的 `view-3d` GPU 创作视口。

## 5. 详细设计

1. **`LanguagePort` 支持 `ProjectProfileKind::View3d`（`crates/forge-runtime/src/language.rs`）**：
   - 自动识别含 `view-3d` 节点的工程并提取 `camera3d`、光源（`directionalLight` / `pointLight`）与带独立实例名称的 `primitive3d` 节点及其 `SourceKey` 源码 span。
2. **`crates/forge-runtime/src/view3d_gpu.rs`**：
   - 封装 `View3dGpuSession`，通过 `PreparedLightingEnv::prepare_av`（或驱动公开 AV `LightingEnvSession::mount`）挂载到 `SurfaceRuntime` 与 `GpuDevice` 上，提供：
     - `render_frame_png(width, height)`：真实执行 GPU 帧渲染并导出 RGBA PNG 与 SHA-256 摘要；
     - `pick_at_logical_point(pos, revision_seq)`：以与最近渲染 GPU 帧完全一致的 `Camera3d` 投影、视口分辨率及实例世界矩阵运行 `agp::render3d::raycast`，返回对应 `.at` `SourceKey`；
     - `apply_lighting_or_instance_update(...)` & `close(runtime)`：在关窗或卸载时确定性回收 `SurfaceRuntime` 与 GPU 资源。
3. **接入 Studio 视口（`forge-studio`）**：当工程为 `ProjectProfileKind::View3d` 时，`auto-forge.exe` 主视口直接呈现该真实 3D GPU 画面。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-VIEW3D-01 | add | `docs/specs/native-view3d-gpu-viewport.md` | 007 仅以 `widget App` 字段代理 3D → 原生 `view-3d` 语法与真实 GPU 渲染视口严格同帧驱动 `raycast` 与 `SourceKey` 编辑 | 实现真正的 AGE 3D 所见即所得编辑 | AC-01..AC-05 |
| SD-VIEW3D-02 | modify | `docs/specs/age-3d-interactive-creation.md` | 更新支持域边界，说明 `view-3d` GPU AV 视口已接通，仍仅限桌面 Windows `x86_64` | 保持规格文档与真实交付一致 | AC-05 |

## 6. 测试设计

新增 `crates/forge-runtime/tests/plan011_view3d_gpu.rs`，执行 `cargo test -p forge-runtime --test plan011_view3d_gpu -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-VIEW3D-COMPILE-RENDER` | 构建含 `ground`、`lighthouse_a`、`lighthouse_b` 与 `pointLight`/`directionalLight` 的原生 `view-3d` `.at` 源并挂载 `View3dGpuSession` | `LanguagePort` 识别 `View3d`；真实 GPU 渲染产出非空、非纯黑 PNG 并含有效像素方差 |
| `V-VIEW3D-PICK-SYNC` | 调整窗口宽高比并移动相机后点击 `lighthouse_b` 屏幕投影位置；再用 UI 覆盖区域遮挡 | 同帧 GPU 投影命中 `lighthouse_b` 返回唯一 `SourceKey`；UI 遮挡或空白天空点击拒绝修改场景 |
| `V-VIEW3D-EDIT-GPU-DIFF` | 将 `lighthouse_b` 的 `scale.y` 从 `2.0` 改写为 `4.0`（保持 `lighthouse_a` 不变）并重绘 GPU 帧 | GPU 渲染帧 PNG 像素发生可测量变化，`lighthouse_a` 源码 span 与共享参数未变 |
| `V-VIEW3D-FAIL-RELEASE` | 注入非法 `view-3d` 语法并执行打开→渲染→关闭多轮循环 | 非法源码返回明确诊断不破坏上一帧；关闭后 `LightingEnvSession` 与 GPU 资源归还无残留 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `LightingEnvSession` 的公开 AV 入口与 `view-3d` 编译接口，T-02 建立夹具与测试 |
| AC-02 / work | T-03、T-04 实现 `LanguagePort::View3d` 与 `View3dGpuSession`，4 项 `V-VIEW3D-*` 全通过 |
| AC-03 / work | T-05 在 `forge-studio` 接线确认并复跑 `fmt`、`clippy` 与全工作区回归 |
| AC-04 / review | T-06 独立复核 GPU 渲染截图、同帧拾取精度与资源回收 |
| AC-05 / merge | T-07、T-08 更新 Spec、归档并合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `autographics-auto-driver::lighting_env_scene` AV 准备与挂载签名，记入 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）设计双灯塔海岛原生 `view-3d` 示例 `.at` 源并建立 `tests/plan011_view3d_gpu.rs`。[AC-01]
- [x] T-03 / work（T-02）在 `language.rs` 实现 `ProjectProfileKind::View3d` 解析与实例/光源 `SourceKey` 提取。[AC-02]
- [x] T-04 / work（T-03）实现 `view3d_gpu.rs` 真实 GPU 渲染、截图与同帧 `raycast` 同步，打通 `V-VIEW3D-*` 4 用例。[AC-02]
- [x] T-05 / work（T-04）接入 `forge-studio` 并在 `auto-forge.exe --smoke-frames` 中验证 3D 视口，复跑 `fmt`/`clippy`/全量测试。[AC-03]
- [x] T-06 / review（T-05 停写）独立复核真 GPU PNG 差异、单实例隔离与关闭回收。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀与更新 Spec、归档计划并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试并执行 `wt-guard.ps1` 清理工作树。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-011/auto-forge`，分支 `codex/plan-forge-011-dev`，记录目录 `D:/autostack/plan-artifacts/plan-011/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: closeout · PLAN-011 r1 · outcome: pass。`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`plan011_view3d_gpu`（`4/4`）、`plan010_studio`（`5/5`）与全工作区 `62/62` 全部通过；已解决 §10 待澄清项，沉淀 [native-view3d-gpu-viewport.md](../../specs/native-view3d-gpu-viewport.md) 并更新 [age-3d-interactive-creation.md](../../specs/age-3d-interactive-creation.md)。

## 10. 待澄清事项

T-01 须核实 `PreparedLightingEnv` 是否暴露公开 AV/纯无 AC 编译路径（若目前仅提供 `prepare_ac`/`prepare_a2r` 或需要 AV 编译封装，需在 `t01-freeze.md` 明确，绝不在未核接口前臆造）。
