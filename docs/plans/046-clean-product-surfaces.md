---
plan_id: PLAN-046
status: drafting
feature_name: App、2D、3D 视觉统一与独立运行体验
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 0
total_steps: 4
depends_on: [auto-forge/PLAN-045]
supersedes_spec_components: []
new_spec_components: [docs/specs/clean-product-surfaces.md]
touched_goals: []
---

# PLAN-046 · App、2D、3D 视觉统一与独立运行体验

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

移除 App 宿主标题、状态和留白，保留产品自身主题与内容，清理启动器工程性提示。 2D/3D 只保留玩法 HUD，诊断按需显示，对齐两端物理时间和检查点。 收紧 3D 交付物的源码边界，兼容读取旧产物，验证独立运行。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../strategy/roadmap.md)、[交互模型 §2–4](../design/interaction-model.md)、[架构 §2–4](../design/architecture.md)、[既有规范一](../specs/rich-product-rendering.md)及[既有规范二](../specs/3d-cold-player-and-skybeacon-showcase.md)。基线 6a0d035。Studio 和 Player 强加了工程标题、状态和坐标，独立 3D 运行还依赖 .at。 前置 PLAN-045，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/studio_app.rs、forge-player/src/{runtime_ui,main,gameplay3d_cold}.rs、forge-outputs/src/{ac,a2r,bundle}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-SURFACE-01 → docs/specs/clean-product-surfaces.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。对照产品界面和默认工作区，检查有无宿主诊断和强制交互按钮。
- V-02 → AC-02。固定时间输入在不同刷新率下得到相同物理步数，检查点复位与重开区分。
- V-03 → AC-03。检查双后端打包和加载路径，验证新 3D 输出不携带普通工程源文件及缺数据失败。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　移除 App 宿主标题、状态和留白，保留产品自身主题与内容，清理启动器工程性提示。
- AC-02 / work　2D/3D 只保留玩法 HUD，诊断按需显示，对齐两端物理时间和检查点。
- AC-03 / work　收紧 3D 交付物的源码边界，兼容读取旧产物，验证独立运行。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-046/auto-forge。

- [ ] T-01 / work（PLAN-045 后）按 §5 修复第一条路径，V-01，AC-01。
- [ ] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [ ] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [ ] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-SURFACE-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-046 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
