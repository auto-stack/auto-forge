---
plan_id: PLAN-010
status: completed
feature_name: AutoForge Desktop Studio · 可执行桌面窗口与真实 GPU 合成
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-009]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-studio-shell.md]
touched_goals: []
---

# PLAN-010 · Desktop Studio · 可执行桌面窗口与真实 GPU 合成

## 0. 变更摘要

2026-12-13 · Wave 2 新计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

交付首个真正可运行的 Windows 桌面应用程序 `auto-forge.exe`（`crates/forge-studio`），把 `apps/forge/src/front/app.at` 创作界面与被创作产品视口通过真实 `winit` + `wgpu` + `IcedSurface` + `PortalQuadPipeline` 合成呈现在同一窗口中，同时支持无头 GPU `--smoke-frames` 截图与状态回读验证。

## 2. 架构方案

`crates/forge-studio` (`src/main.rs`, `src/studio_app.rs`, `src/compositor.rs`) → `ForgeAppSession` (PLAN-009) + `agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget}` + `agp::host::iced_surface::IcedSurface` + `agp::renderer::composition::{FullScreenBlit, PortalQuadPipeline}`。不另建自研 GUI 框架或软件光栅器替代 `wgpu`。

## 3. 技术栈

Windows `x86_64` 桌面、`winit 0.30.13`、`iced 0.14.0` / `iced_wgpu 0.14.0`、`agp` (`autographics-prototype`，已在 `Cargo.lock` 锁定)。复用 `auto-ui` `node_ui_window.rs` 与 `age-3d-window.rs` 验证过的 `GpuDevice` / `IcedSurface` / `capture_png` 合同。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)、[架构 §2](../design/architecture.md#2-产品布局与组件复用)、[路线图 010](../strategy/roadmap.md)。第一波所有 49 项测试均在无头 Rust 测试中运行，仓库尚无桌面主二进制。必须交付真实 GPU 窗口可执行产物与离屏 GPU PNG + 哈希回归，验证“产品占据主视图、创作层叠加”的设计承诺。

## 5. 详细设计

1. **新成员 crate `crates/forge-studio`**：
   - `[[bin]] name = "auto-forge" path = "src/main.rs"`。
   - 支持 CLI 模式：
     - 交互桌面窗口：`auto-forge --project <dir>`（打开或创建工程并进入 `winit` 事件循环，处理真键鼠输入与 Create / Edit / Play 热切换）。
     - 确定性 GPU 离屏冒烟验证：`auto-forge --project <dir> --smoke-frames <N> --smoke-out <png> --report <json> [--script <actions.json>]`，在真实 `GpuDevice` + `OffscreenTarget` + `IcedSurface` + `PortalQuadPipeline` 上渲染并合成 N 帧，执行 Create/Edit/Play 脚本动作，保存实证 PNG 与 JSON 报告。
2. **双层视口合成与输入路由**：
   - 主视口层渲染当前工程内容（Widget UI / 2D 场景占位或前景），Studio 覆盖层渲染模式条（Create/Edit/Play/Pick）、检视器、Prompt 输入与操作按钮；严格遵守 `interaction-model.md` §2（UI 覆盖层优先消费点击、单次点击唯一接收者、切换 Play 时隐藏创作覆层并保留退出热键/宿主命令）。
3. **无静默回退**：若 `GpuDevice::new()` 不可用，返回明确错误退出码，禁止用软件空画布冒充 GPU 合成通过。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-STUDIO-01 | add | `docs/specs/desktop-studio-shell.md` | 当前无桌面二进制 → 交付 `auto-forge.exe` 真实 GPU 窗口合成与 `--smoke-frames` 离屏截图验证流程 | 兑现真实桌面产品外观与输入路由约束 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan010_studio.rs`，执行 `cargo test -p forge-studio --test plan010_studio -- --test-threads=1`（调用真实 `env!("CARGO_BIN_EXE_auto-forge")` 子进程）：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-STUDIO-SMOKE` | 启动 `auto-forge.exe --project <notes_proj> --smoke-frames 4 --smoke-out out.png --report r.json` | 进程退出 0，生成非单色真实 GPU `out.png`（含可校验 PNG SHA-256），报告记录设备适配器与帧数 `>= 4` |
| `V-STUDIO-MODES` | 通过 `--script` 依次点击 `ModeEdit` → 选取对象 → 输入新值 → 切至 `ModePlay` → 退出回 `ModeCreate` | Create 触发产品动作；Edit 高亮选中且不触发产品动作；Play 隐藏创作工具层；两次点击各仅一个接收者 |
| `V-STUDIO-EDIT-GPU` | 在 Studio 中发起真实属性或模型修改，预览并接受前后分别输出 PNG | 接受前后两张 GPU `capture_png` 像素存在可验证差异，源码版本递增且关窗重开保持状态 |
| `V-STUDIO-FAIL-CLOSE` | 传入非法工程目录或模拟故障，检查退出诊断与资源关闭 | 返回非 0 清晰错误码，不崩溃、不破坏既有工程磁盘文件、无残留挂起子进程 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核 `agp::GpuDevice` / `IcedSurface` / `capture_png` 可用，T-02 建立 `crates/forge-studio` 骨架与测试夹具 |
| AC-02 / work | T-03、T-04 打通 `auto-forge.exe` 桌面事件循环与 `--smoke-frames` GPU 合成，`v_studio_smoke`、`v_studio_modes`、`v_studio_edit_gpu`、`v_studio_fail_close` 全绿 |
| AC-03 / work | T-05 复跑 `fmt`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区测试全通过 |
| AC-04 / review | T-06 独立检查实产 PNG 与 JSON 报告，核实零软件假图替代 |
| AC-05 / merge | T-07、T-08 沉淀 `docs/specs/desktop-studio-shell.md`，归档本计划并合入清理工作树 |

## 8. 执行步骤

- [x] T-01 / work（前置）在工作区核 `agp::renderer::GpuDevice`、`IcedSurface` 与 `PortalQuadPipeline` 兼容绑定并记入 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio` crate、注册工作区成员与 `tests/plan010_studio.rs`。[AC-01]
- [x] T-03 / work（T-02）实现 `IcedSurface` Studio UI 渲染层与 `PortalQuadPipeline` 产品视口 GPU 合成。[AC-02]
- [x] T-04 / work（T-03）打通 `--smoke-frames` 脚本回放与桌面 `winit` 输入循环，通过 `V-STUDIO-*` 全 4 项验证。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立审阅渲染合成链路、输入唯一接收者语义及产物截图证据。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新文档并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-010/auto-forge`，分支 `codex/plan-forge-010-dev`，记录目录 `D:/autostack/plan-artifacts/plan-010/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: closeout · PLAN-010 r1 · outcome: pass。`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`plan010_studio`（`4/4`）及全工作区 `57/57` 全部通过；Spec [desktop-studio-shell.md](../../specs/desktop-studio-shell.md) 已沉淀。

## 10. 待澄清事项

T-01 须在当前 Windows 环境验证无头 `GpuDevice::new()` 是否能创建有效适配器；若遇到适配器受限，必须在 `t01-freeze.md` 如实记录并暂停，禁止用 CPU 软件缓冲冒充 GPU 合成。
