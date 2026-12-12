# AutoForge V2 · 产品级三端验收台账（`docs/specs/product-acceptance.md`）

2026-12-13 · 由 [PLAN-003](../plans/archive/003-app-and-game-av-creation-journeys.md) 创建 **AV 产物阶段**（`FORGE-AV-CREATOR/1`），并由 [PLAN-004](../plans/archive/004-ac-and-a2r-product-output-integration.md) 实证补齐 Windows `x86_64` 的 **AC 与 A2R 原生产物阶段**（`FORGE-AC-OUTPUT/1`、`FORGE-OUTPUTS-3/1`）。

| 收据阶段 | 范围 | 后端与平台状态 | 实证用例与对照来源 |
|---|---|---|---|
| `FORGE-AV-CREATOR/1` (PLAN-003) | Studio Shell + App/2D 创作 + `forge.source-package/1` | **AV: PASSED** (Windows `x86_64`, `ComponentEventSessionProgram`, `AgeGfxSession` + `NeutralGfxHost`) | `V-JOURNEY-APP`, `V-JOURNEY-GAME`, `V-JOURNEY-EXPORT`, `V-JOURNEY-BAD`, `V-JOURNEY-UNDO`, `V-JOURNEY-NOTES`, `V-JOURNEY-VILLAGE`, `V-JOURNEY-PRODUCT` |
| `FORGE-AC-OUTPUT/1` (PLAN-004) | AC 原生产物出口 (`ac.mod/1`, 无 AV fallback) | **AC: PASSED** (Windows `x86_64`, `ace_native::acmod::build_root` + `AcAssetModule::build_topdown`) | `V-OUTPUT-AC`, `V-OUTPUT-FAIL`, `V-OUTPUT-STAGE`, `V-OUTPUT-CLEAN`, `V-OUTPUT-PENDING` (`counter-addtwo`, `notes-favorites`, `village-quest`, `topdown-2d`) |
| `FORGE-OUTPUTS-3/1` (PLAN-004) | A2R 独立原生 DLL (`rustc --crate-type cdylib`) 与 AV/AC/A2R 三端同源闭环 | **AV+AC+A2R: PASSED** (Windows `x86_64`) | `V-OUTPUT-A2R`, `V-OUTPUT-COLD`, `V-OUTPUT-THREE`, `V-OUTPUT-FAIL`, `V-OUTPUT-CLEAN`, `V-OUTPUT-PENDING` |

## 明确未验证 / 候选扩展（NOT_RUN）

- Linux / macOS / Web / Mobile 平台原生产物后端：**NOT_RUN**
- 3D 场景原生产物（AC / A2R）导出：**NOT_RUN**（等待 3D 原生后端就绪后独立规划）
