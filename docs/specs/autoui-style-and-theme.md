# AutoUI Style DSL & Design Tokens Theme Integration

> Spec ID: `SD-THEME-01` (established by `PLAN-027`)

## 1. Single-Source Design Tokens (`auto-ui-compiler`)
- `forge-studio` (`crates/forge-studio/src/theme.rs`) and `forge-player` (`crates/forge-player/src/autoui_theme.rs`) consume `auto-ui-compiler` (`design_tokens::{registry, theme_package, theme_tree}`, `style::{parser, class, color, theme}`) as the single source of truth for palette tokens and `StyleClass` parsing.
- Supported built-in & package theme families: `stella`, `Auto`, `Solarized`, `scaffold`, `zinc` with modes `dark`, `light`, and `system` (Windows dark/light resolution). Official `Auto` and `Solarized` tokens are loaded from `auto-ui/packages/themes` (`verify_theme_package`) with embedded `include_str!` fallback for portable builds.
- `forge-player` preserves strict zero forbidden-crate isolation (`forge-*`, `ureq`, `auto-lang-cli`, `ace-core` absent from `cargo tree -p forge-player`).

## 2. `Rgba8UnormSrgb` Color Pipeline Invariant
- `agp::OffscreenTarget` renders onto `Rgba8UnormSrgb` surfaces. All resolved AutoUI sRGB triples are decoded via standard IEC sRGB-to-linear transfer (`srgb_rgb8`) before entering `iced::Color` across Studio chrome (`theme.rs`), `.at` syntax highlighting (`editor_highlight.rs`), and standalone `forge-player` (`autoui_theme.rs`).
- Studio interactive button style functions (`button_primary_style`, `button_secondary_style`, `button_destructive_style`) keep full semantic background fill on `button::Status::Active | button::Status::Disabled` so freshly rebuilt Iced 0.14 surface frames render buttons at true palette luminance.

## 3. Studio vs. Product Theme Separation & Responsive Center Insets
- **AutoForge Studio** uses the `stella` family in dark mode by default. `ResolvedThemeTokens::studio` applies the Forge graphite and lavender palette to the host's Stella surfaces. Dark Studio uses background `#14151b` and primary `#afa6ff`. For all other families Studio uses the resolved AutoUI palette. Launcher and workspace settings persist the family and mode in `~/.autoforge/settings.json`. See the [design and captured screens](../design/forge-ui/README.md).
- **Product Preview (`ProductSurfaceUi`)**: Defaults to `scaffold` (`light`) or follows the project's `.at` theme directive (`// @theme <Family> [dark|light]` or `theme ...` parsed by `forge_runtime::extract_project_theme_directive`), independent of the surrounding Studio HUD theme.
- **Overlay layout** keeps the product viewport stable across Create, Edit and Play. Commands, the workbench, the inspector and the selection strip occupy a separate layer. Their hit regions intercept input while visible. Selection bounds follow the actual widget layout or the projected game object. The product chooses its own spacing.
- **Shared widget styling** in `crates/app_widgets.rs` applies the template's own accent and layout classes in both Studio and Player. A project declaring Stella still resolves its original AutoUI palette. The timer and task template adapts to narrow windows with wrapping rows and scrollable content.

## 4. `StyleClass` Cold-Player Parity (`BundleUiPresentation`)
- `VerifiedWidgetElement.style: Option<String>` (`forge-runtime`) extracts `style` / `class` string literals and class lists from `.at` widgets, and `BundleUiPresentation` (`forge-outputs/src/bundle.rs`) freezes theme hints plus styled widget trees into `StandaloneBundleManifest` (`product.json`).
- Cold standalone `forge-player.exe` renders `ProductShape::WidgetApp` and `Topdown2d` HUD elements via `PlayerBoxStyle::from_class_str` using `BundleUiPresentation` with zero `.at` source files in the exported directory.
