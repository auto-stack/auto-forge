---
plan_id: PLAN-027
status: done
feature_name: AutoForge AutoUI Style & Theme System Integration · 接入 AutoUI 样式 DSL 与 Design Tokens 主题体系
author: [Codex]
created_at: 2026-12-14
updated_at: 2026-12-14
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-024, auto-forge/PLAN-026]
supersedes_spec_components: []
new_spec_components: [docs/specs/autoui-style-and-theme.md]
touched_goals: []
---

# PLAN-027 · AutoForge AutoUI Style & Theme System Integration

## 0. 变更摘要

2026-12-14 · Wave 3.7 起草 r1。将 AutoForge Studio 外壳、Product UI 预览以及独立 `forge-player.exe` 正式接入 AutoUI 样式 DSL（`StyleClass`）与 Design Tokens 主题体系，结束目前“裸 `iced` 控件 + 硬编码 RGB + `agp::IcedSurface` 固定 `Theme::Light`”导致默认蓝紫按钮与视觉割裂的现状。

## 1. 目标与架构原则

1. **单一事实源复用 `auto-ui-compiler`**：直接复用 `auto_ui_compiler::design_tokens::{registry, theme_package, theme_tree}` 与 `auto_ui_compiler::style::{parser, class, color, theme}`，不引入 `ace-core` / `auto-lang-cli` / `ureq` / `forge-*` 进 `forge-player`，也不改写只读仓 `D:\autostack\auto-ui`。
2. **遵循 AutoUI 主题分工规则**：
   - **桌面宿主 AutoForge Studio**：默认采用 `stella`（Dark），同时支持切换加载 `auto-ui/packages/themes` 官方主题包（`Auto` / `Solarized` `light|dark`）及内置 `zinc` / `scaffold` / `stella`。
   - **被预览的 Product App 与独立 `forge-player.exe`**：遵循“pac 应用 = `scaffold`”默认语义，并尊重 `.at` 工程自身的主题/样式声明。
3. **消除 `IcedSurface` 默认 `Theme::Light` 泄漏**：在各 `SurfaceUi::view()` 顶层使用 `iced::widget::themer(custom_theme, content)` 注入由 AutoUI Design Tokens 派生的 `iced::Theme::custom`，使 Studio 与 Product 各自持有真实 Palette，不再退回原生 iced 默认蓝紫按钮或亮白输入框。

## 2. 详细执行内容

1. **Design Tokens & `ThemeEngine` 接入（`forge-studio/src/theme.rs` + `settings.rs`）**
   - 接入 `auto-ui-compiler` 语义 Token（`Background` / `Foreground` / `Card` / `Popover` / `Primary` / `Secondary` / `Muted` / `Accent` / `Destructive` / `Border` / `Input`）与官方 `themes.at` / `theme-package.json`。
   - 实现统一的 `iced::Theme::custom` 构建与组件样式函数族：Primary / Secondary / Ghost / Destructive 按钮、Panel / Popover / Card 容器、Input / Editor / Badge、以及明暗自适应 `.at` 语法高亮调色板。
   - 在 `LauncherSettings` 中持久化 `theme_family` 与 `theme_mode`（`dark` / `light` / `system`）。
2. **Studio 全界面主题化迁移（Launcher / Toolbar / Workbench / Inspector / AI Bar / 弹窗）**
   - 全面替换 `launcher.rs` 与 `studio_app.rs` 中的散点硬编码 `Color::from_rgb(...)` 与无样式原生 `button` / `container`。
   - 在 Launcher 设置面板与 Studio 顶栏提供 **Theme Family & Light/Dark/System 实时切换控件**，支持即时重绘并持久化设置。
3. **Product App 预览 & 独立 `forge-player.exe` 接入 AutoUI `StyleClass`**
   - 扩展 `VerifiedWidgetElement`（`forge-project` / `forge-runtime`），提取 `.at` UI 节点的 `style: "..."` 属性及工程主题声明。
   - 编写基于 `auto_ui_compiler::style::parser::parse_style` 的轻量 Iced 样式适配器（支持语义色、Tailwind 22 色族、圆角、边框、内边距、间距、字号、对齐），同时驱动 `ProductSurfaceUi` 与 `forge-player/src/runtime_ui.rs`，确保 Studio 预览与独立 `.exe` 视觉同源，且维持 `forge-player` 零禁用依赖。
4. **真机多主题视觉走查与回归固化**
   - 构建 `auto-forge.exe` 与 `forge-player.exe`，抓取并目检 **Stella Dark**、**Auto Light**、**Solarized Dark** 下的 Studio 截图，以及带 AutoUI `style:` 类名的 Product App / 独立 `forge-player.exe` 截图。
   - 新增 `crates/forge-studio/tests/plan027_autoui_theme.rs`，覆盖主题切换与持久化、明暗对比度与组件样式绑定、`style:` 类名在 Studio 预览与 `forge-player` 的同源渲染，以及 `cargo tree -p forge-player` 零禁用依赖守护。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-THEME-01 | add | `docs/specs/autoui-style-and-theme.md` | 此前 AutoForge 硬编码 RGB 且落回 iced 默认 `Theme::Light` → Studio 默认 `stella`（Dark）并支持切换 AutoUI Theme Package，Product 与 `forge-player` 默认 `scaffold` 并解析 `StyleClass` 渲染 | 建立 AutoForge 与 AutoUI 视觉/主题单一事实源及双端同源展示 | AC-01..AC-05 |

## 3. 验收标准与执行步骤

- [x] T-01 / work（前置）在独立三仓 worktree 中验证 `auto-ui-compiler` 在 `forge-studio` 与 `forge-player` 内的依赖边界与特性开关，冻结基线至 `t01-freeze.md`。
- [x] T-02 / work（T-01）实现 `forge-studio/src/theme.rs` 与 `LauncherSettings` 的 `theme_family` / `theme_mode` 持久化及 `ThemeEngine`。
- [x] T-03 / work（T-02）完成 Launcher、Toolbar、Workbench、Inspector、AI Bar、Code Editor 及弹窗的主题化迁移与切换 UI。
- [x] T-04 / work（T-02）扩展 `VerifiedWidgetElement` 提取 `style:` 与主题声明，打通 `ProductSurfaceUi` 与 `forge-player` `runtime_ui.rs` 的 `StyleClass` 适配渲染。
- [x] T-05 / work（T-03, T-04）编写并跑通 `plan027_autoui_theme.rs`，核验 `cargo tree -p forge-player` 零禁用依赖、`fmt --check` 与 `clippy -D warnings`。
- [x] T-06 / review（T-05）抓取并逐张目检多主题 Studio（`Stella Dark`/`Auto Light`/`Solarized Dark`）及带 `style:` 的 Product / `forge-player` 真实截图，修补细节缺陷。
- [x] T-07 / merge（T-06）沉淀 `docs/specs/autoui-style-and-theme.md`、更新计划台账/路线图并 `--no-ff` 合入 `main`。
- [x] T-08 / merge（T-07）`wt-guard.ps1` 清树并归档本计划。

## 4. 复审记录

- 2026-12-14 · stage: new · PLAN-027 r1 · outcome: pass（起草完成，待用户确认后进入执行）。
- 2026-12-14 · stage: closeout · PLAN-027 r1 · outcome: pass
  - 独立复审结论：
    - 清单核验：`T-01`..`T-08` 全部落实，`auto-ui-compiler` 作为 `forge-studio` 与 `forge-player` 的唯一 Design Tokens / `StyleClass` 事实源，无 `ace-core` / `auto-lang-cli` / `ureq` / `forge-*` 越界进入 `forge-player`（`cargo tree -p forge-player --prefix none` 零禁用依赖）。
    - 视觉走查与缺陷根治：修补 `Rgba8UnormSrgb` 线性-sRGB 双重提亮（新增 IEC `srgb_rgb8`）、Workbench/Inspector 对 `ProductSurfaceUi` 的响应式中心内边距遮挡、Launcher Settings 垂直裁剪（紧凑水平表单行）与 Iced 0.14 树重建帧 `Status::Disabled` 按钮半透衰落；重抓 5 张真实截图（`Stella Dark` / `Auto Light` / `Solarized Dark` / `StyledPlayer`）逐张目检通过。
    - 测试与静态门禁：`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`plan027_autoui_theme` (`3/3`)、`plan015_launcher` (`4/4`)、`plan016_authoring_ui` (`4/4`)、`plan022_rich_rendering` (`3/3`)、`plan024_gizmos_and_editor` (`4/4`)、`plan025_gltf_3d_assets` (`2/2`)、`plan026_real_e2e_polish` (`3/3`)、`forge-outputs` (`plan012_bundle` / `plan019_windowed_player` / `plan022_player_rich`) 全绿；规范沉淀至 `docs/specs/autoui-style-and-theme.md` (`SD-THEME-01`)。
