# SD-PHYS3D-01 · 3D 角色控制器、AABB 物理碰撞与跟随相机规范

> `PLAN-039` 规范沉淀 · 2026-12-17 · 确立原生 `view-3d` GPU 管线在 `Play` 模式下的 60Hz 角色运动控制、静态场景 AABB 碰撞提取与滑动解析、第三人称跟随相机及 Edit/Play 状态隔离标准。

## 1. 3D 角色控制与 AABB 碰撞引擎（`forge-runtime::physics3d`）

- **`ColliderBox3d` 场景自动抽取**：`extract_colliders_from_scene(obs)` 遍历 `ObservedLightingEnvScene.procedural.primitives`（跳过 `view_space: true` 相机空间挂件），根据 `box` / `plane` / `cylinder` / `cone` / `sphere` / `capsule` / `torus` 尺度与欧拉旋转自动计算出世界空间轴对齐包围盒（`transparent: false` 标记为 `is_solid: true`）。
- **`Play3dWorld`（`FIXED_PLAY3D_DT = 1.0 / 60.0`）**：
  - `from_observed_scene(obs)` 自动选取面积最大且顶面处于地面高度范围的实体作为地面并搜索安全无遮挡的出生点 `spawn_pos`；
  - `step_fixed(dt, move_input, jump_pressed)` 执行 60Hz 固定步长子迭代：相机视角平面基向量转换（`forward = [-sin(yaw), -cos(yaw)]`，`right = [cos(yaw), -sin(yaw)]`）、重力积分与土狼时间（`coyote_secs = 0.12`）跳跃、X→Z→Y 分轴 AABB 碰撞与台阶爬升（`step_height = 0.42`）、沿墙平滑滑动，以及跌出 `fall_y_limit` 自动安全复位；
  - `hero_visuals()` 确定性产出主角动态渲染实例（接触阴影圆盘、胶囊躯干、球形头部及朝向护目镜指示块）。

## 2. `View3dGpuSession` 动态批次叠层（`forge-runtime::view3d_gpu`）

- 在 `open_project_with_gpu_and_assets` 与 `reload_project_with_assets` 时预上传可复用的基础动态网格键（`Box`、`Sphere`、`Cylinder`、`Capsule`、`Torus`），通过 `set_dynamic_visuals(Vec<DynamicVisual3d>)` 与 `clear_dynamic_visuals()` 注入 `LightingEnvFrame.batches` 末尾渲染。
- 动态实例不修改 `.at` 源码、不污染 `FrozenView3dFrame.instances`，完整保留 `Edit` 模式下既有 GLB 材质、拾取同步与 XYZ 轴向 Gizmo 行为。

## 3. Studio `Play` 模式接入、跟随相机与状态隔离（`forge-studio`）

- **全双工键盘与相机联动**：进入 `Play`（工具栏或 `F5`）初始化 `Play3dWorld` 并快照编辑态相机（`pre_play_3d_camera`）；`RedrawRequested` 与 `StudioScriptAction::StepPlay` 推进 `step_play_3d_frame` 并同步 `play_3d_dynamic_visuals` 与第三人称阻尼跟随相机（`camera_eye`, `camera_target`），右键拖拽旋转视角（`orbit_camera`）、滚轮缩放（`zoom_camera`）、`R` 键一键复位。
- **高对比 HUD 与 F3 调试叠层**：`ProductSurfaceUi` 对 `ProjectProfileKind::View3d` 保持 `Color::TRANSPARENT` 背景并在 `Play` 模式下通过高对比暗色半透明徽章展示 `play-3d-hud` 与 `F3` `play-3d-debug`（FPS、位置、速度与碰撞体计数）。
- **严格隔离与干净复原**：`Play` 中左键路由返回 `ProductSurface` 并禁用 3D Gizmo；按 `Escape` / `F5` 或点击 `Create`/`Edit` 切出 `Play` 时清除 `play_3d_world` 与动态批次，并将 `View3dGpuSession` 相机精准确认复原至进入 `Play` 前的 `(eye, target)`。
