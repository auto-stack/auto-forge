---
plan_id: PLAN-012
status: completed
feature_name: AutoForge Standalone Bundler · 独立可分发 .exe 产物打包与冷跑验证
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-009]
supersedes_spec_components: []
new_spec_components: [docs/specs/standalone-product-bundler.md]
touched_goals: []
---

# PLAN-012 · Standalone Bundler · 独立可分发 `.exe` 产物打包与冷跑验证

## 0. 变更摘要

2026-12-13 · Wave 2 新计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

在 `forge-outputs`（004）冷 DLL 输出的基础上，补齐“终端用户可直接双击运行”的独立 Windows 可执行产品封装：新增不含任何编辑器、LLM/Agent 或模型凭据的极简宿主运行器 `forge-player.exe`（`crates/forge-player`）与打包入口 `build_standalone_bundle`，产出 `<product>.exe` + 原生 AC/A2R DLL + 授权资产清单的绿色便携目录，并通过子进程隔离冷启动实测。

## 2. 架构方案

`forge.source-package/1` → `forge-outputs::{build_ac_output | build_a2r_output}` → `forge-outputs::bundle::build_standalone_bundle` → 产出目录 `{ <product>.exe, output-manifest.json, bundle-manifest.json, *.acmod.dll|*.dll, assets/ }` → 在剥离 Forge、Rust 工具链、源码包与 API 凭据环境变量的隔离目录中直接执行 `<product>.exe --smoke`。

## 3. 技术栈

Windows `x86_64`、`crates/forge-player`（仅依赖 `forge-outputs` 中立冷运行器与标准库，**严禁依赖 `forge-agent`、`forge-app`、`forge-project`**）、`forge-outputs`（扩展 `bundle.rs`）。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)（“导出的 App 和游戏独立运行”）、[交互 §5](../design/interaction-model.md#5-恢复性能和发布)、[路线图 012](../strategy/roadmap.md)。`PLAN-004` 已实证冷环境 DLL 加载与业务执行，但尚未交付独立 `.exe` 出口。本计划可与 `PLAN-011` 在 `009` 完成后解耦推进。

## 5. 详细设计

1. **独立玩家宿主 `crates/forge-player`（`[[bin]] name = "forge-player"`）**：
   - `Cargo.toml` 严禁引入 `forge-agent`、`forge-app`、`ureq` 或创作期编辑器模块；
   - 启动时从同目录发现 `bundle-manifest.json` / `output-manifest.json`，零参数默认进入交互运行，传入 `--smoke --report <json>` 时对 Widget 或 Topdown2D 产物按对应后端（AC 或 A2R）执行冷加载与确定性健康校验并输出干净报告。
2. **打包模块 `crates/forge-outputs/src/bundle.rs`**：
   - `StandaloneBundleRequest { output_req, product_name, player_exe_path, bundle_root }`：
     - 复用 `validate_output_request` 与未绑定 `CreationSlot` 阻塞门禁；
     - 在临时分阶段目录内生成 AC/A2R 原生产物并复制 `forge-player.exe` 为 `<product_name>.exe`，写入 `bundle-manifest.json`（含 `format: "forge.standalone-bundle/1"`, `exe_file`, `backend`, `shape`, `uses_av_fallback: false`, `asset_licenses`）；
     - 执行增强版 `assert_clean_output_tree`：扫描全目录（含二进制相邻目录）确认零 `.rs`、零 `.at`（Widget/Studio 创作源）、零 `.forge/`、零 `memory.json`、零 API Key 字符串泄漏。
     - 原子切换发布；失败或门禁拒绝时保全上一版可运行目录。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-BUNDLE-01 | add | `docs/specs/standalone-product-bundler.md` | 004 仅交付冷目录 DLL 运行器 → 新增无创作依赖的 `forge-player.exe` 与 `forge.standalone-bundle/1` 独立可分发 `.exe` 打包规范 | 完成终局用户可运行桌面产品分发链路 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-outputs/tests/plan012_bundle.rs`，执行 `cargo test -p forge-outputs --test plan012_bundle -- --test-threads=1`（使用真实 `env!("CARGO_BIN_EXE_forge-player")`）：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-BUNDLE-AC-EXE` | 对 `notes-favorites` 与 `topdown-2d` 使用 AC 后端打包为独立 `.exe` 目录 | 产物含 `<product>.exe` 与 `*.acmod.dll`，零 `.rs`/`.forge`/密钥，子进程 `--smoke` 退出 0 且业务状态正确 |
| `V-BUNDLE-A2R-EXE` | 对 `counter-addtwo` 与 `village-quest` 使用 A2R 后端打包为独立 `.exe` 目录 | 产物含 `<product>.exe` 与 `a2r.mod/1` DLL，子进程 `--smoke` 退出 0 且 `uses_av_fallback == false` |
| `V-BUNDLE-COLD-ISOLATED` | 复制打包目录至含中文与空格的全新隔离目录，删除原工程/源包并清空 `AUTOFORGE_API_KEY`/`ARK_API_KEY` 环境变量后启动 `<product>.exe --smoke` | 在断模型凭据、无原目录环境下子进程冷启动成功通过并记录完整资产许可 |
| `V-BUNDLE-GATE-FAULT` | 对含未绑定 `EnterGame` 的工程或损坏 `player_exe_path` 执行打包 | 构建前准确拒绝或隔离失败，且既有已打包可用 `.exe` 目录不受影响可继续冷跑 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核依赖隔离边界（`forge-player` 零 `forge-agent`/`forge-app`），T-02 建立 `crates/forge-player` 与测试目标 |
| AC-02 / work | T-03、T-04 完成 `forge-player.exe` 与 `bundle.rs`，`V-BUNDLE-*` 4 项真实子进程冷跑全通过 |
| AC-03 / work | T-05 验证依赖树审计、`fmt`、`clippy` 与全工作区测试全绿 |
| AC-04 / review | T-06 独立审计打包目录零创作源/凭据泄漏与失败恢复 |
| AC-05 / merge | T-07、T-08 沉淀 `docs/specs/standalone-product-bundler.md`，归档并合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `forge-player` 最小依赖闭包，冻结 `forge.standalone-bundle/1` 清单结构至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-player` 工作区成员与 `crates/forge-outputs/tests/plan012_bundle.rs`。[AC-01]
- [x] T-03 / work（T-02）实现 `forge-player.exe` AC/A2R 冷启动运行与 `--smoke` 验证报告。[AC-02]
- [x] T-04 / work（T-03）实现 `crates/forge-outputs/src/bundle.rs` 打包、净树检查与原子发布，通过 `V-BUNDLE-*`。[AC-02]
- [x] T-05 / work（T-04）检查 `cargo tree -p forge-player` 确认无 Agent/创作依赖，复跑 `fmt`、`clippy` 与全量测试。[AC-03]
- [x] T-06 / review（T-05 停写）独立复审子进程隔离冷启动输出与故障恢复边界。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新文档并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验、运行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-012/auto-forge`，分支 `codex/plan-forge-012-dev`，记录目录 `D:/autostack/plan-artifacts/plan-012/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: closeout · PLAN-012 r1 · outcome: pass。`cargo tree -p forge-player` 零创作/Agent 依赖，`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`plan012_bundle`（`4/4`）及全工作区 `66/66` 全部通过；Spec [standalone-product-bundler.md](../../specs/standalone-product-bundler.md) 已沉淀。

## 10. 待澄清事项

注意集成测试里 `env!("CARGO_BIN_EXE_forge-player")` 仅在同一 package 内自动注入或需以 workspace sibling binary 构建方式解析；T-01 须核实测试获取 `forge-player.exe` 的精确 Cargo 约定（例如在 `forge-player` 自带测试或预先 `cargo build -p forge-player` / `CARGO_TARGET_DIR` 查找）。
