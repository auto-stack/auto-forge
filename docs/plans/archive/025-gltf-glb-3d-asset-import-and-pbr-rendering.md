---
plan_id: PLAN-025
status: done
feature_name: AutoForge glTF / GLB 3D Asset Import & PBR Rendering · glTF/GLB 3D模型导入、PBR纹理渲染与独立运行器支持
author: [Codex]
created_at: 2026-12-14
updated_at: 2026-12-14
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-011, auto-forge/PLAN-018, auto-forge/PLAN-024]
supersedes_spec_components: []
new_spec_components: [docs/specs/gltf-3d-assets.md]
touched_goals: []
---

# PLAN-025 · glTF / GLB 3D Asset Import & PBR Rendering

## 0. 变更摘要

2026-12-14 · Wave 3.6 第 2 步，r1。打通标准 `.glb`/`.gltf` 3D 模型与 PBR 贴图在 Asset Workbench 的校验导入、Studio `View3dGpuSession` 渲染拾取以及独立 `forge-player.exe` 冷运行。

## 1. 目标

让创作者可以从本地导入带材质和纹理贴图的 `.glb`/`.gltf` 3D 资产，直接绑定并替换为 `view-3d` 场景中的可拾取/可拖拽 3D 对象，并在导出后的独立 `forge-player.exe` 中原样渲染。

## 2. 架构方案

1. `forge-runtime::gltf_asset`：利用 `Cargo.lock` 已锁定的 `gltf = "1.4"`，编写统一 `.glb`/`.gltf`（含内嵌图片/data-URI）PBR 解码器，输出 `agp::assets::{ModelData, MeshData, MeshVisual, ImageData}`（法线自动补算、节点变换烘焙、BaseColor/Normal/MetallicRoughness/Emissive 纹理映射），严守 `forge-player` 零禁用 crate。
2. `forge-app::assets` & `forge-studio`：`AssetKind::Glb` + `AssetWorkbench` 校验有效 glTF/GLB（拒绝损坏/空文件）；`Workbench -> Assets` 增加 `GLB` 类型切换、`*.glb;*.gltf` 文件框过滤与 `Insert 3D` 一键将 `primitive3d` + `// @glb <name> <assets/...>` 写入 `src/main.at`。
3. `forge-runtime::view3d_gpu` & `forge-player`：解析 `// @glb <instance> <rel_path>` 或同名 `assets/<instance>.glb` 绑定，从工程资产加载并上传 `ModelData` 到 `MeshStore` + `LightingEnvFrame`，保持原生位置/Inspector/Raycast/3D Gizmo 一致，并通过 `forge-outputs`（已携带 `assets/*`）无缝进入独立 `.exe` 冷运行。

## 3. 技术栈

`gltf 1.4`（已锁定）、`forge-app`、`forge-runtime`、`forge-studio`、`forge-outputs`、`forge-player`（零 `forge-*`/`ureq`/`auto-lang-cli`）。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-GLTF3D-01 | add | `docs/specs/gltf-3d-assets.md` | 此前仅支持过程几何与 `MeshJson` → 规定 `AssetKind::Glb` 验证导入、`view-3d` `@glb` 声明式绑定、PBR 纹理渲染与 `forge-player` 同源解码契约 | 使 3D 创作可引入真实外部网格与材质资产 | AC-01..AC-05 |

## 4. 测试设计

新增 `crates/forge-studio/tests/plan025_gltf_3d_assets.rs` 与 `crates/forge-outputs/tests/plan025_gltf_player.rs`（程序化生成标准带 UV 与嵌入式 PNG 贴图的自包含 `.glb` 字节，无二进制污染）：
- `v_gltf_import_validates_rejects_corrupt_and_hot_reloads`: 校验拒绝损坏字节、成功导入有效带贴图 `.glb`、一键插入 `view-3d` 场景并重新加载渲染（支持 `Undo`）。
- `v_gltf_pbr_textured_render_pick_and_gizmo_edit`: 渲染含 PBR `.glb` 模型的 3D 场景，验证非均匀像素渲染、同帧射线拾取以及 3D Gizmo 拖拽位置写回。
- `v_gltf_standalone_bundle_export_and_cold_player_render`: 导出独立 `.exe` 目录后用真实 `forge-player.exe --smoke-frames` 冷运行并断言导出目录含 `.glb` 且玩家渲染帧清晰、`cargo tree -p forge-player` 零禁用依赖。

## 5. 验收标准与执行步骤

- [x] T-01 / work（前置）核 `gltf 1.4` 在 `--offline` 下无新 `Cargo.lock` 冲突且 `forge-player` 零禁用 crate，冻结至 `t01-freeze.md`。
- [x] T-02 / work（T-01）实现 `forge-runtime::gltf_asset` 与 `AssetKind::Glb` 校验导入。
- [x] T-03 / work（T-02）打通 `View3dGpuSession`、`Workbench -> Assets` `Insert 3D` 与 `forge-player` `.glb` 渲染。
- [x] T-04 / work（T-03）编写并跑通 `plan025_gltf_3d_assets` 与 `plan025_gltf_player`。
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 与回归测试。
- [x] T-06 / review（T-05）独立核查损坏 GLB 零落盘与授权 `assets/` 隔离。
- [x] T-07 / merge（T-06）沉淀 `gltf-3d-assets.md`、更新台账并 `--no-ff` 合入 `main`。
- [x] T-08 / merge（T-07）`wt-guard.ps1` 清树并归档本计划。

## 6. 复审记录

2026-12-14 · stage: new · PLAN-025 r1 · outcome: pass（规划静态检查）。
2026-12-14 · stage: done · PLAN-025 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`plan025_gltf_3d_assets` `2/2`、`plan025_gltf_player` `1/1`、`forge-runtime`/`forge-app`/`forge-outputs`/`forge-studio` 全量回归通过；沉淀 `docs/specs/gltf-3d-assets.md`）。
