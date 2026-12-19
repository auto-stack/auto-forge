---
plan_id: PLAN-045
status: executing
feature_name: 纯产品默认界面与按需 Toolkit
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 0
total_steps: 4
depends_on: [auto-forge/PLAN-044]
supersedes_spec_components: []
new_spec_components: [docs/specs/product-only-context-toolkit.md]
touched_goals: []
---

# PLAN-045 · 纯产品默认界面与按需 Toolkit

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

默认与清选后只展示产品，无工具栏、AI、检查器和工具占位。 仅选中有效组件才显示对应的就近工具，可按需展开属性或 AI，单次编辑只改目标。 保留键盘及鼠标可达的全局命令，Esc 或点空白收起，Play 隐藏工具。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../strategy/roadmap.md)、[交互模型 §2–4](../design/interaction-model.md)、[架构 §2–4](../design/architecture.md)、[既有规范一](../specs/minimalist-ui-and-menu-modals.md)及[既有规范二](../specs/desktop-studio-shell.md)。基线 6a0d035。028 强制显示顶栏、AI 栏和空检查器，与本次用户确认的产品界面冲突。 前置 PLAN-044，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{studio_app,compositor,authoring}.rs 和 tests/plan028_minimal_ui.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-TOOLKIT-01 → docs/specs/product-only-context-toolkit.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。默认和清选状态检查可见控件及画布布局。
- V-02 → AC-02。选中 App、2D、3D 目标检查工具内容、切换、关闭及动作可达性。
- V-03 → AC-03。验证菜单、快捷键、弹窗和 Play，更新旧有常驻栏断言。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　默认与清选后只展示产品，无工具栏、AI、检查器和工具占位。
- AC-02 / work　仅选中有效组件才显示对应的就近工具，可按需展开属性或 AI，单次编辑只改目标。
- AC-03 / work　保留键盘及鼠标可达的全局命令，Esc 或点空白收起，Play 隐藏工具。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-045/auto-forge。

- [ ] T-01 / work（PLAN-044 后）按 §5 修复第一条路径，V-01，AC-01。
- [ ] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [ ] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [ ] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-TOOLKIT-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-045 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 以 c0bb7ba 真实点选为入口。

2026-12-19 · stage: work · T-01 至 T-04 实现和测试代码已写入，等待机器上并行的 auto-ui 和 lang-1385 验证结束。保持 executing，按用户要求先后提交实现，验证结果另记。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
