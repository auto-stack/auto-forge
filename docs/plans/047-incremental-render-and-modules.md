---
plan_id: PLAN-047
status: drafting
feature_name: 增量渲染、性能优化与模块拆分
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 0
total_steps: 4
depends_on: [auto-forge/PLAN-046]
supersedes_spec_components: []
new_spec_components: [docs/specs/incremental-render-and-modules.md]
touched_goals: []
---

# PLAN-047 · 增量渲染、性能优化与模块拆分

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

静止产品按需重绘，运行、动画和后台任务继续更新，关闭的工具不反复扫描资源。 计时器使用真实经过时间，持久化按变更及低频检查点执行，退出保存。 拆分 Studio 产品、工具或事件模块，补齐跨计划回归和文档。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../strategy/roadmap.md)、[交互模型 §2–4](../design/interaction-model.md)、[架构 §2–4](../design/architecture.md)、[既有规范一](../specs/desktop-studio-shell.md)及[既有规范二](../specs/desktop-app-timers-and-showcase.md)。基线 6a0d035。即使未使用工具也反复扫描资产并同步 UI，计时器每帧写盘，Studio 单文件超过九千行。 前置 PLAN-046，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{compositor,studio_app,workbench}.rs、forge-runtime/src/app_data.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-PERF-01 → docs/specs/incremental-render-and-modules.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。验证空闲与动态场景，未变更资产重复同步不再重算哈希。
- V-02 → AC-02。验证相同秒内连续 tick 不连续写盘，暂停、完成和长帧计时正确。
- V-03 → AC-03。检查模块职责，运行受影响用例与格式、依赖核对，记录实测边界。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　静止产品按需重绘，运行、动画和后台任务继续更新，关闭的工具不反复扫描资源。
- AC-02 / work　计时器使用真实经过时间，持久化按变更及低频检查点执行，退出保存。
- AC-03 / work　拆分 Studio 产品、工具或事件模块，补齐跨计划回归和文档。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-047/auto-forge。

- [ ] T-01 / work（PLAN-046 后）按 §5 修复第一条路径，V-01，AC-01。
- [ ] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [ ] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [ ] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-PERF-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-047 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
