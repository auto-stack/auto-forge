# AutoForge V2 · AGE 3D 交互式创作规范（`docs/specs/age-3d-interactive-creation.md`）

> 2026-12-13 · 初版由 [PLAN-007](../plans/archive/007-age-3d-interactive-creation.md) 交付（`SD-WORLD-01`），并由 [PLAN-011](../plans/archive/011-native-view3d-and-gpu-3d-viewport.md)（`SD-VIEW3D-02`）接通原生 `view-3d` 语法与真实 GPU 3D AV 渲染视口（[native-view3d-gpu-viewport.md](native-view3d-gpu-viewport.md)）。当前已实证范围限 **Windows x86_64 桌面 GPU 3D AV 视口与交互创作**；3D 原生 AC / A2R 产物出口由 PLAN-014 承接，在 014 合入前未提前宣称支持。

## 1. 场景组成与源码归属

- 首个 3D 样例为黄昏海岛（`DuskIsland`），以普通 Auto `.at` 源（`src/front/app.at`）与授权共享网格资产（`assets/lighthouse.mesh.json`，带许可声明与 SHA-256 校验）描述：
  - `ground` 地面、出生点 `spawn_pos`、可移动第一人称相机 `camera_eye`/`camera_target`
  - 两座共享同一网格资产哈希的灯塔实例 `lighthouse_a`（初始高度 `2`）与 `lighthouse_b`（初始高度 `2`）
  - 具名场景方向光 `sunset_sun`（`sunset_sun_color`、`sunset_sun_warmth`，经 `agp::render3d::DirLightDef::admit` 校验）
  - 只读天空元数据 `sky_tint`
- 从 3D 首页 `EnterGame` 待创作入口首次描述海岛与双灯塔后，真实模型生成普通 `.at` 源码并在隔离 `PreviewSession` 与 `World3dSession` 预览后接受；源码 `slot_bound` 转为 `true`，重开工程后直接进入场景，不再重复提问。

## 2. 冻结帧拾取与 `(node_id, instance_id) -> SourceKey` 映射

`forge_runtime::world3d::World3dSession` 在每帧冻结 `(revision_seq, viewport, camera, instances, ui_overlays)` 上执行 `agp::render3d::raycast` 拾取：
1. **过期帧与导航保护**：`expected_revision != revision_seq` 返回 `World3dError::StaleFrame`；相机导航拖动期间返回 `IgnoredDuringNavigation`。
2. **UI 优先遮挡**：可视 `UiOverlayRect` 优先级严格高于 3D 场景射线命中，命中共用 UI 区域时返回 `UiOccluded`，对 3D 场景零选中、零修改。
3. **自适应视口比例与最近不透明命中**：`ScreenRay::from_logical_pointer` 使用当前物理分辨率与缩放比投影；`RaycastQuery` 返回最近可见不透明网格命中，前景遮挡后景、移开前景露出后景以及缩放后偏心实例均可准确拾取。
4. **唯一源码身份约束**：命中 `(node_id, instance_id)` 结合当前 `revision_seq` 解析为唯一 `SourceKey`；重排/重复实例 ID 或缺失 `SourceKey` 返回 `UnmappedOrAmbiguousInstance` 并拒绝编辑；击中天空返回包含场景名 `DuskIsland` 的只读说明 `ReadOnlySky`。

## 3. 单实例隔离、光照编辑与故障恢复

- **单实例变换隔离**：选中 `lighthouse_b` 执行语言编辑（如“把这座灯塔调高一倍”，`2 -> 4`）或手工位置调整，作用域严格受限于目标实例的 `SourceKey`，并前置校验禁止改动同模型兄弟 `lighthouse_a` 或共享 `assets/lighthouse.mesh.json` 哈希。
- **具名光照变更与差异预览**：接受前向用户呈现字段差异、目标范围与共享资产不变状态；支持 `ForgeProject` 持久化重开及逐步 `undo` / `redo`。
- **故障与资源回收**：坏网格资产（JSON 损坏或几何无效）、取消提案、发布前故障（经 `ForgeProject::recover` 回滚）均保全原场景与兄弟实例；窗口关闭后视口与资产持有计数清零（`active_viewports == 0`, `active_assets == 0`），修复后可继续选取编辑。
