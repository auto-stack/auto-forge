---
plan_id: PLAN-031
status: archived
feature_name: Character Foundry & Wardrobe/Gear Studio · 人物捏脸随机生成器与衣物装备工坊
author: [Codex]
created_at: 2026-12-15
updated_at: 2026-12-15
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-030]
supersedes_spec_components: []
new_spec_components: [docs/specs/character-foundry-and-wardrobe.md]
touched_goals: []
---

# PLAN-031 · Character Foundry & Wardrobe/Gear Studio

## 0. 变更摘要

2026-12-15 · Wave 4 计划（r1）。结合 `agp::render2d::anim2d::{PaperDollRig, PaperDollSlot}` 与 `agp::gameplay2d::inventory::{ItemDef, ItemRegistry}`，打造**人物捏脸与随机生成器**以及**衣物/装备生成器与编辑器**：通过组合多层部件、调色板与确定性 Seed 随机化快速生成主角或 NPC，并能按角色画风扩展装备外观与词条属性，直接进入 2D/3D 场景与独立运行包。

## 1. 验收标准与执行步骤

- [x] T-01 / work 定义角色配方与装备注册表资产（`assets/characters/*.char.json`、`assets/items/registry.json`），绑定 `PaperDollRig` 与 `ItemRegistry`。
- [x] T-02 / work 实现 `Character Foundry` 弹窗：五官/发型/肤色/体型参数滑块、确定性 Seed 一键随机、NPC 批量生成器。
- [x] T-03 / work 实现 `Wardrobe & Gear Studio`：分槽位换装（头盔/护甲/披风/主副手武器）、装备生成、色板微调与数值属性编辑。
- [x] T-04 / work 打通纸娃娃多层叠加绘制在画布预览、Play 模式与 `forge-player.exe` 的冷包同源渲染。
- [x] T-05 / review 编写并跑通 `plan031_character_gear.rs` 与捏脸/换装真机截图走查。
- [x] T-06 / merge 沉淀 `docs/specs/character-foundry-and-wardrobe.md`（`SD-CHAR2D-01`）并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清树、归档并干净复验。

## 2. 复审记录

- 2026-12-15 · stage: new · PLAN-031 r1 · outcome: pass（起草完成，待前置完成后执行）。
- 2026-12-15 · stage: close · PLAN-031 r1 · outcome: pass（`character_gear.rs` / `character_studio.rs` / `BundleCharacter2d` / `ColdPaperDoll` 全链路完成并跑通 `plan031_character_gear` `3/3` 与 4 张 GPU 真机截图走查，沉淀 `SD-CHAR2D-01` 规范并归档合入 `main`）。
