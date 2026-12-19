---
plan_id: PLAN-044
status: drafting
feature_name: 真实组件拾取与统一输入路由
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 0
total_steps: 4
depends_on: [auto-forge/PLAN-043]
supersedes_spec_components: []
new_spec_components: [docs/specs/component-picking-and-input.md]
touched_goals: []
---

# PLAN-044 · 真实组件拾取与统一输入路由

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

App 根据本帧布局、裁剪与实例映射到选中目标，空白清选，目标不可可靠修改时只读。 普通操作和编辑手势单接收者，处理工具遮挡、键盘焦点、滚轮与游戏按键。 Player 传递文本、输入法和滚轮事件，按键和焦点丢失清理。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../strategy/roadmap.md)、[交互模型 §2–4](../design/interaction-model.md)、[架构 §2–4](../design/architecture.md)、[既有规范一](../specs/windowed-pointer-routing.md)及[既有规范二](../specs/desktop-interactive-authoring-ui.md)。基线 6a0d035。App 命中使用固定矩形且未命中会选择首个字段，覆盖层按是否显示抢占键盘。 前置 PLAN-043，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{studio_app,compositor}.rs、forge-player/src/runtime_ui.rs、forge-runtime/src/{preview,selection}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-PICK-01 → docs/specs/component-picking-and-input.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。用第二个控件和空白作对照，断言对象身份和业务事件次数，重绘或滚动后复查。
- V-02 → AC-02。编辑手势禁止触发产品，模态独占，Space 与方向键按真实命名映射。
- V-03 → AC-03。用窗口事件转换单测和 Player 编译验证，区分脚本动作与系统输入法实机验收。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　App 根据本帧布局、裁剪与实例映射到选中目标，空白清选，目标不可可靠修改时只读。
- AC-02 / work　普通操作和编辑手势单接收者，处理工具遮挡、键盘焦点、滚轮与游戏按键。
- AC-03 / work　Player 传递文本、输入法和滚轮事件，按键和焦点丢失清理。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-044/auto-forge。

- [ ] T-01 / work（PLAN-043 后）按 §5 修复第一条路径，V-01，AC-01。
- [ ] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [ ] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [ ] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-PICK-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-044 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
