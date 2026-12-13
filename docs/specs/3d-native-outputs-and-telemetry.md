# 3D 原生产物三端闭环与体验基线规范（SD-OUT3D-01）

- **状态**：已实施并合入 `main`（`PLAN-014`，Windows `x86_64` 实证）
- **核心模块**：
  - `forge_outputs::{ProductShape::Scene3d, scene3d::{Scene3dColdRunner, Scene3dParityReport, verify_scene3d_three_backend_parity}}`
  - `forge_app::telemetry::{TargetBandsMs, TelemetrySample, TelemetryReport, TelemetryCollector}`

## 1. `ProductShape::Scene3d` 原生导出与冷隔离运行

1. `load_verified_package_sources` 检测包含 `view-3d` 的源包并归类为 `ProductShape::Scene3d`；与所有导出共用 `validate_pre_export_gate` 安全门禁（禁止 `.forge/`、`.rs`、凭证字符串或未绑定创建槽泄漏）。
2. **AC 出口**（`build_ac_output`）调用 `PreparedLightingEnv::prepare_ac` 生成原生 `ac.mod/1` 模块并清理构建中间目录；**A2R 出口**（`build_a2r_output`）经真实 `rustc` 调用 `PreparedLightingEnv::prepare_a2r` 编译原生 `a2r.mod/1` DLL，并清理所有 `.rs`/`.exp`/`.lib`/`.pdb` 侧文件。两者的清单均强制 `uses_av_fallback == false`。
3. `Scene3dColdRunner::{open_ac, open_a2r}` 仅消费隔离产物目录（原始源码包删除后独立运行），经 `assert_clean_output_tree` 校验后加载原生模块并挂载 GPU `SurfaceRuntime` 渲染帧与派发消息。

## 2. 三端 GPU 像素一致校验（`FORGE-OUTPUTS-3/1` 3D 扩展）

`verify_scene3d_three_backend_parity` 对同一 `view-3d` 源包在同尺寸视口（`160x120`）与同机位下依次运行 AV、冷 AC 与冷 A2R，并在初始帧及派发消息＋时间推进后分别采集 PNG，调用 `agp::renderer::capture::compare_png` 要求：
- 全部帧非空白（像素具备有效方差）；
- 四组跨后端像素最大通道差 `max_diff <= 1`（实测 `init(ac=0, a2r=0)`, `post(ac=0, a2r=0)`）；
- 事件前后参考帧存在可见状态响应（`initial_vs_post_event_diff > 0`）；
- 三端源哈希与 `OutputManifest` 全部一致并签发 `FORGE-OUTPUTS-3/1` 收据。

## 3. 体验耗时遥测基线（`forge.telemetry/1`）

1. `TargetBandsMs` 默认基线：`first_interactive_max_ms = 3000`、`first_scene_max_ms = 10000`、`playable_loop_max_ms = 30000`。
2. `TelemetrySample::from_measurements` 如实记录 `project_kind`、`device`、`model`、`network_mode`、`cache_state`、三阶段实测毫秒数与可选 `failure_reason`；任何存在 `failure_reason` 或超时样本的 `meets_target_bands` 恒为 `false`。
