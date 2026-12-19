# SD-SKYBEACON-01 · 独立 3D `.exe` 冷运行器与「SkyBeacon」实战规范

> PLAN-046 更新。默认画面、物理时钟和 3D 交付入口以[产品界面和独立运行规范](clean-product-surfaces.md)为准，以下保留历史验收记录。

> `PLAN-042` 规范沉淀 · 2026-12-17 · 将 `forge-studio` 中已验证的 3D AABB 物理碰撞、平滑第三人称跟随相机、水晶/巡卫/检查点/灯塔玩法循环、动态 3D VFX/SFX 与高对比 Play HUD 同源下沉至 `forge-outputs` 打包契约与零创作依赖的 `forge-player.exe` 冷启动运行器，并通过「SkyBeacon（浮空灯塔遗迹 3D 探险）」中文+空格导出实战完成端到端验收。

## 1. 3D 玩法打包契约（`crates/forge-outputs`）

- **`BundleGameplay3d` 与 `BundleCollider3d`**（`crates/forge-outputs/src/bundle.rs`）：
  - `StandaloneBundleManifest` 新增 `gameplay_3d: Option<BundleGameplay3d>`（含 `gameplay_path` 与静态场景 `colliders: Vec<BundleCollider3d>`，每条记录 `name`、`min`、`max`、`is_solid`）。
  - `copy_and_detect_gameplay_3d()` 在导出阶段同步工程内的 `assets/gameplay/*.json` 与 `assets/audio/*.wav`，并调用 `LanguagePort::verify_project` 提取 `ColliderBox3d` AABB 写入 manifest，使冷运行器脱离源码与 `AutoVM` 即可恢复静态台面与障碍碰撞。
  - 继续遵循 `SD-WINUX-01` ASCII 临时中转打包规则，保障 `"导出 成品/SkyBeacon 浮空灯塔"` 等含中文与空格的 Windows 输出路径零损坏导出，且导出包校验零 `.forge/` 与源码泄露。
- **编辑器专有属性剥离**（`crates/forge-outputs/src/scene3d.rs`）：
  - `strip_editor_only_view3d_props()` 在 `scene3d_source_pairs` 与 `forge-player` 加载前剥离仅编辑器交互所需的 `pickable:` 属性行，兼容 `AssetProfile::LightingEnv` 能力边界并保持 Studio 内 `.at` 源文件的 Gizmo 拾取完整。

## 2. 零禁用依赖 3D 冷运行器（`crates/forge-player`）

- **依赖边界**：`cargo tree -p forge-player --depth 1` 仅包含 18 个直接依赖（`ace-av`、`ace-av-core`、`ace-core`、`ace-native`、`agp`、`auto-ui-compiler`、`autographics-auto-driver`、`glam`、`gltf`、`iced`、`iced_wgpu`、`image`、`libloading`、`serde`、`serde_json`、`sha2`、`thiserror`、`winit`），严格保持零 `forge-*`、零 `ureq`、零 `auto-lang-cli`。
- **同源 3D 物理与玩法模块**（`crates/forge-player/src/gameplay3d_cold.rs`）：
  - 提供 `ColdPlay3dWorld`、`ColdGameplay3dRuntime`、`upload_dynamic_primitive_meshes()` 与 `build_gameplay_frame()`（`COLD_FIXED_PLAY3D_DT = 1.0 / 60.0`、`COLD_GAMEPLAY3D_SCHEMA = "forge.gameplay3d.v1"`）；
  - 实现重力/跳跃/土狼时间/台阶攀爬/AABB 滑动碰撞/坠落检查点复位、第三人称鼠标旋转跟随相机、水晶收集、巡卫往返与受击无敌帧、全水晶解锁灯塔通关、`R` 键重开、动态点光源/天空雾效氛围切换以及角色/水晶/守卫/灯塔/粒子爆发网格实例合成。
- **HUD 叠层与窗口/离屏双模渲染**（`crates/forge-player/src/{main.rs, runtime_ui.rs}`）：
  - `Scene3dHudOverlay` 通过透明 `IcedSurface`（`IcedSurface::new`）与 `PortalQuadPipeline` 在 3D 渲染目标之上叠绘关卡标题、`HP`、`Relics`、`Score`、状态提示与居中的 `VICTORY!` / `GAME OVER` 横幅，在 `winit` 窗口模式与 `--smoke-frames` 离屏脚本模式统一呈现。
  - `Scene3dBackend` 接管 `BundleGameplay3d` 初始化、键盘（`WASD`/`Space`/`R`）与 `--input-script` 帧区间脚本回放、`AudioEngine` SFX、`--verify` 与 `--report` 中的 `gameplay_summary` 输出；未携带 `gameplay_3d` 的纯展示 `Scene3d` 保持原有逻辑不变。

## 3. Studio 一键 3D 导出与「SkyBeacon」端到端闭环

- **导出落盘同步**（`crates/forge-studio/src/studio_app.rs`）：`start_export_bundle_async` 在 `View3d` 形态下先将 `gameplay3d_studio` 当前关卡文档落盘至 `DEFAULT_GAMEPLAY3D_REL` 并同步 `assets/audio/*`，确保 Studio 关卡微调结果即时进入独立导出包。
- **端到端验证**（`crates/forge-studio/tests/plan042_skybeacon_3d_showcase.rs`）：串联 Launcher 一句话中文 Prompt 生成 → Studio `Create` 校验 → `3D Gameplay & Atmosphere Studio` 保存 → Studio `Play` → 导出至 `"导出 成品/SkyBeacon 浮空灯塔"`（`Self-check PASS`、`gameplay_3d`、`>= 6` 碰撞体、零 `.forge`/源码泄露）→ 冷启动 `skybeacon.exe`（`Relics 1/3 | Score 250` → 集齐 3 枚水晶解锁 `beacon_pedestal` 触发 `Relics 3/3 | Score 1500 | VICTORY!` → `R` 重置回 `HP 3/3 | Relics 0/3 | Score 0`），并完成 5 张实机 PNG 视觉验收与 App/2D/3D 三栖全回归。
