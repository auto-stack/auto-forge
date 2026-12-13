---
plan_id: PLAN-022
status: done
feature_name: AutoForge Rich Product Rendering & Audio · 富控件树渲染、2D精灵贴图、音频播放与3D独立玩家交互
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-019, auto-forge/PLAN-020]
supersedes_spec_components: []
new_spec_components: [docs/specs/rich-product-rendering.md]
touched_goals: []
---

# PLAN-022 · Rich Product Rendering, Sprites, Audio & Interactive 3D Player · 富控件树渲染、2D精灵贴图、音频与3D交互

## 0. 变更摘要

2026-12-13 · Wave 3.5，r1。将 Studio 与独立 `forge-player.exe` 的产品呈现从简化摘要/纯色块升级为：真实 `.at` 控件树与输入框布局、2D PNG 精灵纹理绘制、真实 OGG/WAV 音频播放、3D 独立运行器相机/交互事件与 `--send`，以及任意用户 2D 节点名泛化发现。

## 1. 目标

让用户在 Studio 创作和导出 `.exe` 运行时看到真正完整的 App 控件交互、带贴图的 2D 游戏精灵与可听音效、以及可旋转视角和触发事件的 3D 独立成品，不再局限在 `Counter` 单按钮、`Scout`/`Lantern` 硬编码名或固定相机预览。

## 2. 架构方案

1. `forge-runtime::language` 提取真实控件树与状态绑定 + 2D 节点自动发现（不再硬编码 `"Scout"` / `"Lantern"`）；
2. `iced` 启用 `"image"` 特性 + `agp::audio::AudioEngine`：Studio `ProductSurfaceUi` / `Canvas2dProgram` 与 `forge-player::PlayerIcedUi` / `PlayerCanvas2d` 共用轻量精灵图像解码（`assets/*.png`）与音频触发播放（并在 `Workbench -> Assets` 增加音频试听）；
3. `forge-player` `Scene3d` 窗口加入 WASD/鼠标拖拽相机控制、按键事件转发及 `--send <msg>` CLI 交互验证。

## 3. 技术栈

Windows `x86_64`、`iced` 0.14 (`canvas`, `image`)、`agp::audio` (`kira` 0.9.6 + `symphonia`)、`forge-runtime`、`forge-studio`、`forge-outputs`、`forge-player`（保持零 `forge-*`/`ureq`/LLM）。

## 4. 需求分析与背景调查

依据 [独立窗口规范](../specs/windowed-standalone-player.md) 与 [实时视口规范](../specs/desktop-live-viewports.md)。当前 `ProductSurfaceUi` 与 `PlayerIcedUi` 把多按钮/输入框折叠为单一按钮和文本拼接；2D 仅绘矩形而未使用工程 `assets/*.png`；音频资产校验可导入但尚无真实播放；`forge-player` 与 `forge-outputs` 中存在 `node == "Scout"` / `"target"` 假定。

## 5. 详细设计

1. **App 富控件渲染与原生多按钮/输入框支持**：
   - `ProductSurfaceUi` 与 `PlayerIcedUi` 按 `VerifiedWidgetElement`（`row`/`col` 分组、`text`、`input`/`text_input` 与真实绑定 `model` 值、`button` 列表与独立 `onclick_msg`）渲染交互式 UI，允许在同一应用内输入草稿并点击多个不同业务按钮（如 `Notes` 添加、筛选、复位）。
2. **2D 精灵贴图绘制与任意节点名泛化**：
   - 在 `forge-studio` 与 `forge-player` 的 `iced` 依赖启用 `"image"` 特性，加载工程 `assets/*.png` 为 `iced::widget::image::Handle`（或已加载纹理瓦片）；`Canvas2dProgram` 与 `PlayerCanvas2d` 将带贴图资源（如 `atlas.png`）的 2D 节点绘制为真实图像精灵，并在缺乏贴图时回退几何着色。
   - 泛化 [crates/forge-runtime/src/topdown.rs](file:///D:/autostack/auto-forge/crates/forge-runtime/src/topdown.rs)、[crates/forge-outputs/src/ac.rs](file:///D:/autostack/auto-forge/crates/forge-outputs/src/ac.rs)、[crates/forge-player/src/main.rs](file:///D:/autostack/auto-forge/crates/forge-player/src/main.rs) 的 2D 主/从组件发现：基于 `AgePackageDescription::components` 自动识别主 2D `view-2d` 节点与关联辅助模块，保持 `topdown-2d` 完全兼容的同时支持用户自定义命名（如 `Hero` / `Coin`）。
3. **OGG/WAV 音频播放器集成**：
   - 在 `forge-studio`（含 `Assets` 抽屉 `Play Sound` 试听按钮与 `Play` 模式事件音效）和 `forge-player` 引入 `agp::audio::AudioEngine`（硬件不可用自动 `Silent` 降级，自动化测试使用确定性 `MockBackend` 校验真实解码加载）。
4. **`forge-player` 3D 窗口相机与事件交互**：
   - 独立 `.exe` 运行 `Scene3d` 时支持右键拖拽视角/WASD 移动相机偏移及按键触发场景消息（如 `Space` / `--send Sunset`）并通过 `--smoke-frames --send Sunset` 生成前/后帧差异 PNG 实证。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-RICHRENDER-01 | add | `docs/specs/rich-product-rendering.md` | 当前 App 单按钮折叠、2D 纯色矩形、无音频播放、`Scout` 硬编码、3D 独立运行无输入 → 规定控件树渲染、2D 贴图、Kira 音频、泛化 2D 发现与 3D 玩家输入 | 交付接近真实成品观感与交互的桌面/导出运行体验 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan022_rich_rendering.rs` 与 `crates/forge-outputs/tests/plan022_player_rich.rs`，执行对应集成测试：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `v_rich_widget_multi_controls_and_inputs` | 渲染含多按钮与 `text_input` 的多控件 App，并在 Studio 与 `forge-player` 分别触发多个事件 | 真实呈现全部按钮及输入框，点击不同按钮分别驱动真实状态变更 |
| `v_rich_2d_sprite_and_generic_node_names` | 新建非 `Scout` 命名（如 `Hero` + `Gem`）且引用 `.png` 贴图的 2D 工程，渲染并冷导出 | 成功发现节点、绘制纹理精灵且 `--smoke-frames` 产出含精灵纹理差异的非均匀 PNG |
| `v_audio_ogg_wav_load_and_playback` | 在资产工作台导入有效 WAV/OGG 并触发试听与 `AudioEngine::new_mock` 播放 | 正确解码并触发 `MockBackend` 音频句柄播放，无效音轨不崩盘并报明确错误 |
| `v_player_scene3d_send_and_camera_diff` | 以 `--smoke-frames 2 --send Sunset --smoke-out ...` 运行 `DualBeacon3D.exe` | 相比无 `--send` 的基线帧产生真实像素差异，且 `cargo tree -p forge-player` 零禁用依赖 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `iced` `image` 特性与 `agp::audio` 是否零新增 `Cargo.lock` 冲突及零 `forge-*` 泄漏，冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 交付控件树、2D 精灵与泛化、音频播放、3D `--send`/相机与 4 项验证 |
| AC-03 / work | T-05 审计 `cargo tree -p forge-player`、`fmt --check`、`clippy -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立核查零硬编码 2D 回归与无硬件音频环境降级安全 |
| AC-05 / merge | T-07、T-08 沉淀 `rich-product-rendering.md`、更新台账并 `--no-ff` 合入 `main` |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `iced` `"image"` 与 `agp::audio` 依赖边界及 `VerifiedWidgetElement` 提取接口，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `plan022_rich_rendering.rs` 与 `plan022_player_rich.rs` 测试骨架。[AC-01]
- [x] T-03 / work（T-02）升级 Studio & Player 富控件树渲染、2D PNG 精灵与任意节点名泛化。[AC-02]
- [x] T-04 / work（T-03）接入 `agp::audio::AudioEngine`、`Scene3d` 相机/`--send` 并打通全部 4 项测试。[AC-02]
- [x] T-05 / work（T-04）复跑 `cargo tree -p forge-player`、`fmt --check`、`clippy -D warnings` 与全工作区回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 2D 泛化兼容性与音频静音降级。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新台账/路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）复验 `main`、`wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-022/auto-forge`，分支 `codex/plan-forge-022-dev`，记录目录 `D:/autostack/plan-artifacts/plan-022/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-022 r1 · outcome: pass（规划静态检查）。
2026-12-13 · stage: review+merge · PLAN-022 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`plan022_rich_rendering` `3/3`、`plan022_player_rich` `1/1`、`forge-studio` `33/33`、`forge-outputs` `20/20`、`forge-runtime` `10/10` 全绿，已归档并合入 `main`）。

## 10. 待澄清事项

注意 `agp` 位于 `auto-ui` 工作区且 `Cargo.toml` 为 `iced 0.14.0`（未开启 `"image"` feature）；需在 T-01 确认给 `forge-studio` 和 `forge-player` 的 `iced` 开启 `"image"` feature 后，`cargo check` 是否兼容 `Cargo.lock` 中现存包而不改 `auto-ui`。
