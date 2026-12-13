# AutoForge V2 · 产品级三端验收台账（`docs/specs/product-acceptance.md`）

2026-12-13 · 由 [PLAN-003](../plans/archive/003-app-and-game-av-creation-journeys.md) 创建 **AV 产物阶段**（`FORGE-AV-CREATOR/1`），并由 [PLAN-004](../plans/archive/004-ac-and-a2r-product-output-integration.md) 实证补齐 Windows `x86_64` 的 **AC 与 A2R 原生产物阶段**（`FORGE-AC-OUTPUT/1`、`FORGE-OUTPUTS-3/1`）。

| 收据阶段 | 范围 | 后端与平台状态 | 实证用例与对照来源 |
|---|---|---|---|
| `FORGE-AV-CREATOR/1` (PLAN-003) | Studio Shell + App/2D 创作 + `forge.source-package/1` | **AV: PASSED** (Windows `x86_64`, `ComponentEventSessionProgram`, `AgeGfxSession` + `NeutralGfxHost`) | `V-JOURNEY-APP`, `V-JOURNEY-GAME`, `V-JOURNEY-EXPORT`, `V-JOURNEY-BAD`, `V-JOURNEY-UNDO`, `V-JOURNEY-NOTES`, `V-JOURNEY-VILLAGE`, `V-JOURNEY-PRODUCT` |
| `FORGE-AC-OUTPUT/1` (PLAN-004) | AC 原生产物出口 (`ac.mod/1`, 无 AV fallback) | **AC: PASSED** (Windows `x86_64`, `ace_native::acmod::build_root` + `AcAssetModule::build_topdown`) | `V-OUTPUT-AC`, `V-OUTPUT-FAIL`, `V-OUTPUT-STAGE`, `V-OUTPUT-CLEAN`, `V-OUTPUT-PENDING` (`counter-addtwo`, `notes-favorites`, `village-quest`, `topdown-2d`) |
| `FORGE-OUTPUTS-3/1` (PLAN-004 · 2D/App) | A2R 独立原生 DLL (`rustc --crate-type cdylib`) 与 AV/AC/A2R 三端同源闭环 | **AV+AC+A2R: PASSED** (Windows `x86_64`) | `V-OUTPUT-A2R`, `V-OUTPUT-COLD`, `V-OUTPUT-THREE`, `V-OUTPUT-FAIL`, `V-OUTPUT-CLEAN`, `V-OUTPUT-PENDING` |
| `FORGE-OUTPUTS-3/1` (PLAN-014 · 3D) | `Scene3d` AC (`ac.mod/1`) / A2R (`a2r.mod/1`) 原生冷输出、GPU `compare_png` 三端一致与体验耗时遥测 | **AV+AC+A2R: PASSED** (Windows `x86_64`, `compare_png` max diff = `0`) | `V-OUT3D-AC`, `V-OUT3D-A2R`, `V-OUT3D-THREE-PARITY`, `V-TELEMETRY-REPORT` |
| `forge.standalone-bundle/1` (PLAN-012 / PLAN-019) | 零创作依赖独立 `.exe` 窗口化运行器（App / 2D / `Scene3d` GPU 渲染、`--smoke-frames`、`--verify` 与 Studio 一键导出弹窗，中文+空格路径隔离） | **AC+A2R: PASSED** (Windows `x86_64`, `uses_av_fallback == false`) | `V-BUNDLE-AC-EXE`, `V-BUNDLE-A2R-EXE`, `V-BUNDLE-COLD-ISOLATED`, `V-BUNDLE-GATE-FAULT`, `V-PLAYER-WINDOWED-WIDGET-SMOKE`, `V-PLAYER-WINDOWED-TOPDOWN-SMOKE`, `V-PLAYER-WINDOWED-SCENE3D-SMOKE`, `V-STUDIO-ONE-CLICK-BUNDLE-UI` |

## 明确未验证 / 候选扩展（NOT_RUN）

- Linux / macOS / Web / Mobile 平台原生产物后端（含 2D / App / 3D）：**NOT_RUN**
