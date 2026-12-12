# AutoForge V2 · 产品级三端验收台账（`docs/specs/product-acceptance.md`）

2026-12-13 · 由 [PLAN-003](../plans/archive/003-app-and-game-av-creation-journeys.md) 创建 **AV 产物阶段**（收据格式 `FORGE-AV-CREATOR/1`，Windows `x86_64`）。AC 与 A2R 扩展由后续 `PLAN-004` 实证补齐。

| 收据阶段 | 范围 | 后端状态 | 实证用例与对照来源 |
|---|---|---|---|
| `FORGE-AV-CREATOR/1` (PLAN-003) | Studio Shell + App/2D 创作 + `forge.source-package/1` | **AV: PASSED** (`ComponentEventSessionProgram`, `AgeGfxSession` + `NeutralGfxHost`) | `V-JOURNEY-APP` (`plan001/counter`), `V-JOURNEY-GAME` (`age-examples/m3/topdown-2d`), `V-JOURNEY-EXPORT`, `V-JOURNEY-BAD`, `V-JOURNEY-UNDO`, `V-JOURNEY-NOTES`, `V-JOURNEY-VILLAGE`, `V-JOURNEY-PRODUCT` |
| `FORGE-AC-OUTPUT/1` (PLAN-004) | AC 原生产物出口 | **NOT_RUN** (`owner: PLAN-004`) | 待 PLAN-004 实测后回填 |
| `FORGE-OUTPUTS-3/1` (PLAN-004) | A2R 独立可执行产物与 AV/AC/A2R 三端闭环 | **NOT_RUN** (`owner: PLAN-004`) | 待 PLAN-004 实测后回填 |
