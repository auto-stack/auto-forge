---
plan_id: PLAN-043
status: drafting
feature_name: 导出安全、数据保护与 AI 授权
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 0
total_steps: 4
depends_on: [auto-forge/PLAN-042]
supersedes_spec_components: []
new_spec_components: [docs/specs/safe-publishing-and-data.md]
touched_goals: []
---

# PLAN-043 · 导出安全、数据保护与 AI 授权

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

发布前保护已有内容，隔离临时目录，取消和实际发布结果一致，保留导入许可。 隔离运行数据与源码撤销，遇到不兼容修改等待用户决定。 遵守离线选项、显式范围与最少上下文，避免任务重号、迟到回调和中文错误导致的异常。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../strategy/roadmap.md)、[交互模型 §2–4](../design/interaction-model.md)、[架构 §2–4](../design/architecture.md)、[既有规范一](../specs/standalone-product-bundler.md)及[既有规范二](../specs/agent-proposals-and-execution.md)。基线 6a0d035。导出目标可能整体被替换，撤销会恢复旧运行数据，离线偏好和组件范围存在绕过路径。 前置 PLAN-042，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-outputs/src/bundle.rs、forge-project/src/store.rs、forge-agent/src/runner.rs、forge-studio/src/{jobs,workbench,studio_app}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-SAFE-01 → docs/specs/safe-publishing-and-data.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。临时空目录和含无关哨兵文件的目录分别验证通过与拒绝，取消不变更目标，MIT 资产重开仍保留许可。
- V-02 → AC-02。修改源码后撤销，新增的任务在重开时仍存在，不兼容手动保存可取消。
- V-03 → AC-03。本地无网络替身检查离线及 scope 边界，验证 UTF-8 失败回复和不同任务身份。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　发布前保护已有内容，隔离临时目录，取消和实际发布结果一致，保留导入许可。
- AC-02 / work　隔离运行数据与源码撤销，遇到不兼容修改等待用户决定。
- AC-03 / work　遵守离线选项、显式范围与最少上下文，避免任务重号、迟到回调和中文错误导致的异常。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-043/auto-forge。

- [ ] T-01 / work（PLAN-042 后）按 §5 修复第一条路径，V-01，AC-01。
- [ ] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [ ] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [ ] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-SAFE-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-043 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
