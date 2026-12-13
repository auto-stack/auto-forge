---
plan_id: PLAN-019
status: done
feature_name: AutoForge Windowed Player & Export · 独立图形窗口运行器与一键打包导出弹窗
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-016, auto-forge/PLAN-017, auto-forge/PLAN-014]
supersedes_spec_components: [docs/specs/standalone-product-bundler.md]
new_spec_components: [docs/specs/windowed-standalone-player.md]
touched_goals: []
---

# PLAN-019 · Windowed Standalone `.exe` Player & One-Click Export · 窗口化独立运行与一键导出

## 0. 变更摘要

2026-12-13 · Wave 3 收官计划，r1。当前仅完成草案编制与静态复核，实施、构建与运行验收均未开始。

## 1. 目标

完成桌面创作体验的最后一公里交付：将 `forge-player.exe` 升级为 **App / 2D / 3D 三形态双击即玩的 Windows 图形窗口独立运行器**（严格保持零 `forge-*` 创作依赖与零 AutoVM回退，并保留 `--verify` 及新增 `--smoke-frames` 离屏 GPU 截图验证），同时在 `auto-forge.exe` 中提供 **一键导出独立 `.exe` 弹窗与门禁诊断面板**，让创作者在 Studio 里直接打包并双击启动自己的独立作品。

## 2. 架构方案

`StudioOverlayUi` 一键打包弹窗 → `forge_outputs::build_standalone_bundle`（支持 `WidgetApp` / `Topdown2d` / `Scene3d` + 中文与空格路径隔离 + `last-good` 保留）→ 产物目录 `<Product>.exe`（`forge-player.exe`）→ 无参数启动 `winit` + `wgpu` 窗口渲染（`WidgetApp` 走 `IcedSurface`，`Topdown2d` 走 `NeutralGfxHost` 2D 帧渲染，`Scene3d` 走 `PreparedLightingEnv` + `SurfaceRuntime` 渲染；`--verify` 走控制台校验）。

## 3. 技术栈

Windows `x86_64`、`forge-player`（`winit`, `agp`, `iced`, `iced_wgpu`, `ace-native`, `ace-core`, `autographics-auto-driver`, `libloading` — **零 `forge-*`/`ureq`**）、`forge-outputs::bundle`、`forge-studio`。

## 4. 需求分析与背景调查

依据 [独立封装规范](../specs/standalone-product-bundler.md)、[3D 原生产物规范](../specs/3d-native-outputs-and-telemetry.md) 与 [路线图 Wave 3](../strategy/roadmap.md)。`PLAN-012` 已建立零创作依赖的 `forge-player.exe` 与 `forge.standalone-bundle/1`，但当前 `forge-player.exe` 仅在控制台运行 `--verify`/状态 tick 后立即退出，且尚未支持 `PLAN-014` 交付的 `ProductShape::Scene3d`。

## 5. 详细设计

1. **`forge-player` 零创作依赖窗口化升级（`crates/forge-player/Cargo.toml`、`src/main.rs`）**：
   - `Cargo.toml` 仅引入 `winit`、`iced`、`iced_wgpu`、`agp`、`image`（与 `forge-studio` 同源渲染库），**严禁引入任何 `forge-*` 或 `ureq`/LLM crate**（通过 `cargo tree -p forge-player` 强制审计）。
   - 新增 `ProductShape::Scene3d` 分支（复用 `PreparedLightingEnv::load_ac` / `load_a2r` + `SurfaceRuntime`）。
   - 运行模式：
     - `--verify`：保持原有控制台快速校验收据退出；
     - `--smoke-frames <N> --smoke-out <png>`：使用 `OffscreenTarget` + `FullScreenBlit` 真实 GPU 渲染 `N` 帧并保存 PNG（供自动化视觉验证）；
     - 无 CLI 参数（双击 `.exe` 默认）：打开真实 Windows `winit` 窗口循环渲染并响应点击/键盘事件（`WidgetApp` 原生按钮交互、`Topdown2d` `NeutralGfxHost` 渲染、`Scene3d` `LightingEnvSession` 实时画面）。
2. **`forge-outputs::bundle` 支持 `Scene3d`（`crates/forge-outputs/src/bundle.rs`）**：
   - `assert_clean_bundle_tree` 与 `build_standalone_bundle` 全面支持 `ProductShape::Scene3d` AC/A2R 目录，`uses_av_fallback == false`，零 `.rs`/`.forge` 泄漏。
3. **Studio 一键打包导出弹窗（`crates/forge-studio/src/studio_app.rs`、`export_modal.rs`）**：
   - 点击顶部栏 `Bundle .exe` 弹出配置框：输入产物名 `product_name`、选择 `AC` / `A2R` 后端与输出目录，实时展示 `validate_pre_export_gate` 门禁检查（如未绑定 `CreationSlot` 拦截原因），点击 `Build Bundle` 生成独立 `.exe` 目录并展示可执行文件路径。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-PLAYER-01 | add (supersedes `standalone-product-bundler.md`) | `docs/specs/windowed-standalone-player.md` | 当前 `forge-player.exe` 为无窗口控制台运行器且未接 `Scene3d` → 升级为支持 App/2D/3D 真 GPU 窗口运行、`--smoke-frames` 与 Studio 一键导出框，同时延续零 `forge-*` 依赖隔离不变量 | 交付创作者可在 Windows 直接双击运行的桌面成品 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-outputs/tests/plan019_windowed_player.rs` 与 Studio UI 导出用例，执行 `cargo test -p forge-outputs --test plan019_windowed_player -- --test-threads=1` 与 `cargo test -p forge-studio --test plan019_export_ui -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-PLAYER-WINDOWED-WIDGET-SMOKE` | 打包 `counter` A2R 独立 `.exe` 至含中文与空格的隔离目录，源工程删后以 `--smoke-frames 2 --smoke-out ...` 启动独立 `.exe` | 退出码 0，生成非均匀 PNG，`cargo tree -p forge-player` 零禁用依赖 |
| `V-PLAYER-WINDOWED-TOPDOWN-SMOKE` | 打包 `topdown-2d` AC/A2R 独立 `.exe` 并执行 `--smoke-frames 2` GPU 离屏渲染 | 退出码 0，渲染出含场景形状的 2D GPU 图像且保留 `--verify` 通过 |
| `V-PLAYER-WINDOWED-SCENE3D-SMOKE` | 打包 `dual-beacon` `Scene3d` A2R 独立 `.exe` 至中文+空格路径，删源后以 `--smoke-frames 2` 启动 | 退出码 0，冷渲染非空白 3D 光照 PNG，`--verify` `uses_av_fallback == false` |
| `V-STUDIO-ONE-CLICK-BUNDLE-UI` | 在 `forge-studio` 打开工程并触发一键打包导出弹窗（覆盖门禁未过拦截与正常构建 `.exe` 成功两种路径） | 未绑定槽位时弹出明确门禁诊断且零写入；合法工程成功产出可执行 `.exe` 并回显路径 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 运行 `cargo tree -p forge-player` 基线确认零禁用传递依赖路径并冻结窗口接口至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 交付 `forge-player` 3 形态图形渲染、`bundle.rs` `Scene3d` 支持、Studio 一键导出弹窗及全部 4 项验证用例 |
| AC-03 / work | T-05 复跑 `cargo tree -p forge-player` 审计、`fmt --check`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复核 `forge-player` 零创作/Agent 依赖与中文+空格路径隔离冷启 |
| AC-05 / merge | T-07、T-08 沉淀 `windowed-standalone-player.md`、更新台账/路线图并归档合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `agp`/`winit`/`PreparedLightingEnv` 在 `forge-player` 中的引入是否引发禁用传递依赖，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `plan019_windowed_player.rs` 与 `plan019_export_ui.rs` 测试夹具。[AC-01]
- [x] T-03 / work（T-02）实现 `crates/forge-player` 窗口化/离屏 `--smoke-frames` 渲染与 `Scene3d` AC/A2R 冷运行、`bundle.rs` `Scene3d` 支持。[AC-02]
- [x] T-04 / work（T-03）在 `forge-studio` 实现一键导出 `.exe` 弹窗并打通全部 4 项验收用例。[AC-02]
- [x] T-05 / work（T-04）审计 `cargo tree -p forge-player` 并复跑全工作区测试、`fmt --check` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查零创作泄漏、三形态冷画帧与门禁未过拦截。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引与路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-019/auto-forge`，分支 `codex/plan-forge-019-dev`，记录目录 `D:/autostack/plan-artifacts/plan-019/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-019 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 `PLAN-016`、`PLAN-017`、`PLAN-014` 清晰；为 Wave 3 收官计划。next: work，待前置合入后按 T-01 启动。
2026-12-13 · stage: closeout · PLAN-019 r1 · outcome: pass。完成 `forge-player.exe` App/2D/`Scene3d` 窗口化（`winit`+`wgpu`）与 `--smoke-frames` / `--verify` 升级（`cargo tree -p forge-player` 零 `forge-*`/`ureq`/LLM 依赖），以及 Studio `Bundle .exe` 弹窗与门禁零写入拦截；`plan019_windowed_player` 3/3、`plan019_export_ui` 1/1、`plan012_bundle` 4/4、全工作区 `--test-threads=1`、`fmt --check`、`clippy -D warnings` 全过，沉淀 `windowed-standalone-player.md` 替代 `standalone-product-bundler.md` 并归档合入 `main`。

## 10. 待澄清事项

T-01 须重点核实向 `crates/forge-player/Cargo.toml` 加入 `winit`、`agp`、`iced`、`iced_wgpu` 后，`cargo tree -p forge-player` 仍 100% 不包含 `forge-*`、`ureq`、`auto-lang/cli` 或 LLM 相关 crate。
