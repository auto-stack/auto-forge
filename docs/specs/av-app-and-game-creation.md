# AutoForge V2 · App 与 2D 游戏 AV 创作闭环（`docs/specs/av-app-and-game-creation.md`）

2026-12-13 · 由 [PLAN-003](../plans/archive/003-app-and-game-av-creation-journeys.md) 实证交付（AV 桌面范围，Windows `x86_64-pc-windows-msvc`）。

## 1. 冷源包协议（`forge.source-package/1`，`crates/forge-project/src/source_package.rs`）

- **导出闭合**：`export_source_package` 仅打包普通 `.at` 源码、获准允许列表许可（`MIT` / `Apache-2.0` / `CC0-1.0` / `BSD-2-Clause` / `BSD-3-Clause`）资源、`files` 与 `assets` 的 SHA-256、`schema_id`、`sdk_version = "ace-av-sdk/2026.12"` 与授权能力清单；明示 `standalone_executable: false`（不得冒充独立二进制）。
- **冷校验与导入**：`verify_source_package` 与 `import_source_package` 先校验再落盘，支持含中文与空格的目标路径及任意工作目录；缺资源、资产/源码哈希失配、错误 SDK、未知能力均被具名拒绝且不污染原目标目录，修复后可从新根重新编译并在隔离 AV 中执行。

## 2. V2 从零创作与原有对照回归（`crates/forge-runtime/src/topdown.rs`、`crates/forge-app/src/journey.rs`）

- **Notes App 全旅程（`V-JOURNEY-NOTES`）**：经 005 从空工程创建“带收藏的笔记”，新增甲、乙并仅收藏乙，触发 006 未绑定 `FilterFavorites` 槽位经真实模型补齐筛选逻辑，再经 001 可视化选中 `title` 改为“星标”；接受重开与冷源包复现均满足收藏仅见乙、取消收藏后收藏为空且显示全部仍为两条。
- **山村 2D 全旅程（`V-JOURNEY-VILLAGE`）**：经 005 创建 2D 首页、006 进入游戏描述带河流与向导老人的场景并绑定后再次进入零重复提问，经 002 真实模型为老人补齐采一株灵草交付任务；AV 实证可移动、未采草不能交付、采后交付奖励 `+1` 且不可重复领奖，并支持冷源包复现。
- **原有 AV 回归**：`V-JOURNEY-APP`（Counter 人工 ↔ AI 交替、3 次 `AddTwo = 6`、`Reset = 0`、label 修改与重开）、`V-JOURNEY-GAME`（AG023 `topdown-2d` 消费 `AgeGfxSession` + `NeutralGfxHost`，验证阻挡 `wall_east = 8.6`、同距平手判 `lantern_a`、`2:1` 交互 oracle 与改 `Scout.speed = 16.0` 位移翻倍）、`V-JOURNEY-UNDO`（并发双工程互不串改与晚回取消回收）。
